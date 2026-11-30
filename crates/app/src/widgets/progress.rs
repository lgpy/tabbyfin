//! A progress bar's track and fill: a round track `bar` tall, `fraction` of it filled. One painter
//! for the card's bar over a picture, the hero's and season line's, and the downloads page's, so
//! they share their geometry (the ends are round, the radius half the bar's height) and differ
//! only in the two colours the caller picks.

use egui::{Color32, CornerRadius, Rect, Ui, pos2};

/// The frosted track on a picture: white at about 27 % (premultiplied).
pub const PICTURE_TRACK: Color32 = Color32::from_rgba_premultiplied(70, 70, 70, 70);

/// Paints `track` over `bar` and `fill` over the first `fraction` of it (clamped to 0–1).
pub fn paint(ui: &Ui, bar: Rect, fraction: f32, track: Color32, fill: Color32) {
    let radius = CornerRadius::same((bar.height() / 2.).ceil() as u8);
    let painter = ui.painter();
    painter.rect_filled(bar, radius, track);
    let filled = Rect::from_min_max(
        bar.min,
        pos2(bar.left() + bar.width() * fraction.clamp(0., 1.), bar.bottom()),
    );
    painter.rect_filled(filled, radius, fill);
}
