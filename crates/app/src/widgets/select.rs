//! A select: a box sunk into the page like a cozy text field, with the chosen value's name and
//! a caret, which opens a popup menu of the choices with the chosen one checked
//! ([`popup`](crate::widgets::popup)). Every select in the app is one (the library's toolbar,
//! the Settings pickers, the item page's and the player's version pickers), so they look alike
//! and their lists walk with the keyboard like any menu.
//!
//! The box is an element the caller presses: a press opens the menu anchored at the box's key
//! (the menu hangs below the box in Rune's popup, where the egui version opened over it), and
//! a pick runs the caller's `on_pick` with the choice's index. Pages with a cursor of their
//! own (the library, the item page, the player) keep the box out of Rune's Tab order
//! (`focusable: false`) and step it from their own keys; Settings' pickers are Tab stops.
//!
//! The trigger is rune-kit's headless Select in its trigger-only mode, with our own pill
//! or box as the visual and on_toggle opening the popup above (the mode kit's
//! Select::trigger exists for: an app with its own picker). The list stays the popup
//! menu: its filter field, touch sheet and stay-open toggles have no listbox equivalent,
//! and mounting kit's listbox in State's kit layer would need the layer at build time,
//! which these signatures (tokens and scale only) do not carry.

use std::sync::Arc;

use rune::{El, el, row, text};
use rune_kit::headless::Select as KitSelect;

use crate::app::State;
use crate::theme::{Tokens, text as text_style};
use crate::widgets::pill;
use crate::widgets::popup::{Entry, MenuOptions, Opened};

/// The caret's glyph (Material Symbols arrow-drop-down) and the room left and right of the
/// name and caret.
const CARET: &str = "\u{e5c5}";
pub const INSET: f32 = 12.;
/// The boxed select's height: a cozy field's.
pub const BOX_H: f32 = 40.;

/// A select as a Spotlight control pill ([`pill::control_with`]): `value` is what it says (the
/// chosen name, or what the filter is called while nothing is chosen), `on` makes it `brand`
/// while a filter is applied, and `ringed` is the page's cursor on it. A press opens its menu
/// anchored at `key` (the pill element carries that key), with `chosen` checked; a pick runs
/// `on_pick` with the choice's index. By default it takes no focus: the pages with pills have
/// a cursor, and Enter there steps it instead; Settings' pickers take focus through `options`.
#[allow(clippy::too_many_arguments)]
pub fn pill_with(
    key: &'static str,
    name: &str,
    value: &str,
    labels: &[&str],
    chosen: usize,
    on: bool,
    ringed: bool,
    options: pill::Options,
    tokens: &Tokens,
    scale: f32,
    on_pick: impl Fn(&mut State, usize) + 'static,
) -> El {
    let width = pill::control_width(value, true, scale)
        .max(options.min_width.unwrap_or(0.))
        .min(options.max_width.unwrap_or(f32::INFINITY));
    let on_pick = Arc::new(on_pick);
    let labels: Vec<String> = labels.iter().map(|label| label.to_string()).collect();
    let name = name.to_owned();
    let visual = pill::control_with(value, &name, Some(value), on, true, ringed, options, tokens, scale);
    KitSelect::new(key)
        .label(name.clone())
        .disabled(options.disabled)
        .has_popup(false)
        .trigger(visual)
        .on_toggle(move |s: &mut State| {
            let entries: Vec<Entry> = labels
                .iter()
                .enumerate()
                .map(|(index, label)| Entry::new(label.clone()).checked(index == chosen).check_at_end())
                .collect();
            let pick = on_pick.clone();
            s.open_menu(
                key,
                entries,
                Opened::Pointer,
                MenuOptions {
                    width: Some(width.max(160.)),
                    title: Some(name.clone()),
                    ..Default::default()
                },
                move |st: &mut State, index: usize| pick(st, index),
            );
        })
        .build_trigger()
        .key(key)
        .focusable(options.focusable && !options.disabled)
}

/// A boxed select under `key` over `labels` with `selected` chosen, `width` points wide: a
/// press opens its menu with the chosen row checked, and a pick runs `on_pick`. `focusable`
/// makes it a Tab stop (Settings), as the old select's was.
#[allow(clippy::too_many_arguments)]
pub fn select(
    key: &'static str,
    width: f32,
    name: &str,
    labels: &[&str],
    selected: usize,
    focusable: bool,
    tokens: &Tokens,
    scale: f32,
    on_pick: impl Fn(&mut State, usize) + 'static,
) -> El {
    let current = labels.get(selected).copied().unwrap_or_default().to_owned();
    let entries: Vec<Entry> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| Entry::new(label.to_string()).checked(index == selected).check_at_end())
        .collect();
    boxed(
        key, width, name, &current, entries, focusable, false, tokens, scale, on_pick,
    )
}

/// A boxed select for callers that supply their own menu entries, showing `current`; a pick
/// runs `on_pick` with the entry's index.
#[allow(clippy::too_many_arguments)]
pub fn menu(
    key: &'static str,
    width: f32,
    name: &str,
    current: &str,
    entries: Vec<Entry>,
    focusable: bool,
    tokens: &Tokens,
    scale: f32,
    on_pick: impl Fn(&mut State, usize) + 'static,
) -> El {
    boxed(
        key, width, name, current, entries, focusable, false, tokens, scale, on_pick,
    )
}

/// [`menu`] for check boxes: it stays open as each is toggled, so a list of languages can be
/// set in one go.
#[allow(clippy::too_many_arguments)]
pub fn toggling(
    key: &'static str,
    width: f32,
    name: &str,
    current: &str,
    entries: Vec<Entry>,
    focusable: bool,
    tokens: &Tokens,
    scale: f32,
    on_pick: impl Fn(&mut State, usize) + 'static,
) -> El {
    boxed(
        key, width, name, current, entries, focusable, true, tokens, scale, on_pick,
    )
}

#[allow(clippy::too_many_arguments)]
fn boxed(
    key: &'static str,
    width: f32,
    name: &str,
    current: &str,
    entries: Vec<Entry>,
    focusable: bool,
    stay_open_on_toggle: bool,
    tokens: &Tokens,
    scale: f32,
    on_pick: impl Fn(&mut State, usize) + 'static,
) -> El {
    let on_pick = Arc::new(on_pick);
    let name = name.to_owned();
    let visual = el()
        .w(width)
        .h(BOX_H)
        .radius(tokens.radius_control)
        .fill(tokens.inset)
        .border(1.0, tokens.surface_border)
        .hover_border(tokens.ink_muted)
        .center()
        .child(
            row()
                .key("select-row")
                .w_full()
                .px(INSET)
                .gap(8.0)
                .center_y()
                .child(
                    text(current.to_owned())
                        .key("select-value")
                        .grow(1.0)
                        .shrink()
                        .truncate()
                        .font(text_style::style("sm", scale))
                        .color(tokens.ink),
                )
                .child(
                    text(CARET.to_owned())
                        .font(text_style::icon_at(text_style::BASE * scale, true))
                        .color(tokens.ink_muted),
                ),
        );
    KitSelect::new(key)
        .label(name.clone())
        .has_popup(false)
        .trigger(visual)
        .on_toggle(move |s: &mut State| {
            let pick = on_pick.clone();
            s.open_menu(
                key,
                entries.clone(),
                Opened::Pointer,
                MenuOptions {
                    width: Some(width.max(160.)),
                    title: Some(name.clone()),
                    stay_open_on_toggle,
                    ..Default::default()
                },
                move |st: &mut State, index: usize| pick(st, index),
            );
        })
        .build_trigger()
        .key(key)
        .focusable(focusable)
}
