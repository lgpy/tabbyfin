//! Server images as egui textures: a disk cache, a memory budget by decoded bytes, a queue that
//! loads what's on screen first, and blurhash placeholders.
//!
//! Views call [`ImageCache::get`] while drawing. A miss starts a background load (disk first,
//! then network) and returns `None`; the load's completion repaints the app, and the next frame
//! gets the texture. While an image loads, its blurhash (from the item's `ImageBlurHashes`) is
//! drawn instead: a tiny blurred preview decoded in memory ([`ImageCache::placeholder`]).
//!
//! Images are decoded here rather than through egui's texture loaders, which have no memory
//! budget, no queue that drops what scrolled past, and no disk cache or blurhash. Memory is
//! bounded by [`MEMORY_BUDGET`]: past it, the images used longest ago are dropped, which frees
//! their textures, and they reload from disk when shown again.
//!
//! Loads wait in a queue, [`MAX_LOADS`] at a time, the most recently asked for first. Scrolling
//! fast through a big library asks for every card that passes; the ones no longer asked for by
//! the time a slot frees up have scrolled away and are dropped instead of loaded. The queue is
//! looked at in [`ImageCache::tick`], before the next frame, once the frame that asked for
//! everything on screen is done.
//!
//! Loads stop when the cache is dropped, images larger than the device's largest texture are
//! scaled down as they're decoded, and a trim that can't get under the budget yet asks for the
//! frame that runs it again, so an idle app doesn't keep the memory.

use std::collections::HashMap;
use std::hash::Hash;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use egui::{ColorImage, TextureFilter, TextureHandle, TextureOptions};
use futures_util::FutureExt as _;
use jellyfin::models::ImageType;
use jellyfin::{Client, ImageRequest};

use crate::runtime;
use crate::task::{self, Deadline, Receiver, Sender};

pub struct ImageCache {
    client: Client,
    dir: PathBuf,
    ctx: egui::Context,
    entries: Lru<Key, Entry>,
    /// Decoded blurhashes, by hash.
    placeholders: Lru<String, Option<TextureHandle>>,
    /// A trim waiting for recently used images to age, while over the budget.
    trim: Deadline,
    /// Loads that failed in a row, by image, for the backoff. Kept apart from `entries`, since
    /// the retry replaces the entry; a success clears it. Bounded in entries like every cache
    /// (the keys embed the request's fill size, so every distinct card size is a distinct
    /// image): past the cap the oldest count goes, which only costs that image a shorter
    /// backoff once it's asked for again.
    failures: Lru<Key, u32>,
    /// Images waiting to load, with when each was last asked for.
    queue: HashMap<Key, Instant>,
    /// When any image was last asked for: queued ones asked for well before it are stale.
    newest_want: Instant,
    /// Loads in progress.
    running: usize,
    /// A look at the queue is due once the current frame has rendered.
    pump_scheduled: bool,
    /// Finished loads, for [`ImageCache::tick`] to upload.
    loaded: Receiver<Loaded>,
    loading_from: Sender<Loaded>,
    /// Logos measured as white when they loaded ([`is_white_logo`]): the light theme draws those
    /// in its ink, since a white logo would disappear on it. Bounded in entries: one per logo
    /// seen, and a long session through a big library sees many.
    white_logos: Lru<Key, bool>,
}

/// Downloads and decodes at once.
const MAX_LOADS: usize = 6;
/// A queued image not asked for within this of the newest request has scrolled out of view:
/// views ask for what they show on every frame, and the queue is looked at after a frame
/// (see `schedule_pump`), so this only has to cover one frame's own rendering.
const STALE: Duration = Duration::from_millis(50);

/// Decoded images kept in memory, in bytes (a 300×450 poster is about 0.5 MB).
const MEMORY_BUDGET: usize = 256 << 20;
/// Blurhash previews: they're tiny, but one per item seen adds up in a big library.
const PLACEHOLDER_BUDGET: usize = 16 << 20;
/// Every preview is its own GPU texture, and drivers can pad an allocation far beyond its 4 KB
/// of pixels, so the count is capped as well. The cap is well above what a page shows at once:
/// past it, previews still on screen would be evicted and decoded again every frame.
const PLACEHOLDER_LIMIT: usize = 2048;
/// Images used this recently are never dropped, even over the budget: they're likely on
/// screen, and dropping them would only reload them.
const KEEP_RECENT: Duration = Duration::from_secs(10);
/// Backoff counts and white-logo measurements kept at a time (see the fields): both are one
/// small entry per distinct image, but a session is long and libraries are big, so past the
/// cap the least recently asked-for goes, like the placeholder cap below.
const FAILURES_KEPT: usize = 4096;
const WHITE_LOGOS_KEPT: usize = 4096;
/// Blurhash previews are decoded at this size and scaled up (they're blurry by design).
const PLACEHOLDER_SIZE: u32 = 32;
/// The largest source dimension decoded: far more than a server sends, but small enough that a
/// malformed header can't make the decoder allocate an enormous buffer.
const MAX_DECODE_SIDE: u32 = 16384;
/// The most a single decode may allocate, in bytes.
const MAX_DECODE_ALLOC: u64 = 512 << 20;

/// Posters are drawn smaller than their pixels, so they're filtered down rather than sampled.
/// egui_glow builds the mip chain; egui-wgpu 0.37 gives each texture one level, so it only
/// filters linearly.
const TEXTURE_OPTIONS: TextureOptions = TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear));

enum Entry {
    Loading,
    Ready(TextureHandle),
    /// When the last load failed. The image is asked for again once [`retry_after`] has passed.
    Failed(Instant),
}

/// The wait before a failed image is asked for again: 30 s, doubling per repeated failure up to
/// 4 minutes, so a passing outage heals but an image the server doesn't have isn't requested on
/// every scroll.
fn retry_after(failures: u32) -> Duration {
    Duration::from_secs(30 << failures.saturating_sub(1).min(3))
}

/// Whether an image is mostly white art: 60 % of its opaque pixels bright and nearly grey, as
/// title logos are (each studio's lettering is white on nothing). A coloured logo falls well
/// under it, and so does a photo, which has few bright pixels that are also grey.
fn mostly_white(image: &ColorImage) -> bool {
    let (mut opaque, mut white) = (0u32, 0u32);
    for pixel in &image.pixels {
        if pixel.a() <= 128 {
            continue;
        }
        opaque += 1;
        let [r, g, b, _] = pixel.to_array();
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        if low > 170 && high - low < 40 {
            white += 1;
        }
    }
    opaque > 0 && white * 10 > opaque * 6
}

/// What a texture is held for: a server image (with its disk cache), or a file on disk, such as
/// a download's poster, which the server may not be reachable for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Server(ImageRequest),
    /// Its path is the key: the file's bytes are already the cache, so only the decoded texture
    /// is kept here. The offline pages draw downloaded posters this way.
    File(PathBuf),
}

impl Key {
    /// A short name for the logs.
    fn label(&self) -> String {
        match self {
            Self::Server(req) => format!("{}:{}", req.item_id, req.image_type.as_str().unwrap_or("Other")),
            Self::File(path) => path.display().to_string(),
        }
    }

    /// The texture's name, for debugging (egui's texture manager shows it).
    fn texture_name(&self) -> String {
        let path = match self {
            Self::Server(req) => cache_path(Path::new(""), req),
            Self::File(path) => path.clone(),
        };
        format!("image:{}", path.file_name().unwrap_or_default().to_string_lossy())
    }
}

/// A finished load: what was asked for, the texture's name for debugging, and the pixels or the
/// error. The pixels travel rather than a texture so that `tick`, on the UI thread, creates every
/// texture the cache holds.
type Loaded = (Key, String, anyhow::Result<ColorImage>);

impl ImageCache {
    /// The cache for a signed-in session. Dropping it stops the loads: a download in flight is
    /// cancelled, and a decode already running on a blocking thread finishes and is thrown away.
    pub fn new(client: Client, ctx: &egui::Context) -> Self {
        let (loading_from, loaded) = task::channel(ctx);
        Self {
            client,
            dir: crate::config::cache_dir().join("images"),
            ctx: ctx.clone(),
            entries: Lru::new(MEMORY_BUDGET),
            placeholders: Lru::with_limit(PLACEHOLDER_BUDGET, PLACEHOLDER_LIMIT),
            trim: Deadline::default(),
            failures: Lru::with_limit(0, FAILURES_KEPT),
            queue: HashMap::new(),
            newest_want: Instant::now(),
            running: 0,
            pump_scheduled: false,
            loaded,
            loading_from,
            white_logos: Lru::with_limit(0, WHITE_LOGOS_KEPT),
        }
    }

    /// Drops loaded images from memory. They reload from disk or the server when next shown.
    pub fn clear_memory(&mut self) {
        // The handles the entries held drop here, which frees their textures.
        self.entries.take_where(|entry| !matches!(entry, Entry::Loading));
    }

    /// The blurred preview for a blurhash, or `None` if it doesn't decode.
    pub fn placeholder(&mut self, hash: &str) -> Option<TextureHandle> {
        if let Some(preview) = self.placeholders.get(hash) {
            return preview.clone();
        }
        let preview = decode_blurhash(hash).map(|image| {
            self.ctx
                .load_texture(format!("blurhash:{hash}"), image, TEXTURE_OPTIONS)
        });
        let size = preview.as_ref().map_or(0, texture_size);
        // What this evicts drops here, and its textures go with it.
        self.placeholders.insert(hash.to_owned(), preview.clone(), size);
        preview
    }

    /// Returns the image if it's loaded, otherwise queues it (or keeps it near the front of the
    /// queue) and returns `None`.
    pub fn get(&mut self, req: &ImageRequest) -> Option<TextureHandle> {
        self.get_key(Key::Server(req.clone()))
    }

    /// The same for a file on disk, as a downloaded poster: decoded on the same queue, held in
    /// the same memory budget and dropped like the server's images (keyed by its path). The
    /// server isn't asked for it.
    ///
    /// What draws a download's poster where the server can't be reached calls this.
    pub fn get_file(&mut self, path: &Path) -> Option<TextureHandle> {
        self.get_key(Key::File(path.to_path_buf()))
    }

    /// Whether the logo at `req` is white, as measured when it loaded: mostly bright, nearly
    /// grey pixels. `None` until it has (or if it failed). The hero draws a white logo in the
    /// light theme's ink, where white art would be lost on the pale backdrop.
    pub fn is_white_logo(&self, req: &ImageRequest) -> Option<bool> {
        // peek, not get: a measurement read (the hero asks while drawing) must not count as
        // a use and keep the entry alive.
        self.white_logos.peek(&Key::Server(req.clone())).copied()
    }

    fn get_key(&mut self, key: Key) -> Option<TextureHandle> {
        self.get_key_at(key, Instant::now())
    }

    /// [`Self::get_key`] at a given time, so the tests don't have to wait out the backoff.
    fn get_key_at(&mut self, key: Key, now: Instant) -> Option<TextureHandle> {
        self.newest_want = now;
        match self.entries.get(&key) {
            Some(Entry::Ready(texture)) => return Some(texture.clone()),
            Some(Entry::Loading) => {
                if let Some(wanted) = self.queue.get_mut(&key) {
                    *wanted = now;
                }
                return None;
            }
            // Nothing polls for the retry: it happens when a page next asks, which it does on
            // every frame it draws the image.
            Some(Entry::Failed(at)) => {
                let failures = self.failures.get(&key).copied().unwrap_or(1);
                if now.saturating_duration_since(*at) < retry_after(failures) {
                    return None;
                }
            }
            None => {}
        }
        // What this evicts drops here, and its textures go with it.
        self.entries.insert(key.clone(), Entry::Loading, 0);
        self.queue.insert(key, now);
        self.schedule_pump();
        None
    }

    /// Whether an image is still queued or loading. A mockup waits for this before it takes its
    /// picture, so it shows the images rather than their blurred previews.
    #[cfg(all(test, feature = "mockup"))]
    pub fn busy(&self) -> bool {
        self.running > 0 || self.pump_scheduled || !self.queue.is_empty()
    }

    /// Uploads what finished loading, looks at the queue once the frame that asked is done, and
    /// drops aged images while over the budget. Called from `Services::tick`, before each frame.
    pub fn tick(&mut self) {
        let completed: Vec<Loaded> = self.loaded.drain().collect();
        let finished = !completed.is_empty();
        for (key, name, result) in completed {
            self.running -= 1;
            let (entry, size) = match result {
                Ok(image) => {
                    let size = image.pixels.len() * 4;
                    self.failures.remove(&key);
                    if matches!(&key, Key::Server(req) if req.image_type == ImageType::Logo) {
                        let white = mostly_white(&image);
                        self.white_logos.insert(key.clone(), white, 0);
                    }
                    (Entry::Ready(self.ctx.load_texture(name, image, TEXTURE_OPTIONS)), size)
                }
                Err(err) => {
                    tracing::warn!(image = %key.label(), "image load failed: {err:#}");
                    let failures = self.failures.remove(&key).unwrap_or(0) + 1;
                    self.failures.insert(key.clone(), failures, 0);
                    (Entry::Failed(Instant::now()), 0)
                }
            };
            // What this evicts drops here, and its textures go with it.
            self.entries.insert(key, entry, size);
            self.trim_later();
        }
        // A slot freed up, so the next queued images can start. The queue is pumped in two
        // places: after a frame asked (the scheduled look) and as each load finished.
        let scheduled = std::mem::take(&mut self.pump_scheduled);
        if scheduled || finished {
            self.pump();
        }
        if self.trim.fire(&self.ctx) {
            let evicted = self.entries.trim(Instant::now());
            if !evicted.is_empty() {
                tracing::debug!(
                    dropped = evicted.len(),
                    left = self.entries.total,
                    "image memory over budget; dropped the oldest images"
                );
            }
            // Dropping the handles frees their textures at once.
            drop(evicted);
            self.trim_later();
        }
    }

    /// Schedules the queue's next look for the next frame: the frame that just asked for images
    /// has to finish first, so that only what is still asked for by then is loaded. The repaint
    /// is what makes that frame happen, since this might have been the last one otherwise.
    fn schedule_pump(&mut self) {
        if std::mem::replace(&mut self.pump_scheduled, true) {
            return;
        }
        self.ctx.request_repaint();
    }

    /// Starts queued loads while there are free slots, the most recently wanted first, and
    /// drops the stale ones (their entry goes too, so they queue again if shown again).
    fn pump(&mut self) {
        while self.running < MAX_LOADS {
            let (next, stale) = next_load(&mut self.queue, self.newest_want);
            for req in stale {
                self.entries.remove(&req);
            }
            let Some(req) = next else { break };
            self.start_load(req);
        }
    }

    fn start_load(&mut self, key: Key) {
        self.running += 1;
        let name = key.texture_name();
        // The device's largest texture, read on the UI thread, which is the one that knows it:
        // the loader fits the image into it.
        let max_side = self.ctx.input(|input| input.max_texture_side);
        let client = self.client.clone();
        let path = match &key {
            Key::Server(req) => cache_path(&self.dir, req),
            Key::File(path) => path.clone(),
        };
        let sender = self.loading_from.clone();
        let closed = sender.clone();
        let requested = key.clone();
        runtime::detach(async move {
            let work = async {
                tokio::select! {
                    result = load(&client, &requested, &path, max_side) => Some(result),
                    // The cache is gone (signed out): stop waiting for the download.
                    _ = closed.closed() => None,
                }
            };
            let result = match AssertUnwindSafe(work).catch_unwind().await {
                Ok(Some(result)) => result,
                Ok(None) => return,
                // A panic still has to free the load slot, so it counts as a failed load.
                Err(_) => Err(anyhow::anyhow!("the image loader panicked")),
            };
            let _ = sender.send((requested, name, result));
        });
    }

    /// Still over the budget after an insert means the images in the way were used recently,
    /// typically the page just left. Trims again once they've aged, so they don't wait for the
    /// next insert. It asks for that frame itself: nothing else is drawing while the app sits
    /// idle, so otherwise the trim would never run.
    fn trim_later(&mut self) {
        if self.trim.is_set() || !self.entries.over_budget() {
            return;
        }
        self.trim.set(KEEP_RECENT);
        self.ctx.request_repaint_after(KEEP_RECENT);
    }
}

/// Takes the most recently wanted entry off the queue, unless it's stale: then it and the rest
/// (older still) come off as stale instead.
fn next_load<K: Hash + Eq + Clone>(queue: &mut HashMap<K, Instant>, newest: Instant) -> (Option<K>, Vec<K>) {
    let Some((key, wanted)) = queue
        .iter()
        .max_by_key(|(_, wanted)| **wanted)
        .map(|(k, w)| (k.clone(), *w))
    else {
        return (None, Vec::new());
    };
    if newest.checked_sub(STALE).is_some_and(|before| wanted < before) {
        return (None, std::mem::take(queue).into_keys().collect());
    }
    queue.remove(&key);
    (Some(key), Vec::new())
}

/// Bytes of decoded pixels, for the placeholder budget.
fn texture_size(texture: &TextureHandle) -> usize {
    let [width, height] = texture.size();
    width * height * 4
}

fn decode_blurhash(hash: &str) -> Option<ColorImage> {
    let size = PLACEHOLDER_SIZE;
    let pixels = blurhash::decode(hash, size, size, 1.).ok()?;
    Some(ColorImage::from_rgba_unmultiplied(
        [size as usize, size as usize],
        &pixels,
    ))
}

/// Reads the image from the disk cache, or downloads and caches it; or reads a file on disk (a
/// download's poster). Then decodes it, fitted into a texture `max_side` pixels wide and tall at
/// most.
async fn load(client: &Client, key: &Key, path: &Path, max_side: usize) -> anyhow::Result<ColorImage> {
    let bytes = match key {
        Key::Server(req) => match tokio::fs::read(path).await {
            Ok(bytes) if sniff_format(&bytes).is_some() => bytes,
            _ => {
                let bytes = client.image(req).await?;
                sniff_format(&bytes).context("unrecognized image format")?;
                if let Some(dir) = path.parent() {
                    let _ = tokio::fs::create_dir_all(dir).await;
                }
                if let Err(err) = tokio::fs::write(path, &bytes).await {
                    tracing::debug!("couldn't cache image at {}: {err}", path.display());
                }
                bytes
            }
        },
        Key::File(_) => tokio::fs::read(path)
            .await
            .with_context(|| format!("couldn't read {}", path.display()))?,
    };
    tokio::task::spawn_blocking(move || decode(&bytes, max_side)).await?
}

/// Decode limits applied before the pixels are allocated: dimensions from the header and the
/// allocator's budget are both checked by the decoder (see `image::Limits`).
fn decode_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODE_SIDE);
    limits.max_image_height = Some(MAX_DECODE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    limits
}

fn decode(bytes: &[u8], max_side: usize) -> anyhow::Result<ColorImage> {
    let format = sniff_format(bytes).context("unrecognized image format")?;
    let limits = decode_limits();
    // Check the header's dimensions before decoding: a small malformed file must not get as
    // far as a huge allocation.
    let mut probe = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    probe.limits(limits.clone());
    let (width, height) = probe
        .into_dimensions()
        .context("couldn't read the image's dimensions")?;
    limits
        .check_dimensions(width, height)
        .with_context(|| format!("image is {width}x{height}, over the {MAX_DECODE_SIDE}x{MAX_DECODE_SIDE} limit"))?;
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    reader.limits(limits);
    let pixels = reader.decode().context("couldn't decode the image")?.into_rgba8();
    let pixels = fit(pixels, max_side);
    let size = [pixels.width() as usize, pixels.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, pixels.as_raw()))
}

/// Fits an image into `max_side` × `max_side`, keeping its aspect ratio. wgpu refuses a texture
/// bigger than the device's limit (egui only has a debug assertion for it), and the server doesn't
/// upscale, so a big enough source image would otherwise crash release builds.
pub(crate) fn fit(pixels: image::RgbaImage, max_side: usize) -> image::RgbaImage {
    let (width, height) = (pixels.width(), pixels.height());
    if width as usize <= max_side && height as usize <= max_side {
        return pixels;
    }
    let scale = max_side as f32 / width.max(height) as f32;
    let width = ((width as f32 * scale).round() as u32).max(1);
    let height = ((height as f32 * scale).round() as u32).max(1);
    image::imageops::resize(&pixels, width, height, image::imageops::FilterType::Triangle)
}

/// A map that keeps its total size under a budget by dropping the entries used longest ago,
/// except those used within [`KEEP_RECENT`]. A count cap keeps values that cost far more than
/// their size (the blurhash textures) from piling up while they're all new.
struct Lru<K, V> {
    entries: HashMap<K, (V, usize, Instant)>,
    total: usize,
    budget: usize,
    max_entries: usize,
}

impl<K: Hash + Eq + Clone, V> Lru<K, V> {
    fn new(budget: usize) -> Self {
        Self::with_limit(budget, usize::MAX)
    }

    fn with_limit(budget: usize, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            total: 0,
            budget,
            max_entries,
        }
    }

    fn get<Q>(&mut self, key: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let (value, _, used) = self.entries.get_mut(key)?;
        *used = Instant::now();
        Some(value)
    }

    /// The value at `key` without moving it in the eviction order.
    fn peek<Q>(&self, key: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        Some(&self.entries.get(key)?.0)
    }

    /// Inserts or replaces an entry of `size` bytes and returns what was dropped to make room.
    fn insert(&mut self, key: K, value: V, size: usize) -> Vec<V> {
        self.insert_at(key, value, size, Instant::now())
    }

    fn insert_at(&mut self, key: K, value: V, size: usize, now: Instant) -> Vec<V> {
        if let Some((_, old, _)) = self.entries.insert(key, (value, size, now)) {
            self.total -= old;
        }
        self.total += size;
        self.trim(now)
    }

    fn over_budget(&self) -> bool {
        self.total > self.budget
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Drops the entries used longest ago, until under the budget or only recently used ones
    /// are left, and returns them. Over the count cap, the oldest entries go even if they're
    /// recent: the cap is what keeps many small values from piling up. Entries with no bytes
    /// of their own (a `Failed` image, a `Loading` one) are evictable like any other once
    /// they've aged past `KEEP_RECENT`.
    fn trim(&mut self, now: Instant) -> Vec<V> {
        let mut evicted = Vec::new();
        while self.total > self.budget || self.entries.len() > self.max_entries {
            let over_count = self.entries.len() > self.max_entries;
            let oldest = self
                .entries
                .iter()
                .filter(|(_, (_, _, used))| over_count || now.duration_since(*used) >= KEEP_RECENT)
                .min_by_key(|(_, (_, _, used))| *used)
                .map(|(key, _)| key.clone());
            let Some(key) = oldest else { break };
            if let Some((value, size, _)) = self.entries.remove(&key) {
                self.total -= size;
                evicted.push(value);
            }
        }
        evicted
    }

    fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let (value, size, _) = self.entries.remove(key)?;
        self.total -= size;
        Some(value)
    }

    /// Removes the entries matching `drop` and returns them.
    fn take_where(&mut self, drop: impl Fn(&V) -> bool) -> Vec<V> {
        let keys: Vec<K> = self
            .entries
            .iter()
            .filter(|(_, (value, _, _))| drop(value))
            .map(|(key, _)| key.clone())
            .collect();
        keys.into_iter()
            .filter_map(|key| self.entries.remove(&key))
            .map(|(value, size, _)| {
                self.total -= size;
                value
            })
            .collect()
    }
}

/// The longest id or tag kept in a file name; real ones are 32 hex digits.
const NAME_PART_MAX: usize = 64;

/// A stable FNV-1a hash of a whole value, so distinct long or sanitized ids and tags that share
/// a prefix still get different cache files.
fn hash_part(value: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// A server's id or tag as one safe piece of a file name. The server controls both, so a
/// `../` or a drive letter in one must not reach outside the cache folder: only ASCII letters,
/// digits and `-` stay (real ids and tags are hex), no dots either since `..` names the parent.
/// A short value that is already safe keeps its own name (so existing cache files stay found);
/// anything sanitized or longer is shortened and gets a hash of the full original value, so two
/// distinct values don't collide just because they share their first characters.
fn name_part(value: &str) -> String {
    let clean: String = value
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    if value.len() <= NAME_PART_MAX && clean == value {
        return clean;
    }
    const HASH_DIGITS: usize = 16;
    let prefix_len = NAME_PART_MAX - HASH_DIGITS - 1;
    let prefix: String = clean.chars().take(prefix_len).collect();
    format!("{prefix}-{:016x}", hash_part(value))
}

/// The image tag changes whenever the image does, so it's part of the file name and stale
/// entries are simply never read again. The result is always `dir/<shard>/<name>`.
fn cache_path(dir: &Path, req: &ImageRequest) -> PathBuf {
    let id = name_part(&req.item_id);
    let tag = req.tag.as_deref().map_or_else(|| "none".to_owned(), name_part);
    let shard = id.get(..2).unwrap_or("xx");
    let name = format!(
        "{}-{}-{}-{}-{}x{}",
        id,
        req.image_type.as_str().unwrap_or("Other"),
        req.index.unwrap_or(0),
        tag,
        req.fill_width.unwrap_or(0),
        req.fill_height.unwrap_or(0),
    );
    dir.join(shard).join(name)
}

/// The format from the bytes themselves: a server error page served with `Content-Type: image`
/// must not reach the decoder.
fn sniff_format(bytes: &[u8]) -> Option<image::ImageFormat> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some(image::ImageFormat::Jpeg),
        [0x89, b'P', b'N', b'G', ..] => Some(image::ImageFormat::Png),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(image::ImageFormat::WebP),
        [b'G', b'I', b'F', b'8', ..] => Some(image::ImageFormat::Gif),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use egui::{Color32, ColorImage};
    use image::ImageEncoder as _;
    use jellyfin::Client;
    use jellyfin::models::ImageType;

    use super::{
        Entry, ImageCache, KEEP_RECENT, Key, Lru, MEMORY_BUDGET, STALE, TEXTURE_OPTIONS, cache_path, decode, next_load,
        retry_after,
    };
    use crate::session::client_info;

    fn request(item_id: &str) -> jellyfin::ImageRequest {
        jellyfin::ImageRequest::new(item_id, ImageType::Primary, Some("tag".into()))
    }

    /// A server image's key in the cache.
    fn key(item_id: &str) -> Key {
        Key::Server(request(item_id))
    }

    /// A cache whose entry budget is small enough for the tests' images to cross it.
    fn cache(ctx: &egui::Context, budget: usize) -> ImageCache {
        let client = Client::new("http://localhost:8096/", client_info("test")).expect("a client");
        let mut cache = ImageCache::new(client, ctx);
        cache.entries = Lru::new(budget);
        cache
    }

    fn texture(ctx: &egui::Context, name: &str) -> egui::TextureHandle {
        ctx.load_texture(name, ColorImage::filled([1, 1], Color32::WHITE), TEXTURE_OPTIONS)
    }

    /// The folders and file under `dir` that `cache_path` names.
    fn parts_below(dir: &std::path::Path, req: &jellyfin::ImageRequest) -> Vec<String> {
        let path = cache_path(dir, req);
        let rest = path.strip_prefix(dir).expect("the path is inside the cache folder");
        rest.components()
            .map(|c| {
                assert!(
                    matches!(c, std::path::Component::Normal(_)),
                    "{c:?} is not a plain name"
                );
                c.as_os_str().to_string_lossy().into_owned()
            })
            .collect()
    }

    /// Exactly two plain names below `dir`: a shard folder and the file.
    fn assert_contained(dir: &std::path::Path, req: &jellyfin::ImageRequest) {
        let parts = parts_below(dir, req);
        assert_eq!(parts.len(), 2, "{req:?} gave {parts:?}");
        for part in parts {
            assert!(part != ".." && part != ".", "{part:?}");
            assert!(!part.contains(['/', '\\', ':']), "{part:?}");
        }
    }

    #[test]
    fn hostile_ids_and_tags_stay_inside_the_cache_folder() {
        let dir = std::path::Path::new("cache-root");
        let long = "a".repeat(10_000);
        for id in [
            "../../x",
            "..",
            "/etc/x",
            "C:\\Windows\\x",
            "\\\\server\\share\\x",
            "",
            "a",
            "\u{e9}\u{4e2d}\u{6587}",
            long.as_str(),
        ] {
            assert_contained(dir, &request(id));
        }
        for tag in ["../..", "a:b?c*", "a/b", "a\\b", ""] {
            let req = jellyfin::ImageRequest::new("0123456789abcdef", ImageType::Primary, Some(tag.into()));
            assert_contained(dir, &req);
        }
        let name = parts_below(dir, &request(&long)).pop().expect("a name");
        assert!(name.len() < 200, "a huge id gave a {} character name", name.len());
    }

    #[test]
    fn long_and_sanitized_ids_do_not_collide_after_truncation() {
        let dir = std::path::Path::new("cache-root");
        let req = |id: &str| jellyfin::ImageRequest::new(id, ImageType::Primary, Some("tag".into()));
        let long_a = format!("{}a", "a".repeat(64));
        let long_b = format!("{}b", "a".repeat(64));
        assert_ne!(cache_path(dir, &req(&long_a)), cache_path(dir, &req(&long_b)));
        assert_ne!(cache_path(dir, &req("a/b")), cache_path(dir, &req("a_b")));
        assert_ne!(cache_path(dir, &req("a/b")), cache_path(dir, &req("a\\b")));
        let tag = |tag: &str| jellyfin::ImageRequest::new("0123", ImageType::Primary, Some(tag.into()));
        let tag_a = format!("{}a", "t".repeat(64));
        let tag_b = format!("{}b", "t".repeat(64));
        assert_ne!(cache_path(dir, &tag(&tag_a)), cache_path(dir, &tag(&tag_b)));
        let name = parts_below(dir, &req(&long_a)).pop().expect("a name");
        assert!(name.len() < 200, "a long id gave a {} character name", name.len());
    }

    #[test]
    fn a_well_formed_request_keeps_its_old_path() {
        let id = "0123456789abcdef0123456789abcdef";
        let tag = "fedcba9876543210fedcba9876543210";
        let req = jellyfin::ImageRequest::new(id, ImageType::Primary, Some(tag.into())).fill_width(320);
        let parts = parts_below(std::path::Path::new("cache-root"), &req);
        assert_eq!(parts[0], "01");
        assert_eq!(
            parts[1],
            "0123456789abcdef0123456789abcdef-Primary-0-fedcba9876543210fedcba9876543210-320x0"
        );
    }

    #[test]
    fn requests_that_differ_get_different_paths() {
        let dir = std::path::Path::new("cache-root");
        let base = jellyfin::ImageRequest::new("0123", ImageType::Primary, Some("aaaa".into())).fill_width(100);
        let mut other_tag = base.clone();
        other_tag.tag = Some("bbbb".into());
        let other_width = base.clone().fill_width(200);
        assert_ne!(cache_path(dir, &base), cache_path(dir, &other_tag));
        assert_ne!(cache_path(dir, &base), cache_path(dir, &other_width));
    }

    #[test]
    fn images_decode_as_rgba() {
        // A red and a blue pixel, which must come out in RGBA order, not swapped to BGRA.
        let pixels = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).expect("2x1");
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(pixels.as_raw(), 2, 1, image::ExtendedColorType::Rgba8)
            .expect("encode");
        let decoded = decode(&png, 4096).expect("decode");
        assert_eq!(decoded.size, [2, 1]);
        assert_eq!(decoded.pixels[0], egui::Color32::from_rgb(255, 0, 0));
        assert_eq!(decoded.pixels[1], egui::Color32::from_rgb(0, 0, 255));
    }

    /// Standard PNG CRC32, for patching a header in a test.
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 0 {
                    crc >> 1
                } else {
                    (crc >> 1) ^ 0xEDB8_8320
                };
            }
        }
        !crc
    }

    #[test]
    fn absurd_dimensions_are_rejected_before_decoding() {
        // A tiny PNG whose IHDR claims an absurd size, with a matching CRC so the header itself
        // is valid: the dimension check must reject it before any pixels are allocated.
        let pixels = image::RgbaImage::from_raw(1, 1, vec![255; 4]).expect("1x1");
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(pixels.as_raw(), 1, 1, image::ExtendedColorType::Rgba8)
            .expect("encode");
        png[16..20].copy_from_slice(&50_000u32.to_be_bytes());
        png[20..24].copy_from_slice(&50_000u32.to_be_bytes());
        let crc = crc32(&png[12..29]);
        png[29..33].copy_from_slice(&crc.to_be_bytes());
        let err = decode(&png, 4096).expect_err("the header is over the decode limit");
        let text = format!("{err:#}");
        assert!(text.contains("limit"), "{text}");
    }

    #[test]
    fn images_bigger_than_the_texture_limit_are_scaled_down() {
        let pixels = image::RgbaImage::from_raw(4, 2, vec![255; 4 * 2 * 4]).expect("4x2");
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(pixels.as_raw(), 4, 2, image::ExtendedColorType::Rgba8)
            .expect("encode");
        let decoded = decode(&png, 2).expect("decode");
        assert_eq!(decoded.size, [2, 1], "fitted into 2x2, keeping the aspect ratio");
    }

    #[test]
    fn a_finished_load_is_uploaded() {
        let ctx = egui::Context::default();
        let mut cache = cache(&ctx, MEMORY_BUDGET);
        let key = key("a");
        cache.entries.insert(key.clone(), Entry::Loading, 0);
        cache.running = 1;
        let pixels = ColorImage::filled([2, 2], Color32::WHITE);
        cache
            .loading_from
            .send((key.clone(), "test".into(), Ok(pixels)))
            .expect("the cache is listening");
        cache.tick();
        assert_eq!(cache.running, 0, "the slot is free again");
        assert!(matches!(cache.entries.get(&key), Some(Entry::Ready(_))));
    }

    /// Sends `result` for `key` as a finished load and ticks.
    fn finish(cache: &mut ImageCache, key: &Key, result: anyhow::Result<ColorImage>) {
        cache.running += 1;
        cache
            .loading_from
            .send((key.clone(), "test".into(), result))
            .expect("the cache is listening");
        cache.tick();
    }

    #[test]
    fn a_failed_image_is_asked_for_again_after_the_backoff() {
        let ctx = egui::Context::default();
        let mut cache = cache(&ctx, MEMORY_BUDGET);
        let key = key("a");
        let t0 = Instant::now();
        finish(&mut cache, &key, Err(anyhow::anyhow!("the server restarted")));
        assert!(matches!(cache.entries.get(&key), Some(Entry::Failed(_))));
        assert_eq!(cache.failures.get(&key), Some(&1));

        // Well inside the backoff: still failed, nothing queued.
        assert!(cache.get_key_at(key.clone(), t0 + Duration::from_secs(5)).is_none());
        assert!(matches!(cache.entries.get(&key), Some(Entry::Failed(_))));
        assert!(cache.queue.is_empty());

        // Past it: queued again.
        cache.get_key_at(key.clone(), t0 + Duration::from_secs(31));
        assert!(matches!(cache.entries.get(&key), Some(Entry::Loading)));
        assert!(cache.queue.contains_key(&key));
    }

    #[test]
    fn repeated_failures_wait_longer_up_to_a_cap() {
        assert_eq!(retry_after(1), Duration::from_secs(30));
        assert_eq!(retry_after(2), Duration::from_secs(60));
        assert_eq!(retry_after(3), Duration::from_secs(120));
        assert_eq!(retry_after(4), Duration::from_secs(240));
        assert_eq!(retry_after(40), Duration::from_secs(240));

        let ctx = egui::Context::default();
        let mut cache = cache(&ctx, MEMORY_BUDGET);
        let key = key("a");
        finish(&mut cache, &key, Err(anyhow::anyhow!("no")));
        let t0 = Instant::now();
        cache.get_key_at(key.clone(), t0 + Duration::from_secs(31));
        finish(&mut cache, &key, Err(anyhow::anyhow!("still no")));
        assert_eq!(cache.failures.get(&key), Some(&2));
        // The second failure needs a minute, not half of one.
        let t1 = Instant::now();
        assert!(cache.get_key_at(key.clone(), t1 + Duration::from_secs(31)).is_none());
        assert!(cache.queue.is_empty());
        cache.get_key_at(key.clone(), t1 + Duration::from_secs(61));
        assert!(cache.queue.contains_key(&key));
    }

    #[test]
    fn a_success_after_a_failure_clears_the_count() {
        let ctx = egui::Context::default();
        let mut cache = cache(&ctx, MEMORY_BUDGET);
        let key = key("a");
        finish(&mut cache, &key, Err(anyhow::anyhow!("no")));
        assert_eq!(cache.failures.get(&key), Some(&1));
        finish(&mut cache, &key, Ok(ColorImage::filled([2, 2], Color32::WHITE)));
        assert!(cache.failures.is_empty());
        assert!(matches!(cache.entries.get(&key), Some(Entry::Ready(_))));
    }

    #[test]
    fn a_poster_file_loads_from_disk() {
        let _config = crate::ui_tests::ConfigDir::new("images-file");
        let ctx = egui::Context::default();
        let mut cache = cache(&ctx, MEMORY_BUDGET);
        let dir = std::env::temp_dir().join(format!("tabbyfin-image-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        // A red and a blue pixel, as a download's poster is on disk.
        let path = dir.join("primary.png");
        let pixels = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).expect("2x1");
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(pixels.as_raw(), 2, 1, image::ExtendedColorType::Rgba8)
            .expect("encode");
        std::fs::write(&path, &png).expect("the poster");

        assert!(cache.get_file(&path).is_none(), "the first frame queues it");
        let texture = load_until(&mut cache, &Key::File(path.clone()));
        assert_eq!(texture.size(), [2, 1]);
        assert!(matches!(cache.entries.get(&Key::File(path)), Some(Entry::Ready(_))));

        // A file that isn't there fails like a broken image, without asking the server.
        let missing = dir.join("gone.png");
        assert!(cache.get_file(&missing).is_none());
        let start = Instant::now();
        while !matches!(cache.entries.get(&Key::File(missing.clone())), Some(Entry::Failed(_))) {
            cache.tick();
            assert!(start.elapsed() < std::time::Duration::from_secs(10), "it never failed");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ticks the cache as frames would until `key` has a texture.
    fn load_until(cache: &mut ImageCache, key: &Key) -> egui::TextureHandle {
        let start = Instant::now();
        loop {
            cache.tick();
            if let Some(Entry::Ready(texture)) = cache.entries.get(key) {
                return texture.clone();
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(10), "it never loaded");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn the_delayed_trim_frees_aged_images_and_asks_for_its_frame() {
        let ctx = egui::Context::default();
        let mut cache = cache(&ctx, 60);
        let long_ago = Instant::now() - KEEP_RECENT * 2;
        // Two images loaded a while ago, together over the budget.
        for (index, id) in ["a", "b"].into_iter().enumerate() {
            let key = key(id);
            cache.entries.insert(key.clone(), Entry::Loading, 0);
            cache
                .entries
                .insert_at(key, Entry::Ready(texture(&ctx, &format!("t{index}"))), 40, long_ago);
        }
        assert_eq!(cache.entries.total, 80);
        cache.trim_later();
        assert!(cache.trim.is_set(), "the trim is armed");
        assert!(
            ctx.has_requested_repaint(),
            "and it asks for the frame that runs it, even if the app is idle"
        );
        // That frame: the oldest goes at its deadline, not on the next insert.
        cache.trim.set(Duration::ZERO);
        cache.tick();
        assert_eq!(cache.entries.total, 40);
        assert_eq!(cache.entries.entries.len(), 1);
    }

    #[test]
    fn a_trim_that_cannot_drop_everything_rearms_itself() {
        let ctx = egui::Context::default();
        let mut cache = cache(&ctx, usize::MAX);
        let long_ago = Instant::now() - KEEP_RECENT * 2;
        for (id, size, used) in [("a", 40, long_ago), ("b", 80, Instant::now())] {
            let key = key(id);
            cache.entries.insert(key.clone(), Entry::Loading, 0);
            cache
                .entries
                .insert_at(key, Entry::Ready(texture(&ctx, id)), size, used);
        }
        // Over the budget: the aged one can go, the recent one can't yet.
        cache.entries.budget = 50;
        cache.trim.set(Duration::ZERO);
        cache.tick();
        assert_eq!(cache.entries.total, 80);
        assert!(cache.trim.is_set(), "the trim comes back once the recent image ages");
        assert!(ctx.has_requested_repaint(), "and asks for that frame");
    }

    #[test]
    fn the_most_recently_wanted_image_loads_first() {
        let now = Instant::now();
        let mut queue = HashMap::from([("old", now - Duration::from_millis(10)), ("new", now)]);
        assert_eq!(next_load(&mut queue, now), (Some("new"), vec![]));
        assert_eq!(next_load(&mut queue, now), (Some("old"), vec![]));
        assert_eq!(next_load(&mut queue, now), (None, vec![]));
    }

    #[test]
    fn images_scrolled_past_are_dropped_unloaded() {
        let now = Instant::now();
        let long_ago = now - STALE * 4;
        let mut queue = HashMap::from([("a", long_ago), ("b", long_ago - STALE)]);
        let (next, mut stale) = next_load(&mut queue, now);
        stale.sort();
        assert_eq!((next, stale), (None, vec!["a", "b"]));
        assert!(queue.is_empty());
    }

    #[test]
    fn the_least_recently_used_go_first() {
        let start = Instant::now();
        let later = |secs| start + Duration::from_secs(secs);
        let mut lru = Lru::new(100);
        lru.insert_at("a", 'a', 40, later(0));
        lru.insert_at("b", 'b', 40, later(1));
        // Touching "a" makes "b" the oldest.
        lru.entries.get_mut("a").expect("a").2 = later(2);
        let evicted = lru.insert_at("c", 'c', 40, later(60));
        assert_eq!(evicted, ['b']);
        assert_eq!(lru.total, 80);
        assert!(lru.entries.contains_key("a") && lru.entries.contains_key("c"));
    }

    #[test]
    fn aged_zero_size_entries_are_evictable() {
        // A Failed image holds no bytes of its own, but must not be pinned by that.
        let now = Instant::now();
        let long_ago = now - KEEP_RECENT * 2;
        let mut lru = Lru::new(10);
        lru.insert_at("failed", 'f', 0, long_ago);
        let evicted = lru.insert_at("big", 'b', 80, now);
        assert_eq!(evicted, ['f']);
        assert_eq!(lru.total, 80);
        assert!(lru.entries.contains_key("big"));
    }

    #[test]
    fn recently_used_entries_stay_over_the_budget() {
        let now = Instant::now();
        let mut lru = Lru::new(100);
        lru.insert_at("a", 'a', 80, now);
        let evicted = lru.insert_at("b", 'b', 80, now + KEEP_RECENT / 2);
        assert!(evicted.is_empty());
        assert_eq!(lru.total, 160);
        // Once "a" is old enough, the next insert drops it.
        let evicted = lru.insert_at("c", 'c', 10, now + KEEP_RECENT * 2);
        assert_eq!(evicted, ['a']);
    }

    #[test]
    fn the_count_cap_drops_entries_that_are_still_recent() {
        let now = Instant::now();
        let mut lru = Lru::with_limit(usize::MAX, 2);
        lru.insert_at("a", 'a', 1, now);
        lru.insert_at("b", 'b', 1, now + Duration::from_secs(1));
        let evicted = lru.insert_at("c", 'c', 1, now + Duration::from_secs(2));
        assert_eq!(evicted, ['a'], "the oldest goes even though it's recent");
        assert_eq!(lru.entries.len(), 2);
    }

    #[test]
    fn replacing_an_entry_updates_the_total() {
        let now = Instant::now();
        let mut lru = Lru::new(100);
        lru.insert_at("a", 'a', 0, now);
        lru.insert_at("a", 'A', 30, now);
        assert_eq!(lru.total, 30);
        assert_eq!(lru.take_where(|v| *v == 'A'), ['A']);
        assert_eq!(lru.total, 0);
    }
}
