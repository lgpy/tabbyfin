//! A progress bar's track and fill: a round track `height` tall, `fraction` of it filled. One
//! painter for the card's bar over a picture, the hero's and season line's, and the downloads
//! page's, so they share their geometry (the ends are round, the radius half the bar's height)
//! and differ only in the two colours the caller picks.
//!
//! Hand-rolled, not kit's Progress: `bar` takes no `Tokens` or scale, so the foundation's
//! `kit()` cannot be built here, and the kit builder has no per-instance colour or height
//! setters — track and fill come from palette slots and the height from `metrics.progress`
//! (unset by the foundation, 8pt with a rim by default). Callers need both colours per bar
//! (a translucent picture track, the over-video brand) and heights of 4 to 6pt, and a kit bar
//! would also put a `progressbar` role and value on every card thumbnail's decorative fill.

use rune::{Color, El, el, row};

/// The frosted track on a picture: white at about 27 % (premultiplied).
pub const PICTURE_TRACK: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.27,
};

/// A bar `height` tall: `track` over the whole width and `fill` over the first `fraction`
/// (clamped to 0–1) of it.
pub fn bar(fraction: f32, track: Color, fill: Color, height: f32) -> El {
    let fraction = fraction.clamp(0., 1.);
    row()
        .key("progress")
        .w_full()
        .h(height)
        .radius(height / 2.)
        .child(el().key("progress-fill").grow(fraction).h_full().fill(fill))
        .child(
            el().key("progress-track")
                .grow((1. - fraction).max(0.))
                .h_full()
                .fill(track),
        )
}
