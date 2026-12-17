//! Seek-bar preview thumbnails from the server's trickplay tiles.
//!
//! The server stores thumbnails in JPEG sheets (by default 10×10 thumbnails of 320 px, 23 MB
//! decoded). A sheet is fetched when the seek bar is hovered over a time it covers, cropped
//! into one image per thumbnail off the UI thread, and kept while it's among the last
//! [`KEEP_SHEETS`] used. Dropping the player page drops it too: a sheet's download is cancelled,
//! and its textures are freed. A thumbnail bigger than the device's largest texture is scaled
//! down as it's cropped.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureHandle, TextureOptions};
use jellyfin::Client;
use jellyfin::models::TrickplayInfo;

use crate::runtime;
use crate::task::{self, Receiver, Sender};

/// Decoded sheets kept at a time: the one under the mouse and its neighbour.
const KEEP_SHEETS: usize = 2;
/// How long a failed sheet stays failed before a hover asks for it again, so a passing
/// network outage doesn't disable previews until the page is rebuilt.
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// Decoded bytes kept at a time. The tile dimensions come from the server, so the sheet
/// count alone bounds nothing; the default tiles (about 23 MiB a sheet) stay well within it.
const SHEET_BYTES: usize = 96 << 20;

/// Thumbnails are shown small and never magnified much, so linear filtering is enough.
const TEXTURE_OPTIONS: TextureOptions = TextureOptions::LINEAR;

pub struct Trickplay {
    client: Client,
    item_id: String,
    media_source_id: String,
    info: TrickplayInfo,
    sheets: HashMap<u32, Sheet>,
    /// Sheet indexes, least recently used first.
    order: Vec<u32>,
    /// Decoded bytes of each ready sheet, for the byte budget (`SHEET_BYTES`).
    sheet_bytes: HashMap<u32, usize>,
    ctx: egui::Context,
    /// Cropped sheets, for [`Trickplay::poll`] to upload as textures.
    loaded: Receiver<(u32, anyhow::Result<Vec<ColorImage>>)>,
    loading_from: Sender<(u32, anyhow::Result<Vec<ColorImage>>)>,
}

enum Sheet {
    Loading,
    /// One texture per thumbnail, in order. A sheet as a single texture with a UV rect per
    /// thumbnail would be one upload instead of up to a hundred, but a sheet can be wider than
    /// the device's largest texture (10×10 tiles of 320 px is 3200 px), and the tiles as their own
    /// textures always fit.
    Ready(Vec<TextureHandle>),
    /// When the load failed. Asked for again once [`RETRY_AFTER`] has passed, so one bad
    /// request doesn't disable the sheet for the page's lifetime.
    Failed(Instant),
}

impl Trickplay {
    pub fn new(
        client: Client,
        item_id: String,
        media_source_id: String,
        info: TrickplayInfo,
        ctx: &egui::Context,
    ) -> Self {
        let (loading_from, loaded) = task::channel(ctx);
        Self {
            client,
            item_id,
            media_source_id,
            info,
            sheets: HashMap::new(),
            order: Vec::new(),
            sheet_bytes: HashMap::new(),
            ctx: ctx.clone(),
            loaded,
            loading_from,
        }
    }

    /// Width over height of a thumbnail.
    pub fn aspect_ratio(&self) -> f32 {
        self.info.width as f32 / self.info.height.max(1) as f32
    }

    /// Turns the sheets that finished loading into textures. Call it each frame while the
    /// previews can be shown; [`Trickplay::thumbnail`] calls it too, so a page that only asks for
    /// thumbnails while hovering still gets its sheet, because the load's completion repaints the
    /// app by itself.
    pub fn poll(&mut self) {
        let completed: Vec<_> = self.loaded.drain().collect();
        for (sheet, result) in completed {
            // Evicted meanwhile: the thumbnails aren't wanted any more.
            if !self.sheets.contains_key(&sheet) {
                continue;
            }
            let loaded = match result {
                Ok(images) => {
                    let bytes = images.iter().map(|image| image.pixels.len() * 4).sum();
                    self.sheet_bytes.insert(sheet, bytes);
                    Sheet::Ready(
                        images
                            .into_iter()
                            .enumerate()
                            .map(|(slot, image)| {
                                let name = format!("trickplay:{}:{sheet}:{slot}", self.item_id);
                                self.ctx.load_texture(name, image, TEXTURE_OPTIONS)
                            })
                            .collect(),
                    )
                }
                Err(err) => {
                    tracing::warn!("couldn't load trickplay sheet {sheet}: {err:#}");
                    Sheet::Failed(Instant::now())
                }
            };
            self.sheets.insert(sheet, loaded);
            // A sheet that lands can cross the byte budget.
            self.evict();
        }
    }

    /// The thumbnail for `position`, or `None` while its sheet loads (see [`Trickplay::poll`]).
    pub fn thumbnail(&mut self, position: Duration) -> Option<TextureHandle> {
        self.poll();
        let (sheet, slot) = locate(&self.info, position)?;
        self.order.retain(|&i| i != sheet);
        self.order.push(sheet);
        match self.sheets.get(&sheet) {
            Some(Sheet::Ready(images)) => return images.get(slot).cloned(),
            // No timer for the retry: a hover asks on every frame it draws the bar.
            Some(Sheet::Failed(at)) if at.elapsed() < RETRY_AFTER => return None,
            Some(Sheet::Loading) => return None,
            _ => {}
        }
        // A sheet over the byte budget on its own isn't worth fetching.
        if sheet_bytes(&self.info) > SHEET_BYTES {
            return None;
        }
        self.sheets.insert(sheet, Sheet::Loading);
        self.evict();
        self.start_load(sheet);
        None
    }

    fn start_load(&mut self, sheet: u32) {
        let (client, item_id, source_id, info) = (
            self.client.clone(),
            self.item_id.clone(),
            self.media_source_id.clone(),
            self.info,
        );
        // The device's largest texture, read where it's known: the crops have to fit into it.
        let max_side = self.ctx.input(|input| input.max_texture_side);
        let sender = self.loading_from.clone();
        let closed = sender.clone();
        runtime::detach(async move {
            let work = async {
                let bytes = client.trickplay_sheet(&item_id, &source_id, info.width, sheet).await?;
                tokio::task::spawn_blocking(move || crop(&bytes, &info, sheet, max_side)).await?
            };
            let result = tokio::select! {
                result = work => Some(result),
                // The player page is gone: the thumbnails aren't wanted any more.
                _ = closed.closed() => None,
            };
            if let Some(result) = result {
                let _ = sender.send((sheet, result));
            }
        });
    }

    fn evict(&mut self) {
        // By count, and by bytes for oversized tiles. The newest sheet (just asked for)
        // always stays.
        while self.order.len() > KEEP_SHEETS
            || (self.order.len() > 1 && self.sheet_bytes.values().sum::<usize>() > SHEET_BYTES)
        {
            let oldest = self.order.remove(0);
            self.sheets.remove(&oldest);
            self.sheet_bytes.remove(&oldest);
        }
    }
}

/// The most a whole sheet of `info`'s tiles can decode to (crops only shrink, past the
/// texture side limit).
fn sheet_bytes(info: &TrickplayInfo) -> usize {
    (info.tile_width as usize)
        .saturating_mul(info.tile_height as usize)
        .saturating_mul(info.width as usize)
        .saturating_mul(info.height as usize)
        .saturating_mul(4)
}

/// Which sheet holds the thumbnail for `position`, and its place in the sheet. The tile grid
/// comes from the server, so a product that doesn't fit a `u32` has no location rather than an
/// overflowing one.
fn locate(info: &TrickplayInfo, position: Duration) -> Option<(u32, usize)> {
    if info.thumbnail_count == 0 || info.interval == 0 {
        return None;
    }
    let per_sheet = info
        .tile_width
        .checked_mul(info.tile_height)
        .filter(|&per_sheet| per_sheet > 0)?;
    // At most `thumbnail_count - 1`, which is a `u32`.
    let index = (position.as_millis() / u128::from(info.interval)).min(u128::from(info.thumbnail_count - 1));
    let index = u32::try_from(index).ok()?;
    Some((index / per_sheet, (index % per_sheet) as usize))
}

/// Decode limits applied before the pixels are allocated, like `images.rs`: a hostile sheet
/// header can't ask the decoder for a huge buffer (the sheet byte budget is only a size check).
const MAX_DECODE_SIDE: u32 = 16384;
const MAX_DECODE_ALLOC: u64 = 512 << 20;

fn decode_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODE_SIDE);
    limits.max_image_height = Some(MAX_DECODE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    limits
}

/// The most thumbnails one sheet is cut into. Sheets in the wild are small grids (10×10 by
/// default); a server asking for thousands per sheet is broken or hostile, and the vector would
/// otherwise be sized from its metadata alone.
const MAX_THUMBNAILS_PER_SHEET: u32 = 4096;

/// Decodes sheet `sheet` and cuts it into its thumbnails (the last sheet may be partly empty),
/// each fitted into a texture `max_side` pixels wide and tall at most. Every count and
/// coordinate below comes from the server's metadata: none sizes an allocation the decoded sheet
/// can't fill, and none overflows.
fn crop(bytes: &[u8], info: &TrickplayInfo, sheet: u32, max_side: usize) -> anyhow::Result<Vec<ColorImage>> {
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    reader.limits(decode_limits());
    let image = reader.decode()?.into_rgba8();
    let Some(per_sheet) = info
        .tile_width
        .checked_mul(info.tile_height)
        .filter(|&per_sheet| per_sheet > 0)
    else {
        return Ok(Vec::new());
    };
    if info.width == 0 || info.height == 0 {
        return Ok(Vec::new());
    }
    let count = info
        .thumbnail_count
        .saturating_sub(sheet.saturating_mul(per_sheet))
        .min(per_sheet);
    // The sheet can be smaller than its metadata claims: only the tiles that fit in the decoded
    // image are there to crop, and the count mustn't size the vector past them.
    let slots = (image.width() / info.width).saturating_mul(image.height() / info.height);
    let count = count.min(slots).min(MAX_THUMBNAILS_PER_SHEET);
    let mut thumbnails = Vec::with_capacity(count as usize);
    for slot in 0..count {
        let (Some(x), Some(y)) = (
            (slot % info.tile_width).checked_mul(info.width),
            (slot / info.tile_width).checked_mul(info.height),
        ) else {
            break;
        };
        let (Some(right), Some(bottom)) = (x.checked_add(info.width), y.checked_add(info.height)) else {
            break;
        };
        if right > image.width() || bottom > image.height() {
            break;
        }
        let thumbnail = image::imageops::crop_imm(&image, x, y, info.width, info.height).to_image();
        let thumbnail = crate::images::fit(thumbnail, max_side);
        let size = [thumbnail.width() as usize, thumbnail.height() as usize];
        thumbnails.push(ColorImage::from_rgba_unmultiplied(size, thumbnail.as_raw()));
    }
    Ok(thumbnails)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use image::ImageEncoder as _;
    use jellyfin::models::TrickplayInfo;

    use super::{RETRY_AFTER, Sheet, Trickplay, crop, locate};

    fn info(thumbnail_count: u32) -> TrickplayInfo {
        TrickplayInfo {
            width: 320,
            height: 180,
            tile_width: 10,
            tile_height: 10,
            thumbnail_count,
            interval: 10_000,
        }
    }

    /// A trickplay over a client that isn't listening: loads start and fail, which is
    /// enough to see which states a hover moves a failed sheet through.
    fn trickplay() -> Trickplay {
        let client =
            jellyfin::Client::new("http://localhost:8096/", crate::session::client_info("test")).expect("a client");
        Trickplay::new(
            client,
            "item".into(),
            "source".into(),
            info(100),
            &egui::Context::default(),
        )
    }

    #[test]
    fn a_failed_sheet_is_asked_for_again_after_the_backoff() {
        let mut trickplay = trickplay();
        trickplay.sheets.insert(0, Sheet::Failed(std::time::Instant::now()));
        // Inside the backoff: still failed, nothing loading.
        assert!(trickplay.thumbnail(Duration::ZERO).is_none());
        assert!(matches!(trickplay.sheets.get(&0), Some(Sheet::Failed(_))));

        // Past it: the sheet loads again (and fails again, against the test's client,
        // which is the next round's concern, not this one's).
        let before = std::time::Instant::now() - RETRY_AFTER - Duration::from_secs(1);
        trickplay.sheets.insert(0, Sheet::Failed(before));
        assert!(trickplay.thumbnail(Duration::ZERO).is_none());
        assert!(matches!(trickplay.sheets.get(&0), Some(Sheet::Loading)));
    }

    #[test]
    fn a_sheet_whole_decoded_is_bounded_in_bytes() {
        // The default tiles decode to 100 × 320×180×4 ≈ 23 MiB a sheet: under the budget.
        assert!(super::sheet_bytes(&info(100)) < super::SHEET_BYTES);
        // A server advertising 8192-px tiles would decode to ~2.5 GiB a sheet: never fetched.
        let huge = TrickplayInfo {
            width: 8192,
            height: 8192,
            tile_width: 10,
            tile_height: 10,
            thumbnail_count: 100,
            interval: 10_000,
        };
        assert!(super::sheet_bytes(&huge) > super::SHEET_BYTES);
    }

    #[test]
    fn positions_map_to_sheets_and_slots() {
        let info = info(250);
        assert_eq!(locate(&info, Duration::ZERO), Some((0, 0)));
        assert_eq!(locate(&info, Duration::from_secs(19)), Some((0, 1)));
        assert_eq!(locate(&info, Duration::from_secs(1000)), Some((1, 0)));
        assert_eq!(locate(&info, Duration::from_secs(2_345)), Some((2, 34)));
        // Past the last thumbnail: the last one.
        assert_eq!(locate(&info, Duration::from_secs(99_999)), Some((2, 49)));
    }

    #[test]
    fn no_thumbnails_no_location() {
        assert_eq!(locate(&info(0), Duration::from_secs(5)), None);
    }

    /// A solid sheet of `width` × `height` pixels, JPEG-encoded.
    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let sheet = image::RgbImage::from_pixel(width, height, image::Rgb([0, 0, 0]));
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
            .write_image(sheet.as_raw(), width, height, image::ExtendedColorType::Rgb8)
            .expect("encode");
        jpeg
    }

    /// The tile grid is server metadata: a product that doesn't fit, or one bigger than the
    /// decoded sheet, must neither overflow nor size a huge allocation.
    #[test]
    fn a_crafted_tile_grid_yields_no_location_and_no_thumbnails() {
        let huge = TrickplayInfo {
            width: 1,
            height: 1,
            tile_width: 65_536,
            tile_height: 65_536,
            thumbnail_count: u32::MAX,
            interval: 10_000,
        };
        assert_eq!(locate(&huge, Duration::from_secs(5)), None);
        let thumbnails = crop(&jpeg(16, 16), &huge, 0, 4096).expect("crop");
        assert!(thumbnails.is_empty(), "{} thumbnails", thumbnails.len());
    }

    /// A thumbnail count past what the decoded sheet holds crops only the tiles that are there.
    #[test]
    fn a_sheet_crops_no_more_thumbnails_than_it_holds() {
        let info = TrickplayInfo {
            width: 8,
            height: 8,
            tile_width: 100,
            tile_height: 100,
            thumbnail_count: 1_000_000,
            interval: 10_000,
        };
        let thumbnails = crop(&jpeg(8, 8), &info, 0, 4096).expect("crop");
        assert_eq!(thumbnails.len(), 1);
    }

    /// A sheet header claiming dimensions over the decode limit is rejected before its
    /// pixels are allocated, even when the file is tiny.
    #[test]
    fn a_huge_sheet_header_is_refused() {
        let sheet = image::RgbImage::from_pixel(16, 16, image::Rgb([0, 0, 0]));
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
            .write_image(sheet.as_raw(), 16, 16, image::ExtendedColorType::Rgb8)
            .expect("encode");
        // Patch the SOF0 marker's height and width to 20,000 x 20,000.
        let sof = (0..jpeg.len() - 9)
            .find(|&i| jpeg[i] == 0xff && jpeg[i + 1] == 0xc0)
            .expect("a baseline JPEG SOF0 marker");
        let huge = 20_000u16.to_be_bytes();
        jpeg[sof + 5..sof + 7].copy_from_slice(&huge);
        jpeg[sof + 7..sof + 9].copy_from_slice(&huge);
        let error = crop(&jpeg, &info(1), 0, 4096).expect_err("the huge sheet is refused");
        assert!(
            error.to_string().to_lowercase().contains("limit"),
            "unexpected error: {error:#}"
        );
    }

    #[test]
    fn a_sheet_is_cut_into_its_thumbnails() {
        // A 2×2 sheet of 8×8 tiles: red, green, blue, and white, which the third thumbnail
        // doesn't use (the count is 3).
        let tiles = [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
        let mut pixels = Vec::with_capacity(16 * 16 * 3);
        for y in 0..16 {
            for x in 0..16 {
                pixels.extend_from_slice(&tiles[(y / 8) * 2 + x / 8]);
            }
        }
        let sheet = image::RgbImage::from_raw(16, 16, pixels).expect("16x16");
        let mut jpeg = Vec::new();
        // JPEG has no alpha, so the sheet is RGB (the crops come out RGBA anyway).
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
            .write_image(sheet.as_raw(), 16, 16, image::ExtendedColorType::Rgb8)
            .expect("encode");
        let info = TrickplayInfo {
            width: 8,
            height: 8,
            tile_width: 2,
            tile_height: 2,
            thumbnail_count: 3,
            interval: 10_000,
        };
        let thumbnails = crop(&jpeg, &info, 0, 4096).expect("crop");
        assert_eq!(thumbnails.len(), 3);
        let middle = |thumbnail: &egui::ColorImage| thumbnail.pixels[8 * 4 + 4];
        let near = |pixel: egui::Color32, [red, green, blue]: [u8; 3]| {
            pixel.r().abs_diff(red) < 12 && pixel.g().abs_diff(green) < 12 && pixel.b().abs_diff(blue) < 12
        };
        for (thumbnail, tile) in thumbnails.iter().zip(tiles) {
            assert_eq!(thumbnail.size, [8, 8]);
            assert!(near(middle(thumbnail), tile), "{:?} isn't {tile:?}", middle(thumbnail));
        }
    }
}
