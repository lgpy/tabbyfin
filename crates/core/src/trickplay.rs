//! Pure trickplay sheet sizing and thumbnail location policy.
//!
//! Shells own the byte budget, downloads, decoding, cropping, and textures; this module only
//! interprets the server's tile metadata without overflowing or sizing allocations from it.

use std::time::Duration;

use jellyfin::models::TrickplayInfo;

/// The most a whole sheet of `info`'s tiles can decode to (crops only shrink, past the
/// texture side limit).
pub fn sheet_bytes(info: &TrickplayInfo) -> usize {
    (info.tile_width as usize)
        .saturating_mul(info.tile_height as usize)
        .saturating_mul(info.width as usize)
        .saturating_mul(info.height as usize)
        .saturating_mul(4)
}

/// The largest sheet the shells keep decoded at a time.
pub const SHEET_BUDGET: usize = 96 << 20;

/// Whether one sheet of `info` fits the shell's decoded-memory budget.
pub fn within_budget(info: &TrickplayInfo) -> bool {
    sheet_bytes(info) <= SHEET_BUDGET
}

/// The tile's rectangle in its sheet, in pixels: left, top, width and height. A slot past the
/// grid or a rectangle that overflows has no place.
pub fn tile_rect(info: &TrickplayInfo, slot: u32) -> Option<(u32, u32, u32, u32)> {
    let per_sheet = info
        .tile_width
        .checked_mul(info.tile_height)
        .filter(|&per_sheet| per_sheet > 0)?;
    if slot >= per_sheet || info.width == 0 || info.height == 0 {
        return None;
    }
    let left = (slot % info.tile_width).checked_mul(info.width)?;
    let top = (slot / info.tile_width).checked_mul(info.height)?;
    Some((left, top, info.width, info.height))
}

/// Which sheet holds the thumbnail for `position`, and its place in the sheet. The tile grid
/// comes from the server, so a product that doesn't fit a `u32` has no location rather than an
/// overflowing one.
pub fn locate(info: &TrickplayInfo, position: Duration) -> Option<(u32, usize)> {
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::models::TrickplayInfo;

    use super::{locate, sheet_bytes};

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

    #[test]
    fn invalid_or_overflowing_grids_have_no_location() {
        let mut zero_interval = info(100);
        zero_interval.interval = 0;
        assert_eq!(locate(&zero_interval, Duration::from_secs(5)), None);

        let mut zero_width = info(100);
        zero_width.tile_width = 0;
        assert_eq!(locate(&zero_width, Duration::from_secs(5)), None);

        let mut zero_height = info(100);
        zero_height.tile_height = 0;
        assert_eq!(locate(&zero_height, Duration::from_secs(5)), None);

        let huge = TrickplayInfo {
            width: 1,
            height: 1,
            tile_width: 65_536,
            tile_height: 65_536,
            thumbnail_count: u32::MAX,
            interval: 10_000,
        };
        assert_eq!(locate(&huge, Duration::from_secs(5)), None);
    }

    #[test]
    fn slots_map_to_their_tile_rectangles() {
        let tiles = info(250);
        assert_eq!(super::tile_rect(&tiles, 0), Some((0, 0, 320, 180)));
        assert_eq!(super::tile_rect(&tiles, 2), Some((640, 0, 320, 180)));
        assert_eq!(super::tile_rect(&tiles, 34), Some((1280, 540, 320, 180)));
        assert_eq!(super::tile_rect(&tiles, 100), None, "past the grid");
        let huge = TrickplayInfo {
            width: 1,
            height: 1,
            tile_width: 65_536,
            tile_height: 65_536,
            thumbnail_count: u32::MAX,
            interval: 10_000,
        };
        assert_eq!(
            super::tile_rect(&huge, 0),
            None,
            "overflowing dimensions have no rectangle"
        );
        let mut zero = info(1);
        zero.width = 0;
        assert_eq!(super::tile_rect(&zero, 0), None);
    }

    #[test]
    fn sheets_over_the_budget_are_refused() {
        assert!(super::within_budget(&info(100)));
        let huge = TrickplayInfo {
            width: 8192,
            height: 8192,
            tile_width: 10,
            tile_height: 10,
            thumbnail_count: 100,
            interval: 10_000,
        };
        assert!(!super::within_budget(&huge));
    }

    #[test]
    fn sheet_byte_size_counts_rgba_pixels_and_saturates() {
        assert_eq!(sheet_bytes(&info(100)), 10 * 10 * 320 * 180 * 4);

        let mut empty = info(100);
        empty.width = 0;
        assert_eq!(sheet_bytes(&empty), 0);

        let huge = TrickplayInfo {
            width: u32::MAX,
            height: u32::MAX,
            tile_width: u32::MAX,
            tile_height: u32::MAX,
            thumbnail_count: u32::MAX,
            interval: 10_000,
        };
        assert_eq!(sheet_bytes(&huge), usize::MAX);
    }
}
