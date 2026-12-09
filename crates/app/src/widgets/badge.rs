//! The small marks that say something about what they sit on: a status dot beside a row's
//! subtitle, a tick on a watched card, and a label in the player's bars.
//!
//! All hand-rolled: `check` and `dot` have no kit equivalent, and `label` cannot be kit's
//! `Badge` — it takes no `Tokens` (so the foundation's `kit()` cannot be built here), the
//! kit badge has no per-instance fill or ink setters (variant colours only, for the player's
//! over-video label), and the kit badge is a near-square tag where this label is a full pill.

use rune::{Color, El, el, text};

use crate::theme::text as text_style;

/// The tick's circle, its distance from the corner it sits in, and the tick's size.
const CHECK_RADIUS: f32 = 8.;
const CHECK_INSET: f32 = 4.;
const CHECK_ICON: f32 = 12.;
/// A dot inside a row's subtitle.
pub const DOT_SMALL: f32 = 6.;
/// A label's room left and right of its text, and above and below it.
const LABEL_PAD_X: f32 = 8.;
const LABEL_PAD_Y: f32 = 2.;

/// A `brand` circle with a tick, for a card's top-right corner: an element the caller anchors
/// into the corner. Centred by its glyph, so it reads the same on a dark image and a light one.
pub fn check(brand: Color, brand_foreground: Color) -> El {
    el().key("watched-check")
        .size(CHECK_RADIUS * 2. + CHECK_INSET, CHECK_RADIUS * 2. + CHECK_INSET)
        .center()
        .child(
            el().size(CHECK_RADIUS * 2., CHECK_RADIUS * 2.)
                .radius(CHECK_RADIUS)
                .fill(brand)
                .center()
                .child(
                    text("\u{e668}")
                        .font(text_style::icon_at(CHECK_ICON, true))
                        .color(brand_foreground),
                ),
        )
}

/// A status dot `diameter` across in `colour`.
pub fn dot(diameter: f32, colour: Color) -> El {
    el().key("dot")
        .size(diameter, diameter)
        .radius(diameter / 2.)
        .fill(colour)
}

/// `name` in `xs` on a pill of `fill`, fully round at any text size. The colours are the
/// caller's, since what a label sits on (the player's video) can't take the theme's.
pub fn label(name: &str, fill: Color, colour: Color, scale: f32) -> El {
    el().key("badge-label")
        .role("status")
        .label(name.to_owned())
        .h(text_style::XS * scale + 2. * LABEL_PAD_Y)
        .px(LABEL_PAD_X)
        .radius(f32::MAX)
        .fill(fill)
        .center()
        .child(text(name.to_owned()).font(text_style::style("xs", scale)).color(colour))
}
