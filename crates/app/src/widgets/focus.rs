//! The keyboard's ring: one look for every place the keyboard (focus or a page's cursor) sits
//! on something, so the ring reads the same on a button, a row and a card.

use rune::{El, el};

use crate::theme::Tokens;

/// The ring's width.
pub const WIDTH: f32 = 2.;
/// The space between a control and a ring drawn outside it.
pub const GAP: f32 = 2.;

/// Which side of the shape's edge the ring goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Clear of the shape by GAP, for free-standing controls (bar buttons, selects, pills).
    Outside,
    /// On the shape's own edge, for rows and cards, which sit in lists and scroll areas that
    /// would clip a ring outside them.
    Inside,
}

/// The ring round a `width` by `height` shape, as an overlay element the caller positions
/// (absolute at the shape's corner for Inside, GAP out for Outside — the element itself is
/// already the outside size).
pub fn ring_el(width: f32, height: f32, radius: f32, place: Place, tokens: &Tokens) -> El {
    let (w, h, r) = match place {
        Place::Outside => (width + GAP * 2., height + GAP * 2., radius + GAP),
        Place::Inside => (width, height, radius),
    };
    el()
        .key("focus-ring")
        .size(w, h)
        .radius(r)
        .border(WIDTH, tokens.brand)
}