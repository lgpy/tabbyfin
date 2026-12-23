//! The server's images for Rune: core's disk cache and download, decoded and uploaded by Rune's
//! image cache, with what was seen lately kept in memory.
//!
//! Views ask with [`Pictures::get`] while building. A miss starts a load on Rune's fetch workers
//! and gives a handle that paints nothing until it's ready, when the waker draws the next frame.
//! Rune drops a queued load once no element holds its handle, so what scrolled past isn't
//! fetched; that's why only finished images go into the memory budget here.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use jellyfin::{Client, ImageRequest};
use rune::image::{Image, ImageError, ImageId};
use rune::{ImageCache, Pixels, Waker};
use tabbyfin_core::images::{Lru, cache_path, fetch, retry_after};
use tabbyfin_core::runtime;

/// Decoded images kept in memory, in bytes, as in the egui app.
const MEMORY_BUDGET: usize = 256 << 20;
/// Blurred previews: they're tiny, but one per item seen adds up in a big library.
const PREVIEW_BUDGET: usize = 4 << 20;
/// Previews are decoded at this size and scaled up: they're blurry by design.
const PREVIEW_SIZE: u32 = 32;

pub struct Pictures {
    client: Client,
    dir: PathBuf,
    cache: ImageCache,
    /// An image arrived, or failed, since the last [`Pictures::arrived`].
    news: Arc<AtomicBool>,
    kept: RefCell<Lru<PathBuf, Image>>,
    /// Decoded blurhashes, by hash; `None` for one that doesn't decode.
    previews: RefCell<Lru<String, Option<Pixels>>>,
    /// Loads that failed in a row and when the last one did, for the backoff.
    failed: RefCell<HashMap<PathBuf, (u32, Instant)>>,
    /// Pictures asked for ahead of being shown: a load nothing holds is dropped.
    ahead: RefCell<Vec<Image>>,
    /// Images the frame being built asked for that aren't here yet.
    waiting: Cell<usize>,
}

impl Pictures {
    pub fn new(client: Client, wake: Waker) -> Self {
        let news = Arc::new(AtomicBool::new(false));
        let told = news.clone();
        let wake: Waker = Arc::new(move || {
            told.store(true, Ordering::Release);
            wake();
        });
        Self {
            client,
            dir: tabbyfin_core::config::cache_dir().join("images"),
            cache: ImageCache::new(wake),
            news,
            kept: RefCell::new(Lru::new(MEMORY_BUDGET)),
            previews: RefCell::new(Lru::new(PREVIEW_BUDGET)),
            failed: RefCell::default(),
            ahead: RefCell::new(Vec::new()),
            waiting: Cell::new(0),
        }
    }

    /// The image, ready or on its way; `None` while a failed one waits to be tried again.
    pub fn get(&self, request: &ImageRequest) -> Option<Image> {
        let path = cache_path(&self.dir, request);
        if let Some(image) = self.kept.borrow_mut().get(&path) {
            return Some(image.clone());
        }
        if let Some((failures, at)) = self.failed.borrow().get(&path)
            && at.elapsed() < retry_after(*failures)
        {
            return None;
        }
        // The path has the server's ids, tag and size in it; the server is the client's.
        let key = image_key(self.client.base_url().as_str(), &path);
        let (client, wanted, file) = (self.client.clone(), request.clone(), path.clone());
        let image = self.cache.fetch_keyed(key, move |max| {
            // Runs on a fetch worker, which may wait; the download runs on core's runtime.
            let (sender, receiver) = mpsc::channel();
            runtime::detach(async move {
                let _ = sender.send(fetch(&client, &wanted, &file).await);
            });
            match receiver.recv() {
                Ok(Ok(bytes)) if bytes.len() <= max => Ok(bytes.into()),
                Ok(Ok(bytes)) => Err(ImageError(format!("the image is {} bytes", bytes.len()))),
                Ok(Err(err)) => Err(ImageError(format!("{err:#}"))),
                Err(_) => Err(ImageError("the image load stopped".into())),
            }
        });
        if let Some(err) = image.error() {
            let mut failed = self.failed.borrow_mut();
            let failures = failed.get(&path).map_or(1, |(failures, _)| failures + 1);
            tracing::warn!(item = %request.item_id, "image load failed: {err:?}");
            failed.insert(path, (failures, Instant::now()));
            return None;
        }
        if image.is_ready() {
            self.failed.borrow_mut().remove(&path);
            self.kept
                .borrow_mut()
                .insert(path, image.clone(), image.decoded_bytes());
        } else {
            self.waiting.set(self.waiting.get() + 1);
        }
        Some(image)
    }

    /// Whether an image is in memory, ready to draw.
    pub fn has(&self, request: &ImageRequest) -> bool {
        self.kept.borrow_mut().get(&cache_path(&self.dir, request)).is_some()
    }

    /// The blurred preview a blurhash holds, or `None` if it doesn't decode.
    pub fn preview(&self, hash: &str) -> Option<Pixels> {
        if let Some(preview) = self.previews.borrow_mut().get(hash) {
            return preview.clone();
        }
        let preview = blurhash::decode(hash, PREVIEW_SIZE, PREVIEW_SIZE, 1.)
            .ok()
            .map(|pixels| Pixels::from_rgba(PREVIEW_SIZE, PREVIEW_SIZE, pixels));
        let size = preview
            .as_ref()
            .map_or(0, |_| (PREVIEW_SIZE * PREVIEW_SIZE * 4) as usize);
        self.previews
            .borrow_mut()
            .insert(hash.to_owned(), preview.clone(), size);
        preview
    }

    /// Drops loaded images from memory; they reload from disk or the server when next shown.
    pub fn clear_memory(&self) {
        self.kept.borrow_mut().take_where(|_| true);
    }

    /// Whether an image came or failed since this was last asked: the page is built again for it,
    /// for its size and for the next try.
    pub fn arrived(&self) -> bool {
        self.news.swap(false, Ordering::Acquire)
    }

    /// An image file on disk, such as a download's saved poster, decoded off the frame; `None`
    /// while one held in memory or still decoding isn't ready or can't be read.
    pub fn file(&self, path: &Path) -> Option<Image> {
        if let Some(image) = self.kept.borrow_mut().get(path) {
            return Some(image.clone());
        }
        let image = self.cache.file(path, 0., 1.);
        if let Some(err) = image.error() {
            tracing::warn!(file = %path.display(), "image load failed: {err:?}");
            return None;
        }
        if image.is_ready() {
            self.kept
                .borrow_mut()
                .insert(path.to_path_buf(), image.clone(), image.decoded_bytes());
        } else {
            self.waiting.set(self.waiting.get() + 1);
        }
        Some(image)
    }

    /// Loads pictures before they are shown, keeping their handles alive; the next call lets go
    /// of the ones before.
    pub fn preload(&self, requests: &[ImageRequest]) {
        let images = requests.iter().filter_map(|request| self.get(request)).collect();
        *self.ahead.borrow_mut() = images;
    }

    /// Starts a frame's count of the images it waits for.
    pub fn begin_frame(&self) {
        self.waiting.set(0);
    }

    /// Whether the last frame asked for an image that isn't here yet, for a snapshot to wait on.
    pub fn busy(&self) -> bool {
        self.waiting.get() > 0
    }
}

/// Rune's 32-byte name for an image: its server and its place in the disk cache, which has the
/// item, tag and size in it.
fn image_key(server: &str, path: &Path) -> ImageId {
    let mut key = ImageId::default();
    for (index, part) in key.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let mut hasher = DefaultHasher::new();
        (index, server, path).hash(&mut hasher);
        part.copy_from_slice(&hasher.finish().to_le_bytes());
    }
    key
}
