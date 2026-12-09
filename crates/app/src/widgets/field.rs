//! The app's text fields: a muted label above a roomy single-line field. The field itself is
//! rune-kit's `TextInput` on the foundation `Kit` (fill, radius and the brand focus ring come
//! through the token mapping in `kit.rs`); the edit state lives in the caller's state,
//! `mutate` picks it out for the field's on_edit, and `edit` is the same field read for
//! drawing. `label` stays hand-rolled: kit's `Field` draws its label in the ink at the UI
//! size inside its own group/help scaffolding, where this is the muted small label callers
//! stack above a field they draw themselves.

use rune::{El, TextEdit, Tx, text};
use rune_kit::TextInput;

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

/// A single-line field filling the width it's given: the kit input at the body's larger
/// size with room around it. `hint` shows only while the field is empty and unfocused.
/// `leading`/`trailing` are elements drawn inside the field's ends (a search magnifier,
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
    let k = crate::widgets::kit::kit(tokens, scale);
    // The key goes on the kit's outer box: presses and focus-by-key there route to the
    // single editor inside it, which carries the label's name itself.
    let mut input = TextInput::new(edit)
        .label(label.to_owned())
        .width(None)
        .text_style(text_style::style("base", scale))
        .input_mode(kind.input_mode())
        .on_edit(mutate)
        .on_submit(on_submit);
    if !hint.is_empty() && !focused {
        input = input.placeholder(hint.to_owned());
    }
    if let Some(leading) = leading {
        input = input.leading(leading);
    }
    if let Some(trailing) = trailing {
        input = input.trailing(trailing);
    }
    input.build(&k).key(key)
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
