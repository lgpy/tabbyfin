//! A one-line row of a list: the Add to playlist dialog's lines, and the handles a playlist
//! entry on the item page carries. Something at the left, a truncated title, an optional muted
//! detail at the right, and round up/down/remove handles while the row is active.
//!
//! A row is either sunk on its own (`inset`, `radius_control`), or plain inside a [`block`],
//! one inset that holds the whole list. Either way it is `inset_hover` while highlighted,
//! under the pointer or a list's cursor.
//!
//! Ported from the egui widget of the same name: presses are the caller's, chained through
//! [`ListRow::build`] and [`handles`] as handlers on the app state. The handles take their own
//! presses over the row's.

use std::sync::Arc;

use rune::{Color, Cx, El, el, row, text};

use crate::app::State;
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::theme::text as text_style;
use crate::widgets::focus;
use crate::widgets::round_button;

/// A handle's diameter and its icon: one size wherever a list has them.
const HANDLE_SIZE: f32 = 30.;
const HANDLE_ICON: f32 = 18.;
const HANDLE_GAP: f32 = 2.;
/// How wide [`handles`] draws its three buttons.
#[allow(dead_code)] // for the SyncPlay queue's rows, which overlay theirs
pub const HANDLES_W: f32 = 3. * HANDLE_SIZE + 2. * HANDLE_GAP;

/// The room inside a row at its ends, and between its parts.
const INSET: f32 = 12.;
/// The room a number or play mark takes, wide enough for three digits.
const SLOT: f32 = 36.;
const PLAYING_ICON: f32 = 18.;
/// A regular row's room above and below its title.
const REGULAR_PAD: f32 = 12.;
/// A compact row's height at the default text size, and the room round the title past it.
const COMPACT_H: f32 = 36.;
const COMPACT_PAD: f32 = 11.;
/// The room between a [`block`] and its rows.
const BLOCK_INSET: f32 = 4.;
/// The handle glyphs: arrow up, arrow down, close (Material Symbols).
const UP: &str = "\u{e5d8}";
const DOWN: &str = "\u{e5db}";
const CLOSE: &str = "\u{e5cd}";
const PLAY: &str = "\u{e037}";

/// A regular row's height at the text size in use, for a list that sizes itself to its rows.
pub fn regular_height(scale: f32) -> f32 {
    20. * scale + 2. * REGULAR_PAD
}

fn compact_height(scale: f32) -> f32 {
    (18. * scale + 2. * COMPACT_PAD).max(COMPACT_H)
}

/// A handle a row's owner acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    Up,
    Down,
    Remove,
}

/// Which of an entry's moves are possible: none past either end of the list.
#[derive(Clone, Copy, Debug)]
pub struct Handles {
    pub up: bool,
    pub down: bool,
}

/// Up, Down and Remove in a line, for a row that is active. `remove` names the last one, since
/// what it removes from differs. Each button runs `on_handle` with the handle pressed.
pub fn handles<F>(moves: Handles, remove: &str, tokens: &Tokens, scale: f32, on_handle: F) -> El
where
    F: Fn(&mut State, Handle) + Send + Sync + 'static,
{
    let on_handle = Arc::new(on_handle);
    let mut row_el = row().key("list-handles").gap(HANDLE_GAP).center_y();
    for (which, glyph, label, enabled) in [
        (Handle::Up, UP, tr!("widget-move-up"), moves.up),
        (Handle::Down, DOWN, tr!("widget-move-down"), moves.down),
        (Handle::Remove, CLOSE, remove.to_owned(), true),
    ] {
        let on_handle = on_handle.clone();
        row_el = row_el.child(
            round_button::icon_button(
                glyph,
                &label,
                HANDLE_SIZE,
                HANDLE_ICON,
                None,
                false,
                enabled,
                None,
                tokens,
                scale,
            )
            .focusable(false)
            .on_press(move |s: &mut State| on_handle(s, which)),
        );
    }
    row_el
}

/// The one inset round a list of plain rows. A row's corners are concentric with it.
#[allow(dead_code)] // for lists of plain rows (the SyncPlay queue)
pub fn block(content: El, tokens: &Tokens) -> El {
    el().key("list-block")
        .w_full()
        .radius(tokens.radius_control)
        .fill(tokens.inset)
        .border(1., tokens.surface_border)
        .padding(BLOCK_INSET)
        .child(content)
}

/// What sits at a row's left end. Icons are Material Symbols glyphs (codepoint text).
#[derive(Clone, Copy)]
#[allow(dead_code)] // Number and Playing serve the SyncPlay queue's rows
pub enum Leading {
    None,
    Icon(&'static str, Color),
    /// A place in a list, in `sm` and `ink_muted`.
    Number(usize),
    /// The `brand` play mark on what's playing, where its number would be.
    Playing,
}

/// A one-line row of a list. Build it with [`ListRow::build`], giving its press.
pub struct ListRow<'a> {
    title: &'a str,
    leading: Leading,
    detail: Option<&'a str>,
    sunk: bool,
    compact: bool,
    highlighted: bool,
    ringed: bool,
    hover: bool,
    label: Option<&'a str>,
}

impl<'a> ListRow<'a> {
    /// A regular row in `base`, plain, a button named by its title.
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            leading: Leading::None,
            detail: None,
            sunk: false,
            compact: false,
            highlighted: false,
            ringed: false,
            hover: true,
            label: None,
        }
    }

    pub fn leading(mut self, leading: Leading) -> Self {
        self.leading = leading;
        self
    }

    /// `sm` and `ink_muted`, at the right end.
    pub fn detail(mut self, detail: Option<&'a str>) -> Self {
        self.detail = detail;
        self
    }

    /// Sunk on its own rather than plain inside a [`block`].
    pub fn sunk(mut self) -> Self {
        self.sunk = true;
        self
    }

    /// The title in `sm`, in a row 36 tall rather than one line and 24.
    #[allow(dead_code)]
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// The list's cursor (or keyboard highlight) is on it.
    pub fn highlighted(mut self, highlighted: bool) -> Self {
        self.highlighted = highlighted;
        self
    }

    /// The keyboard's ring, for a highlight the keyboard put there.
    pub fn ringed(mut self, ringed: bool) -> Self {
        self.ringed = ringed;
        self
    }

    /// Leaves lighting up to `highlighted`, for a list whose highlight follows the pointer: a
    /// pointer left on one row would otherwise light it beside where the keyboard went.
    pub fn no_hover(mut self) -> Self {
        self.hover = false;
        self
    }

    /// What assistive tech reads, when it's more than the title.
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// Draws the row across the width it's given. `touch` makes it a finger's height at least.
    pub fn build<F>(self, on_press: F, s: &State, cx: &mut Cx<State>) -> El
    where
        F: Fn(&mut State) + 'static,
    {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let touch = cx.touch_controls();
        let height = if self.compact {
            compact_height(scale)
        } else {
            regular_height(scale)
        };
        let height = if touch {
            height.max(crate::layout::TARGET)
        } else {
            height
        };
        let fill = if self.highlighted {
            Some(tokens.inset_hover)
        } else if self.sunk {
            Some(tokens.inset)
        } else {
            None
        };
        let mut row_el = row()
            .key("list-row")
            .role("button")
            .label(self.label.unwrap_or(self.title).to_owned())
            .w_full()
            .h(height)
            .radius(tokens.radius_control)
            .px(INSET)
            .gap(8.)
            .center_y()
            .focusable(false)
            .on_press(on_press);
        if let Some(fill) = fill {
            row_el = row_el.fill(fill);
        }
        if self.hover && !self.highlighted {
            row_el = row_el.hover(tokens.inset_hover);
        }
        if self.ringed {
            row_el = row_el.border(focus::WIDTH, tokens.brand);
        }
        row_el = match self.leading {
            Leading::None => row_el,
            Leading::Icon(glyph, colour) => row_el.child(
                el().key("list-row-leading").size(24., 24.).center().child(
                    text(glyph.to_owned())
                        .font(text_style::icon_at(22. * scale, true))
                        .color(colour),
                ),
            ),
            Leading::Number(number) => row_el.child(
                el().key("list-row-number").w(SLOT).center().child(
                    text(number.to_string())
                        .font(text_style::style("sm", scale))
                        .color(tokens.ink_muted),
                ),
            ),
            Leading::Playing => row_el.child(
                el().key("list-row-playing").w(SLOT).center().child(
                    text(PLAY.to_owned())
                        .font(text_style::icon_at(PLAYING_ICON, true))
                        .color(tokens.brand),
                ),
            ),
        };
        let font = if self.compact { "sm" } else { "base" };
        row_el = row_el.child(
            text(self.title.to_owned())
                .key("list-row-title")
                .grow(1.0)
                .shrink()
                .truncate_fade()
                .font(text_style::style(font, scale))
                .color(tokens.ink),
        );
        if let Some(detail) = self.detail.filter(|detail| !detail.is_empty()) {
            row_el = row_el.child(
                text(detail.to_owned())
                    .key("list-row-detail")
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            );
        }
        row_el
    }
}

#[cfg(test)]
mod tests {
    use super::{Handles, regular_height};

    #[test]
    fn a_regular_rows_height_grows_with_the_text_size() {
        assert_eq!(regular_height(1.), 44.);
        assert!(regular_height(1.5) > regular_height(1.));
    }

    #[test]
    fn handles_at_the_ends_of_a_list() {
        let first = Handles { up: false, down: true };
        let last = Handles { up: true, down: false };
        assert!(!first.up && first.down);
        assert!(last.up && !last.down);
    }
}
