//! Audio and subtitle track lists: the player's settings menu rows and the pickers that open
//! them as popup menus, with the chosen track ticked. The egui version's two-column picker
//! (audio and subtitles side by side, used on the item page) has no Rune port yet; what the
//! player needs is here: [`list`] for a menu's own rows and [`opener`] for a box that opens
//! the tracks as a popup menu.

use std::sync::Arc;

use rune::{El, ScrollSpec, col, el, text};

use crate::app::State;
use crate::theme::{Tokens, text as text_style};
use crate::tracks::Choice;
use crate::widgets::popup::{self, Entry, MenuOptions, Opened};

/// A track row's height, a popup menu's.
pub const HEIGHT: f32 = 34.;
/// How many rows of a list show before it scrolls.
const ROWS: usize = 5;
/// The room between a row's tick and its label.
const SLOT_W: f32 = 18.;
const INSET: f32 = 10.;

/// The track `selected` names among `choices`, or the first track when it names none of them
/// (without a saved track or a default, the first one plays).
pub fn chosen(choices: &[Choice], selected: Option<i32>) -> Option<i32> {
    selected
        .filter(|value| choices.iter().any(|choice| choice.value == *value))
        .or_else(|| choices.first().map(|choice| choice.value))
}

/// The popup entries for `choices` with `selected` ticked at the end, as a picker's menu has
/// them.
pub fn menu_entries(choices: &[Choice], selected: Option<i32>) -> Vec<Entry> {
    let selected = chosen(choices, selected);
    choices
        .iter()
        .map(|choice| {
            Entry::new(choice.label.clone())
                .checked(Some(choice.value) == selected)
                .check_at_end()
        })
        .collect()
}

/// A settings tab's list of tracks to pick from, the selected one ticked: rows like a popup
/// menu's, scrolling after [`ROWS`]. A press runs `on_pick` with the track's stream index
/// (or `SUBTITLES_OFF` for *Off*). `empty` shows while there are no choices.
pub fn list(
    choices: &[Choice],
    selected: Option<i32>,
    empty: &str,
    tokens: &Tokens,
    scale: f32,
    on_pick: impl Fn(&mut State, i32) + Send + Sync + 'static,
) -> El {
    if choices.is_empty() {
        return text(empty.to_owned())
            .key("track-list-empty")
            .font(text_style::style("sm", scale))
            .color(tokens.ink_muted);
    }
    let on_pick = Arc::new(on_pick);
    let selected = chosen(choices, selected);
    let mut rows = col().key("track-list").w_full().gap(0.0);
    for choice in choices {
        let picked = on_pick.clone();
        let value = choice.value;
        rows = rows.child(track_row(
            choice,
            Some(value) == selected,
            tokens,
            scale,
            move |s: &mut State| picked(s, value),
        ));
    }
    el().key("track-list-scroll")
        .w_full()
        .max_h(HEIGHT * ROWS as f32 * scale)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(rows)
}

/// One track row: the tick in the slot for the chosen track, its label, the row's hover. The
/// tick takes the theme's brand when `tokens` are the dark (over-video) ones, as the player's
/// lists had it.
fn track_row(
    choice: &Choice,
    selected: bool,
    tokens: &Tokens,
    scale: f32,
    on_press: impl Fn(&mut State) + Send + Sync + 'static,
) -> El {
    let mut content = rune::row()
        .key("track-row-content")
        .w_full()
        .h(HEIGHT * scale)
        .px(INSET)
        .gap(10.0)
        .center_y();
    let mut slot = el().key("track-row-slot").w(SLOT_W * scale).center();
    if selected {
        slot = slot.child(
            text("\u{e5ca}")
                .key("track-row-check")
                .font(text_style::icon_at(18.0 * scale, true))
                .color(tokens.brand),
        );
    }
    content = content.child(slot);
    content = content.child(
        text(choice.label.clone())
            .key("track-row-label")
            .grow(1.0)
            .shrink()
            .truncate()
            .font(text_style::style("sm", scale))
            .color(tokens.ink),
    );
    el().key("track-row")
        .role("menuitem")
        .label(choice.label.clone())
        .w_full()
        .radius(popup::RADIUS - popup::PANEL_PAD)
        .hover(tokens.inset_hover)
        .child(content)
        .on_press(on_press)
        .focusable(false)
}

/// A box naming the track showing (`current`), `name` for assistive technology, which opens
/// the tracks as a dark popup menu anchored at `key` (the box carries that key): a pick runs
/// `on_pick` with the track's stream index. `width` is the box's and the menu's width.
#[allow(clippy::too_many_arguments)]
pub fn opener(
    state: &State,
    key: &'static str,
    current: &str,
    name: &str,
    choices: &[Choice],
    selected: Option<i32>,
    width: f32,
    tokens: &Tokens,
    scale: f32,
    on_pick: impl Fn(&mut State, i32) + Send + Sync + 'static,
) -> El {
    let on_pick = Arc::new(on_pick);
    let current = current.to_owned();
    let name = name.to_owned();
    let entries = menu_entries(choices, selected);
    let owned: Vec<Choice> = choices.to_vec();
    let box_el = el()
        .key(key)
        .w(width)
        .h(30.)
        .radius(tokens.radius_control)
        .fill(tokens.inset)
        .border(1.0, tokens.surface_border)
        .role("combobox")
        .label(name.clone())
        .focusable(false)
        .center()
        .child(
            rune::row()
                .key("track-opener-row")
                .w_full()
                .px(crate::widgets::select::INSET)
                .gap(8.0)
                .center_y()
                .child(
                    text(current)
                        .key("track-opener-value")
                        .grow(1.0)
                        .shrink()
                        .truncate()
                        .font(text_style::style("sm", scale))
                        .color(tokens.ink),
                )
                .child(
                    text("\u{e5c5}")
                        .key("track-opener-caret")
                        .font(text_style::icon_at(text_style::BASE * scale, true))
                        .color(tokens.ink_muted),
                ),
        )
        .on_press(move |s: &mut State| {
            let pick = on_pick.clone();
            let owned = owned.clone();
            s.open_menu(
                key,
                entries.clone(),
                Opened::Pointer,
                MenuOptions {
                    width: Some(width.max(160.)),
                    title: Some(name.clone()),
                    dark: true,
                    kit_trigger: true,
                    ..Default::default()
                },
                None,
                move |st: &mut State, index: usize| {
                    if let Some(choice) = owned.get(index) {
                        pick(st, choice.value);
                    }
                },
            );
        });
    popup::kit_trigger(state, key, box_el, tokens, scale)
}

#[cfg(test)]
mod tests {
    use super::{chosen, menu_entries};
    use crate::tracks::{Choice, SUBTITLES_OFF};

    fn choices() -> Vec<Choice> {
        vec![
            Choice {
                label: "Off".into(),
                value: SUBTITLES_OFF,
            },
            Choice {
                label: "English".into(),
                value: 3,
            },
            Choice {
                label: "Japanese".into(),
                value: 4,
            },
        ]
    }

    #[test]
    fn the_chosen_track_is_the_selection_or_the_first_track() {
        let list = choices();
        assert_eq!(chosen(&list, Some(4)), Some(4));
        assert_eq!(
            chosen(&list, Some(99)),
            Some(SUBTITLES_OFF),
            "an unknown pick falls to the first"
        );
        assert_eq!(chosen(&list, None), Some(SUBTITLES_OFF));
        assert_eq!(chosen(&[], Some(4)), None);
    }

    #[test]
    fn menu_entries_tick_only_the_chosen_track() {
        let entries = menu_entries(&choices(), Some(3));
        assert_eq!(entries.len(), 3);
    }
}
