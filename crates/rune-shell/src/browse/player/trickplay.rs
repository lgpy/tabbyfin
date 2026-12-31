//! Seek-bar preview thumbnails from the server's trickplay tiles.
//!
//! The server stores thumbnails in JPEG sheets (by default 10×10 thumbnails of 320 px). A sheet
//! is fetched when the seek bar is hovered over a time it covers, decoded by Rune's image cache
//! off the UI thread, cropped into one `Pixels` per thumbnail, and kept while it's among the
//! last [`KEEP_SHEETS`] used. A thumbnail bigger than Rune's largest side is scaled down as
//! it's cropped.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use jellyfin::Client;
use jellyfin::models::TrickplayInfo;
use rune::image::{Image, ImageCache, ImageId, ImageLimits};
use rune::{Pixels, Waker};
use tabbyfin_core::runtime::Task;
use tabbyfin_core::trickplay::{locate, sheet_bytes};

use super::PlayerPage;
use crate::browse::Work;

/// Decoded sheets kept at a time: the one under the mouse and its neighbour.
const KEEP_SHEETS: usize = 2;
/// How long a failed sheet stays failed before a hover asks for it again.
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// Decoded bytes kept at a time.
const SHEET_BYTES: usize = 96 << 20;
/// The most thumbnails one sheet is cut into; a server asking for more is broken or hostile.
const MAX_THUMBNAILS_PER_SHEET: u32 = 4096;
/// Rune's largest image and texture side, used to cap oversized tiles.
const MAX_TILE_SIDE: u32 = 8192;

/// Seek-bar previews for one playing version: downloads, decodes and crops its tile sheets.
pub(super) struct Trickplay {
    client: Client,
    item_id: String,
    media_source_id: String,
    info: TrickplayInfo,
    cache: ImageCache,
    wake: Waker,
    sheets: HashMap<u32, Sheet>,
    /// Sheet indexes, least recently used first.
    order: Vec<u32>,
    /// Decoded bytes of each ready sheet, for the byte budget.
    bytes: HashMap<u32, usize>,
    downloads: HashMap<u32, Task<jellyfin::Result<Vec<u8>>>>,
}

enum Sheet {
    Loading,
    Decoding(Image),
    Ready(Vec<Pixels>),
    Failed(Instant),
}

impl Trickplay {
    pub(super) fn new(
        client: Client,
        item_id: String,
        media_source_id: String,
        info: TrickplayInfo,
        wake: Waker,
    ) -> Self {
        let cache = ImageCache::new(wake.clone());
        Self {
            client,
            item_id,
            media_source_id,
            info,
            cache,
            wake,
            sheets: HashMap::new(),
            order: Vec::new(),
            bytes: HashMap::new(),
            downloads: HashMap::new(),
        }
    }

    /// Width over height of a thumbnail.
    pub(super) fn aspect_ratio(&self) -> f32 {
        self.info.width as f32 / self.info.height.max(1) as f32
    }

    /// The thumbnail for `position`, once its sheet is ready.
    pub(super) fn thumbnail(&self, position: Duration) -> Option<Pixels> {
        let (sheet, slot) = locate(&self.info, position)?;
        match self.sheets.get(&sheet)? {
            Sheet::Ready(images) => images.get(slot).cloned(),
            _ => None,
        }
    }

    /// Asks for the sheet covering `position`, and starts decoding sheets whose download came in.
    pub(super) fn request(&mut self, position: Duration) -> bool {
        let Some((sheet, _)) = locate(&self.info, position) else {
            return false;
        };
        self.order.retain(|&index| index != sheet);
        self.order.push(sheet);
        match self.sheets.get(&sheet) {
            Some(Sheet::Ready(_) | Sheet::Loading | Sheet::Decoding(_)) => return false,
            Some(Sheet::Failed(at)) if at.elapsed() < RETRY_AFTER => return false,
            _ => {}
        }
        if sheet_bytes(&self.info) > SHEET_BYTES {
            return false;
        }
        self.sheets.insert(sheet, Sheet::Loading);
        self.evict();
        let (client, item_id, source_id) = (self.client.clone(), self.item_id.clone(), self.media_source_id.clone());
        let width = self.info.width;
        let wake = self.wake.clone();
        let task = Task::spawn(move || wake(), async move {
            client.trickplay_sheet(&item_id, &source_id, width, sheet).await
        });
        self.downloads.insert(sheet, task);
        true
    }

    /// Takes in finished downloads and decodes, cropping each ready sheet into its thumbnails.
    pub(super) fn poll(&mut self) -> bool {
        let mut changed = false;
        let keys: Vec<u32> = self.downloads.keys().copied().collect();
        let mut completed = Vec::new();
        for sheet in keys {
            let result = self.downloads.get_mut(&sheet).and_then(Task::poll);
            if let Some(result) = result {
                completed.push((sheet, result));
            }
        }
        for (sheet, result) in completed {
            self.downloads.remove(&sheet);
            if !self.sheets.contains_key(&sheet) {
                continue;
            }
            changed = true;
            match result {
                Ok(bytes) => {
                    let key: ImageId = sheet_key(&self.item_id, &self.media_source_id, sheet);
                    let image = self.cache.load_keyed_with_limits(key, bytes, ImageLimits::new());
                    self.sheets.insert(sheet, Sheet::Decoding(image));
                }
                Err(err) => {
                    tracing::warn!("couldn't load trickplay sheet {sheet}: {err}");
                    self.sheets.insert(sheet, Sheet::Failed(Instant::now()));
                }
            }
        }
        let decoding: Vec<u32> = self
            .sheets
            .iter()
            .filter_map(|(&sheet, state)| match state {
                Sheet::Decoding(image) if image.is_ready() || image.error().is_some() => Some(sheet),
                _ => None,
            })
            .collect();
        for sheet in decoding {
            let Some(Sheet::Decoding(image)) = self.sheets.remove(&sheet) else {
                continue;
            };
            changed = true;
            if let Some(err) = image.error() {
                tracing::warn!("couldn't decode trickplay sheet {sheet}: {err}");
                self.sheets.insert(sheet, Sheet::Failed(Instant::now()));
                continue;
            }
            let Some((width, height, rgba)) = image.pixels().to_rgba() else {
                self.sheets.insert(sheet, Sheet::Failed(Instant::now()));
                continue;
            };
            let tiles = crop(&rgba, width, height, &self.info, sheet, MAX_TILE_SIDE);
            self.bytes.insert(sheet, sheet_bytes(&self.info));
            self.sheets.insert(sheet, Sheet::Ready(tiles));
            self.evict();
        }
        changed
    }

    fn evict(&mut self) {
        while self.order.len() > KEEP_SHEETS
            || (self.order.len() > 1 && self.bytes.values().sum::<usize>() > SHEET_BYTES)
        {
            let oldest = self.order.remove(0);
            self.sheets.remove(&oldest);
            self.bytes.remove(&oldest);
            self.downloads.remove(&oldest);
        }
    }
}

fn sheet_key(item_id: &str, source_id: &str, sheet: u32) -> ImageId {
    let mut key = ImageId::default();
    for (index, part) in key.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let mut hash = std::hash::DefaultHasher::new();
        use std::hash::{Hash, Hasher};
        (index, "trickplay", item_id, source_id, sheet).hash(&mut hash);
        part.copy_from_slice(&hash.finish().to_le_bytes());
    }
    key
}

/// Cuts a decoded sheet into its thumbnails, scaling one that exceeds `max_side`. Every count
/// and coordinate comes from the server's metadata, so none sizes an allocation the decoded sheet
/// can't fill and none overflows.
pub(super) fn crop(
    rgba: &[u8],
    width: u32,
    height: u32,
    info: &TrickplayInfo,
    sheet: u32,
    max_side: u32,
) -> Vec<Pixels> {
    let Some(per_sheet) = info.tile_width.checked_mul(info.tile_height).filter(|&count| count > 0) else {
        return Vec::new();
    };
    if info.width == 0 || info.height == 0 || width == 0 || height == 0 {
        return Vec::new();
    }
    if rgba.len() < (width as usize).saturating_mul(height as usize).saturating_mul(4) {
        return Vec::new();
    }
    let count = info
        .thumbnail_count
        .saturating_sub(sheet.saturating_mul(per_sheet))
        .min(per_sheet);
    let slots = (width / info.width).saturating_mul(height / info.height);
    let count = count.min(slots).min(MAX_THUMBNAILS_PER_SHEET);
    let (tw, th) = (info.width, info.height);
    let max_side = max_side.max(1);
    let (out_w, out_h) = rune::image::scaled_dimensions(tw, th, max_side);
    let mut thumbnails = Vec::with_capacity(count as usize);
    for slot in 0..count {
        let Some(x) = (slot % info.tile_width).checked_mul(tw) else {
            break;
        };
        let Some(y) = (slot / info.tile_width).checked_mul(th) else {
            break;
        };
        let (Some(right), Some(bottom)) = (x.checked_add(tw), y.checked_add(th)) else {
            break;
        };
        if right > width || bottom > height {
            break;
        }
        let mut tile = Vec::with_capacity((tw as usize) * (th as usize) * 4);
        for row in y..bottom {
            let start = ((row as usize) * (width as usize) + (x as usize)) * 4;
            let end = start + (tw as usize) * 4;
            tile.extend_from_slice(&rgba[start..end]);
        }
        let pixels = if (out_w, out_h) != (tw, th) {
            match rune::image::downsample_rgba(tw, th, &tile, out_w, out_h) {
                Ok(scaled) => Pixels::from_rgba(out_w, out_h, scaled),
                Err(_) => continue,
            }
        } else {
            Pixels::from_rgba(tw, th, tile)
        };
        thumbnails.push(pixels);
    }
    thumbnails
}

impl PlayerPage {
    /// Starts the preview loader once the playing version's tile metadata is known.
    pub(super) fn ensure_trickplay(&mut self, work: &mut Work) {
        if self.trickplay.is_some() {
            return;
        }
        let Some(state) = work.services.playback.now_playing() else {
            return;
        };
        let Some(info) = state
            .trickplay
            .get(&state.source.id)
            .and_then(|sets| sets.values().min_by_key(|info| info.width))
            .copied()
        else {
            return;
        };
        let client = work.services.playback.client().clone();
        self.trickplay = Some(Trickplay::new(
            client,
            state.item.id.clone(),
            state.source.id.clone(),
            info,
            work.requests.wake.clone(),
        ));
    }

    /// Asks for the sheet under the hovered time and takes in finished ones.
    pub(super) fn poll_trickplay(&mut self, work: &mut Work) -> bool {
        let Some(trickplay) = &mut self.trickplay else {
            return false;
        };
        let mut changed = false;
        if let (Some(hover), Some(state)) = (self.hover, work.services.playback.now_playing())
            && let Some(duration) = state.duration.filter(|duration| !duration.is_zero())
        {
            changed |= trickplay.request(duration.mul_f32(hover));
        }
        changed |= trickplay.poll();
        changed
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::TrickplayInfo;

    use super::crop;

    fn info(width: u32, height: u32, tile_width: u32, tile_height: u32, thumbnail_count: u32) -> TrickplayInfo {
        TrickplayInfo {
            width,
            height,
            tile_width,
            tile_height,
            thumbnail_count,
            interval: 10_000,
        }
    }

    fn read(pixels: &rune::Pixels) -> (u32, u32, Vec<u8>) {
        pixels
            .with_rgba(|width, height, bytes| (width, height, bytes.to_vec()))
            .expect("raw pixels")
    }

    #[test]
    fn a_sheet_is_cut_into_its_thumbnails() {
        let tiles = [[255u32, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16u32 {
            for x in 0..16u32 {
                let tile = tiles[(y / 8 * 2 + x / 8) as usize];
                rgba.extend_from_slice(&[tile[0] as u8, tile[1] as u8, tile[2] as u8, 255]);
            }
        }
        let info = info(8, 8, 2, 2, 3);
        let thumbnails = crop(&rgba, 16, 16, &info, 0, 4096);
        assert_eq!(thumbnails.len(), 3);
        for (thumbnail, tile) in thumbnails.iter().zip(tiles) {
            let (width, height, bytes) = read(thumbnail);
            assert_eq!((width, height), (8, 8));
            let at = (4 * 8 + 4) * 4;
            let pixel = &bytes[at..at + 4];
            let want = [tile[0] as u8, tile[1] as u8, tile[2] as u8];
            for channel in 0..3 {
                assert!(pixel[channel].abs_diff(want[channel]) <= 2, "{pixel:?} isn't {want:?}");
            }
        }
    }

    #[test]
    fn a_tile_bigger_than_the_limit_is_scaled_as_it_is_cropped() {
        let info = info(64, 32, 1, 1, 1);
        let rgba = vec![50u8; 64 * 32 * 4];
        let thumbnails = crop(&rgba, 64, 32, &info, 0, 32);
        assert_eq!(thumbnails.len(), 1);
        let (width, height, bytes) = read(&thumbnails[0]);
        assert_eq!((width, height), (32, 16));
        assert_eq!(bytes.len(), 32 * 16 * 4);
        assert_eq!(&bytes[0..4], &[50, 50, 50, 50]);
    }

    #[test]
    fn crafted_or_missing_tiles_yield_no_thumbnails() {
        let huge = TrickplayInfo {
            width: 1,
            height: 1,
            tile_width: 65_536,
            tile_height: 65_536,
            thumbnail_count: u32::MAX,
            interval: 10_000,
        };
        assert!(crop(&vec![0; 16 * 16 * 4], 16, 16, &huge, 0, 4096).is_empty());
        let small = info(8, 8, 100, 100, 1_000_000);
        let thumbnails = crop(&vec![255; 8 * 8 * 4], 8, 8, &small, 0, 4096);
        assert_eq!(thumbnails.len(), 1, "only the tile the sheet holds");
        assert!(
            crop(&[0u8; 8], 8, 8, &small, 0, 4096).is_empty(),
            "a short buffer isn't read past"
        );
        let zero = info(0, 8, 10, 10, 10);
        assert!(crop(&[0u8; 16], 4, 4, &zero, 0, 4096).is_empty());
        assert!(crop(&[0u8; 16], 0, 4, &small, 0, 4096).is_empty());
    }
}
