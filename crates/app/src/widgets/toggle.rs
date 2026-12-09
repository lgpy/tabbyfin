//! The cozy look's on/off switch: a pill track sunk like an inset while off and filled with
//! `brand` while on, with a round knob at the on end. Settings' flags are switches.
//!
//! The switch flips nothing itself: the caller chains `.on_press` and flips its value there
//! (and may refuse, while busy). It is a Tab stop, pressed with Space or Enter like any cozy
//! button, as the egui version's was. The knob sits at its end rather than gliding between
//! them: this port has no per-element animation hook for it, and on reads without motion.
//!
//! At the standard size (`SIZE`) the drawing is kit's `Switch` behind this API: the kit
//! sets the `switch` role, the name and the checked state itself, and `hide_label` keeps the
//! name for screen readers only, as the visible label is the settings row's own. The kit's
//! flat look (foundation `switch_look`) drops its sheen, knob depth and shadows to keep the
//! cozy flat drawing.
//! Any other size stays hand-rolled below: the kit takes only its `ControlSize` table
//! (the foundation's Small entry is exactly this 44 by 24 track), and an explicit pixel
//! size cannot be expressed there.

use rune::{El, el};
use rune_kit::{ControlSize, Switch};

use crate::theme::Tokens;

/// A switch's track, 44 by 24 as Settings' rows drew it; the knob is the track's height less
/// [`KNOB_GAP`] on each side.
pub const SIZE: (f32, f32) = (44., 24.);
const KNOB_GAP: f32 = 3.;

/// A switch for `on` with a track of `size`, called `name` for screen readers. The caller
/// chains `.on_press` to flip its value. At `size == SIZE` this is the kit switch (see the
/// module doc); any other size is the hand-rolled drawing.
pub fn switch_sized(on: bool, name: &str, size: (f32, f32), tokens: &Tokens, _scale: f32) -> El {
    if size == SIZE {
        let k = crate::widgets::kit::kit(tokens, _scale);
        return Switch::new(on)
            .label(name)
            .hide_label()
            .control_size(ControlSize::Small)
            .build(&k)
            .focusable(true);
    }
    let (w, h) = size;
    let knob = h - 2. * KNOB_GAP;
    let knob_x = if on { w - h + KNOB_GAP } else { KNOB_GAP };
    let (fill, outline) = if on {
        (tokens.brand, tokens.brand)
    } else {
        (tokens.inset, tokens.surface_border)
    };
    let knob_fill = if on { tokens.brand_foreground } else { tokens.ink_muted };
    el().key("switch")
        .w(w)
        .h(h)
        .radius(h / 2.)
        .fill(fill)
        .border(1.0, outline)
        .role("switch")
        .label(name.to_owned())
        .checked(on)
        .focusable(true)
        .hover(if on { tokens.brand_hover } else { tokens.inset_hover })
        .child(
            el().key("switch-knob")
                .w(knob)
                .h(knob)
                .radius(knob / 2.)
                .fill(knob_fill)
                .absolute(knob_x, KNOB_GAP),
        )
}

/// A switch at the standard size ([`SIZE`]).
pub fn switch(on: bool, name: &str, tokens: &Tokens, scale: f32) -> El {
    switch_sized(on, name, SIZE, tokens, scale)
}
