//! A select: a box sunk into the page like a cozy text field, with the chosen value's name and
//! a caret, which opens a popup menu of the choices with the chosen one checked
//! ([`popup`](crate::widgets::popup)). Every select in the app is one (the library's toolbar,
//! the Settings pickers, the item page's and the player's version pickers), so they look alike
//! and their lists walk with the keyboard like any menu.
//!
//! The box is an element the caller presses: a press opens its list (the kit listbox for
//! [`select`], the popup menu anchored at the box's key for the rest, where the egui
//! version opened over it), and a pick runs the caller's `on_pick` with the choice's index.
//! Pages with a cursor of their own (the library, the item page, the player) keep the pill
//! boxes out of Rune's Tab order (`focusable: false`) and step them from their own keys;
//! Settings' pickers are Tab stops.
//!
//! The boxed [`select`] is a real kit listbox (Field appearance, mounted into State's kit
//! layer, with its open state in `State::kit_select_open`); the pills and the
//! [`menu`]/[`toggling`] boxes stay on the headless trigger in its trigger-only mode
//! with our own visuals and the popup menu above, because they need what a listbox
//! cannot draw: the pill's brand-on fill and cursor ring, a menu's opaque entries, and
//! a stay-open multi-pick (a listbox closes on choose).

use std::sync::Arc;

use rune::{El, Tx, el, row, text};
use rune_kit::headless::Select as KitSelect;
use rune_kit::{Select as OverlaySelect, SelectAppearance, SelectOption};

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
                None,
                move |st: &mut State, index: usize| pick(st, index),
            );
        })
        .build_trigger()
        .key(key)
        .focusable(options.focusable && !options.disabled)
}

/// A boxed select under `key` over `labels` with `selected` chosen, `width` points wide: a
/// press opens its listbox with the chosen row checked, and a pick runs `on_pick` with the
/// choice's index. `focusable` keeps it a Tab stop when set, as the old select's was.
///
/// This one is a real kit listbox (Field appearance at the kit's cozy field height), not
/// the headless trigger below: its open state is `State::kit_select_open` keyed by `key`
/// (`state` is the view's, for that and for the kit layer the listbox mounts into, drained
/// by the kit root in `app::view`), flipped in `on_toggle` and cleared in `on_close` and
/// `on_choose`. Options carry their index as their id, so `on_choose` maps a pick straight
/// back to an index and duplicate labels still pick their own row.
#[allow(clippy::too_many_arguments)]
pub fn select(
    key: &'static str,
    state: &State,
    width: f32,
    name: &str,
    labels: &[&str],
    selected: usize,
    focusable: bool,
    tokens: &Tokens,
    scale: f32,
    on_pick: impl Fn(&mut State, usize) + 'static,
) -> El {
    let k = crate::widgets::kit::kit(tokens, scale);
    let pick = Arc::new(on_pick);
    let options: Vec<SelectOption> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| SelectOption::new(index.to_string(), *label))
        .collect();
    let current = labels.get(selected).map(|_| selected.to_string());
    let open = state.kit_select_open.as_deref() == Some(key);
    let mut layer = state.kit_layer();
    OverlaySelect::options(key, options)
        .current(current.as_deref())
        .label(name)
        .appearance(SelectAppearance::Field)
        .width(width)
        .menu_width(width.max(160.))
        .open(open)
        .on_toggle(move |s: &mut State| {
            if s.kit_select_open.as_deref() == Some(key) {
                s.kit_select_open = None;
            } else {
                s.kit_select_open = Some(key.to_owned());
            }
        })
        .on_close(move |s: &mut State| {
            if s.kit_select_open.as_deref() == Some(key) {
                s.kit_select_open = None;
            }
        })
        .on_choose(move |s: &mut State, id: &str, _tx: &mut Tx| {
            if s.kit_select_open.as_deref() == Some(key) {
                s.kit_select_open = None;
            }
            if let Ok(index) = id.parse::<usize>() {
                pick(s, index);
            }
        })
        .build(&k, &mut layer)
        .focusable(focusable)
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
                None,
                move |st: &mut State, index: usize| pick(st, index),
            );
        })
        .build_trigger()
        .key(key)
        .focusable(focusable)
}
