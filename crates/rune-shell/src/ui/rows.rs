//! Rows of lists: accounts, a list's entries with their ↑ ↓ ✕, and a setting beside its control.

use rune::{El, Icon, Tx, col, el, icon, row, text};
use tabbyfin_i18n::tr;

use super::{Round, control, icons, owned, phrase};
use crate::screens::State;
use crate::theme::{self, Look};

/// A pastel circle with the name's initial, the same colour every time.
pub fn avatar(look: Look, name: &str, size: f32) -> El {
    let initial = name
        .trim()
        .chars()
        .next()
        .map_or_else(|| "?".to_owned(), |first| first.to_uppercase().collect());
    el().size(size, size)
        .shrink_by(0.)
        .center()
        .radius(size / 2.)
        .fill(theme::avatar(name))
        .child(text(initial).font(look.fixed(size * 0.45)).color(theme::avatar_ink()))
}

/// Someone to pick: an avatar, a name and a muted line, with `trailing` at the end.
pub fn account_row(
    look: Look,
    key: impl Into<String>,
    name: &str,
    line: impl Into<String>,
    label: impl Into<String>,
    trailing: Option<El>,
) -> El {
    let words = col()
        .grow(1.)
        .shrink()
        .child(phrase(look, theme::BASE, look.ink, name.to_owned()).truncate())
        .child(phrase(look, theme::XS, look.ink_muted, line).truncate());
    let account = row()
        .key(owned(key))
        .w_full()
        .min_h(56.)
        .px(12.)
        .gap(12.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(look.inset)
        .hover_fill(look.inset_hover)
        .child(avatar(look, name, 36.))
        .child(words)
        .children(trailing);
    control(account, "button", label).focus_ring(2., -2., look.brand)
}

/// The sunk block a list's plain rows sit in.
pub fn list_block(look: Look, rows: impl IntoIterator<Item = El>) -> El {
    col()
        .w_full()
        .padding(4.)
        .radius(theme::RADIUS)
        .fill(look.inset)
        .border(1., look.surface_border)
        .children(rows)
}

/// A place's number, or the mark of the one that's playing.
pub fn number_slot(look: Look, number: usize, playing: bool) -> El {
    let slot = el().w(28.).shrink_by(0.).center();
    match playing {
        true => slot.child(icon(&icons::PLAY_ARROW, 18.).color(look.brand)),
        false => slot.child(phrase(look, theme::XS, look.ink_muted, number.to_string())),
    }
}

/// A one-line row of a list, `leading` before its title and `trailing` after it, the latter shown
/// while the row is under the pointer or has the focus.
pub fn list_row(
    look: Look,
    key: impl Into<String>,
    leading: Option<El>,
    title: impl Into<String>,
    detail: Option<String>,
    trailing: Option<El>,
) -> El {
    let (title, key) = (title.into(), owned(key));
    let mut line = row()
        .key(key.clone())
        .w_full()
        .min_h(40.)
        .px(8.)
        .gap(8.)
        .items_center()
        .radius(9.)
        .hover_group()
        .group_focus_within(key)
        .hover_fill(look.inset_hover)
        .children(leading)
        .child(
            phrase(look, theme::SM, look.ink, title.clone())
                .truncate()
                .grow(1.)
                .shrink(),
        );
    if let Some(detail) = detail {
        line = line.child(phrase(look, theme::XS, look.ink_muted, detail).nowrap());
    }
    line = line.children(trailing.map(|trailing| trailing.group_opacity(0., 1.)));
    control(line, "listitem", title).focus_ring(2., -2., look.brand)
}

/// The ↑ ↓ ✕ of a list's entry; a `None` is one that can't be pressed here. `act` is told which:
/// -1 up, 1 down, 0 away.
pub fn handles(
    look: Look,
    key: &str,
    up: bool,
    down: bool,
    remove: String,
    act: impl Fn(&mut State, i32, &mut Tx) + 'static,
) -> El {
    let act = std::rc::Rc::new(act);
    let button = |suffix: &str, glyph: &'static Icon, label: String, enabled: bool, by: i32| {
        let act = act.clone();
        Round::new(format!("{key}-{suffix}"), glyph, label)
            .size(30., 18.)
            .disabled(!enabled)
            .build(look)
            .focusable(false)
            .on_press(move |state: &mut State, tx: &mut Tx| act(state, by, tx))
    };
    row()
        .gap(2.)
        .shrink_by(0.)
        .child(button("up", &icons::ARROW_UPWARD, tr!("widget-move-up"), up, -1))
        .child(button("down", &icons::ARROW_DOWNWARD, tr!("widget-move-down"), down, 1))
        .child(button("remove", &icons::CLOSE, remove, true, 0))
}

/// A page's or a section's title.
pub fn section_title(look: Look, words: impl Into<String>) -> El {
    phrase(look, theme::XL, look.ink, words).role("heading")
}

/// A setting: its name and what it does at the left, its control at the right.
pub fn setting_row(look: Look, key: &str, title: impl Into<String>, line: Option<String>, control: El) -> El {
    let mut words = col()
        .grow(1.)
        .shrink()
        .gap(2.)
        .child(phrase(look, theme::BASE, look.ink, title).key(format!("{key}-title")));
    if let Some(line) = line {
        words = words.child(phrase(look, theme::SM, look.ink_muted, line).key(format!("{key}-line")));
    }
    row()
        .key(format!("{key}-row"))
        .w_full()
        .min_h(56.)
        .py(8.)
        .gap(24.)
        .items_center()
        .child(words)
        .child(control.shrink_by(0.))
}
