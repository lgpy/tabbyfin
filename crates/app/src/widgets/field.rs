//! The app's text fields: a muted label above a roomy single-line field, sunk into the surface
//! (the fill and outline come from the theme tokens). The edit state lives in the caller's
//! state; `mutate` picks it out of the app state for the field's on_edit, and `edit` is the
//! same field read for drawing.

use rune::tok::type_;
use rune::{Color, El, TextEdit, Tx, row, text, text_input};

use crate::app::State;
use crate::keyboard::Kind;
use crate::theme::{Tokens, text as text_style};

/// A field's name above it, in the muted ink. (The gap below it is the column's.)
pub fn label(line: &str, tokens: &Tokens, scale: f32) -> El {
    text(line.to_owned())
        .font(text_style::style("sm", scale))
        .color(tokens.ink_muted)
}

/// The room a trailing button takes at a field's right end.
#[allow(dead_code)]
pub const TRAILING: f32 = 36.;

/// A single-line field over the width it's given: sunk into the surface, its text in the
/// body's larger size with room around it. `hint` shows only while the field is empty.
/// `leading`/`trailing` are icon elements drawn inside the field's ends (a search magnifier,
/// a password's eye); `on_submit` runs on Enter.
#[allow(clippy::too_many_arguments)]
pub fn single_line<F, S>(
    key: &'static str,
    label: &str,
    edit: &TextEdit,
    mutate: F,
    hint: &str,
    kind: Kind,
    tokens: &Tokens,
    scale: f32,
    leading: Option<El>,
    trailing: Option<El>,
    on_submit: S,
) -> El
where
    F: Fn(&mut State) -> &mut TextEdit + 'static,
    S: Fn(&mut State, &mut Tx) + 'static,
{
    let focused = edit.focused;
    // Secure masking is the caller's doing (field::password clones the edit and sets it);
    // this clone is only the display copy for that.
    let shown = edit.clone();
    let mut input = text_input(&shown, text_style::style("base", scale))
        .key(key)
        .label(label.to_owned())
        .grow(1.0)
        .shrink()
        .color(tokens.ink)
        .fill(Color::TRANSPARENT)
        .input_mode(kind.input_mode())
        .single_line()
        .on_edit(mutate)
        .on_submit(on_submit);
    if !hint.is_empty() && !focused {
        input = input.placeholder(hint.to_owned(), tokens.ink_muted);
    }
    let _ = type_::BODY;
    let outline = if focused { tokens.brand } else { tokens.surface_border };
    let mut outer = row()
        .key(format!("{key}-box"))
        .w_full()
        .center_y()
        .fill(tokens.inset)
        .border(if focused { 2.0 } else { 1.0 }, outline)
        .radius(tokens.radius_control)
        .py(9.0)
        .pl(12.0)
        .pr(12.0);
    if let Some(leading) = leading {
        outer = outer.child(leading);
    }
    outer = outer.child(input);
    if let Some(trailing) = trailing {
        outer = outer.child(trailing);
    }
    outer
}

/// A password field: the single-line field masked unless `show` (the caller owns the eye
/// toggle's state).
#[allow(clippy::too_many_arguments)]
pub fn password<F, S>(
    key: &'static str,
    label: &str,
    edit: &TextEdit,
    mutate: F,
    show: bool,
    kind: Kind,
    tokens: &Tokens,
    scale: f32,
    trailing: Option<El>,
    on_submit: S,
) -> El
where
    F: Fn(&mut State) -> &mut TextEdit + 'static,
    S: Fn(&mut State, &mut Tx) + 'static,
{
    let shown = edit.clone();
    let shown = if show { shown.revealed(true) } else { shown.secure() };
    let _ = kind;
    // Rebuild through single_line with the display edit: the mutate closure still writes the
    // stored one, whose text the clone was taken from this frame.
    single_line(
        key,
        label,
        &shown,
        mutate,
        "",
        Kind::Password,
        tokens,
        scale,
        None,
        trailing,
        on_submit,
    )
}
