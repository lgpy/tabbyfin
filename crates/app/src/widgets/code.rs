//! A short code for the user to read off and type somewhere else, such as Quick Connect's:
//! large monospace characters in an inset across the width it's given, split into two halves
//! the way a number is read out. A copy button at the inset's right end puts it on the
//! clipboard, for pasting into a browser on the same machine.

use std::time::Duration;

use rune::{El, Tx, el, row, text};

use crate::app::State;
use crate::i18n::tr;
use crate::theme::{Tokens, text as text_style};

/// The inset's height.
const HEIGHT: f32 = 76.;
/// The characters' size.
const SIZE: f32 = 36.;
/// The space between the two halves, either side of the middle.
const SPLIT: f32 = 14.;
/// The copy button's side, and its room from the inset's right edge.
const BUTTON: f32 = 32.;
const BUTTON_INSET: f32 = 14.;
/// The copy button's icon size, beside the code's large characters.
const ICON: f32 = 22.;
/// How long the copy button shows a check mark after a click.
pub const COPIED_FOR: Duration = Duration::from_millis(1500);

/// The code in its inset, named to AccessKit as the code itself, with its copy button.
/// `copied` shows the check mark instead of the copy icon; `on_copy` runs on the press
/// (it puts the code on the clipboard through the Tx it is handed).
pub fn show<F>(code: &str, tokens: &Tokens, scale: f32, copied: bool, on_copy: F) -> El
where
    F: Fn(&mut State, &mut Tx) + 'static,
{
    let t = tokens;
    let half = code
        .char_indices()
        .nth(code.chars().count() / 2)
        .map_or(code.len(), |(at, _)| at);
    let (left, right) = code.split_at(half);
    let (glyph, label) = if copied {
        ("\u{e5ca}", tr!("widget-copied"))
    } else {
        ("\u{e14d}", tr!("widget-copy-code"))
    };
    row()
        .key("code")
        .role("status")
        .label(code.to_owned())
        .w_full()
        .h(HEIGHT)
        .radius(t.radius_control)
        .fill(t.inset)
        .border(1.0, t.surface_border)
        .center()
        .gap(SPLIT)
        .child(el().grow(1.0))
        .child(text(left.to_owned()).font(mono(size_scaled(SIZE, scale))).color(t.ink))
        .child(text(right.to_owned()).font(mono(size_scaled(SIZE, scale))).color(t.ink))
        .child(el().grow(1.0))
        .child(
            el().key("code-copy")
                .size(BUTTON, BUTTON)
                .radius(BUTTON / 2.)
                .center()
                .role("button")
                .label(label)
                .child(
                    text(glyph)
                        .font(text_style::icon_at(ICON * scale, false))
                        .color(t.ink_muted),
                )
                .on_press_tx(on_copy),
        )
        .pr(BUTTON_INSET)
}

fn size_scaled(size: f32, scale: f32) -> f32 {
    size * scale
}

fn mono(size: f32) -> rune::TextStyle {
    let mut style = text_style::mono(1.0);
    style.size = size;
    style
}
