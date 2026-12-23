//! Text fields. [`input`] is the text itself, which the caller binds with `on_edit`;
//! [`input_box`] and [`search_box`] are what it sits in.

use rune::{El, Icon, TextEdit, Tx, col, icon, row, text_input};
use tabbyfin_i18n::tr;

use super::{Round, icons, owned, phrase};
use crate::screens::State;
use crate::theme::{self, Look};

/// A line of editable text at body size, named by its hint unless it's `labelled_by` something.
pub fn input(look: Look, key: impl Into<String>, edit: &TextEdit, hint: impl Into<String>) -> El {
    let hint: String = hint.into();
    text_input(edit, look.text(theme::BASE))
        .key(owned(key))
        .single_line()
        .grow(1.)
        .color(look.ink)
        .label(hint.clone())
        .placeholder(hint, look.ink_muted)
        .caret(look.brand, look.brand.alpha(0.35))
}

/// The sunk box a field sits in, `glyph` before the text and `trailing` after it.
pub fn input_box(look: Look, glyph: Option<&'static Icon>, input: El, trailing: Option<El>) -> El {
    let mut field = row()
        .w_full()
        .h(42.)
        .px(12.)
        .gap(8.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(look.inset)
        .border(1., look.surface_border)
        .hover_border(look.ink_muted)
        .focus_within_ring(2., -1., look.brand);
    if let Some(glyph) = glyph {
        field = field.child(icon(glyph, 18.).color(look.ink_muted));
    }
    field.child(input).children(trailing)
}

/// The pill a page searches in, with a button that empties it.
pub fn search_box(look: Look, key: &str, input: El, filled: bool, clear: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let mut field = row()
        .w_full()
        .h(52.)
        .pl(18.)
        .pr(10.)
        .gap(10.)
        .items_center()
        .radius(26.)
        .fill(look.inset)
        .border(1., look.surface_border)
        .focus_within_ring(2., -1., look.brand)
        .child(icon(&icons::SEARCH, 22.).color(look.ink_muted))
        .child(input);
    if filled {
        field = field.child(
            Round::new(format!("{key}-clear"), &icons::CLOSE, tr!("shell-clear-search"))
                .size(32., 18.)
                .build(look)
                // Typing goes on where it was.
                .focusable(false)
                .preserve_focus_on_press(true)
                .on_press(clear),
        );
    }
    field
}

/// `label` over its field. The field names itself with `labelled_by(key)`.
pub fn labelled(look: Look, key: impl Into<String>, label: impl Into<String>, field: El) -> El {
    col()
        .w_full()
        .gap(4.)
        .child(phrase(look, theme::SM, look.ink_muted, label).key(owned(key)))
        .child(field)
}
