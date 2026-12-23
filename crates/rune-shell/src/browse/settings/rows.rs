//! Rows of the settings page: a setting beside its control, a picker that opens a menu, and
//! the reset button that returns a device setting to its default.

use std::rc::Rc;

use rune::{El, Key, Tx, row};
use tabbyfin_core::browse::Position;
use tabbyfin_i18n::tr;

use super::model::{Pane, Row as Setting};

use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Button, Entry, Item, Round, icons, phrase, place_key, select, setting_row, switch};

type Apply<T> = Rc<dyn Fn(&mut State, Option<T>)>;

/// The next walkable place in the section numbered `section`, at `index`.
pub(super) fn place(section: usize, index: &mut usize) -> Position {
    let position = Position { section, index: *index };
    *index += 1;
    position
}

/// The key of a pane's heading, the target of the menu's jumps.
pub(super) fn heading_key(pane: Pane) -> String {
    format!("settings-heading-{}", pane.slug())
}

/// A setting row: its name, its description when it has one, and its control at the right,
/// with the explanation and key in its tooltip.
pub(super) fn setting_el(look: Look, setting: &Setting, line: Option<String>, control: El) -> El {
    let mut el = setting_row(look, &setting.id, setting.label.clone(), line, control)
        .border_sides([0., 0., 1., 0.], look.surface_border);
    if let Some(tip) = setting.tooltip() {
        el = el.help(tip);
    }
    el
}

/// The undo button of a setting off its default, naming that default in its tooltip.
pub(super) fn reset_button(look: Look, id: &str, default: &str, act: impl Fn(&mut State) + 'static) -> El {
    let tooltip = tr!("settings-reset-default-tooltip", default = default);
    Round::new(format!("{id}-reset"), &icons::UNDO, tr!("settings-reset-default"))
        .size(30., 18.)
        .tooltip(tooltip)
        .build(look)
        .on_press(move |state: &mut State| act(state))
}

fn with_reset(
    look: Look,
    setting: &Setting,
    default: Option<String>,
    reset: impl Fn(&mut State) + 'static,
    control: El,
) -> El {
    let mut group = row().items_center().gap(6.);
    if let Some(default) = default {
        group = group.child(reset_button(look, &setting.id, &default, reset));
    }
    group.child(control)
}

fn line_of(setting: &Setting) -> Option<String> {
    (!setting.description.is_empty()).then(|| setting.description.clone())
}

/// A switch for a flag setting: it flips on press, and the reset button leaves the key out of
/// the config again when the default is known.
pub(super) fn toggle(
    look: Look,
    setting: &Setting,
    at: Position,
    value: bool,
    default: Option<bool>,
    apply: impl Fn(&mut State, Option<bool>) + 'static,
) -> El {
    let apply = Rc::new(apply);
    let key = place_key(at);
    let label = setting.label.clone();
    let on_press = apply.clone();
    let switch =
        switch(look, key, label, value).on_press(move |state: &mut State, _: &mut Tx| on_press(state, Some(!value)));
    let reset_default = default.filter(|default| *default != value).map(|default| {
        if default {
            tr!("settings-on")
        } else {
            tr!("settings-off")
        }
    });
    let reset_act = apply.clone();
    let control = with_reset(
        look,
        setting,
        reset_default,
        move |state| reset_act(state, None),
        switch,
    );
    setting_el(look, setting, line_of(setting), control)
}

/// A picker over `options`, showing `current`, opening its list on press and stepping with
/// Left and Right while focused.
pub(super) fn picker<T: Clone + PartialEq + 'static>(
    look: Look,
    setting: &Setting,
    at: Position,
    options: Vec<(T, String)>,
    current: T,
    default: Option<T>,
    apply: impl Fn(&mut State, Option<T>) + 'static,
) -> El {
    let apply: Apply<T> = Rc::new(apply);
    let anchor = place_key(at);
    let shown = options.iter().position(|(value, _)| *value == current).unwrap_or(0);
    let value = options.get(shown).map_or_else(String::new, |(_, label)| label.clone());
    let id = setting.id.clone();

    let open_apply = apply.clone();
    let open_options = options.clone();
    let open_current = current.clone();
    let open_id = id.clone();
    let open_anchor = anchor.clone();
    let mut field = select(look, anchor.clone(), setting.label.clone(), value).w(220.);
    field = field.on_press(move |state: &mut State, _: &mut Tx| {
        let options = open_options.clone();
        let current = open_current.clone();
        let apply = open_apply.clone();
        let id = open_id.clone();
        state.toggle_menu(&open_anchor, move |_state: &State| {
            options
                .iter()
                .enumerate()
                .map(|(index, (value, label))| {
                    let apply = apply.clone();
                    let value = value.clone();
                    let checked = value == current;
                    Entry::Item(
                        Item::new(
                            format!("{id}-{index}"),
                            label.clone(),
                            move |state: &mut State, _: &mut Tx| {
                                apply(state, Some(value.clone()));
                            },
                        )
                        .checked(checked),
                    )
                })
                .collect()
        });
    });

    let key_options = options.clone();
    let key_current = current.clone();
    let key_apply = apply.clone();
    field = field.on_key(move |state: &mut State, event: &rune::KeyEvent, tx: &mut Tx| {
        let plain = !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo);
        if !plain {
            return false;
        }
        let step = match event.key {
            Key::Down => return super::walk(state, at, true, tx),
            Key::Up => return super::walk(state, at, false, tx),
            Key::Left => -1_i32,
            Key::Right => 1_i32,
            _ => return false,
        };
        if let Some(index) = key_options.iter().position(|(value, _)| *value == key_current) {
            let next = (index as i32 + step).clamp(0, key_options.len() as i32 - 1) as usize;
            if next != index {
                key_apply(state, Some(key_options[next].0.clone()));
            }
        }
        true
    });

    let default_label = default.filter(|default| *default != current).and_then(|default| {
        options
            .iter()
            .find(|(value, _)| *value == default)
            .map(|(_, label)| label.clone())
    });
    let reset_act = apply.clone();
    let control = with_reset(look, setting, default_label, move |state| reset_act(state, None), field);
    setting_el(look, setting, line_of(setting), control)
}

/// A paragraph in a section that isn't a setting.
pub(super) fn note(look: Look, setting: &Setting) -> El {
    let el = row()
        .w_full()
        .py(12.)
        .child(phrase(look, theme::SM, look.ink_muted, setting.description.clone()).shrink())
        .border_sides([0., 0., 1., 0.], look.surface_border);
    match setting.tooltip() {
        Some(tip) => el.help(tip),
        None => el,
    }
}

/// A note with a link to another section at its end; the link is keyed `link_key`.
pub(super) fn note_link(
    look: Look,
    setting: &Setting,
    link_key: &str,
    link_label: String,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let link = Button::link(link_key, link_label).build(look).on_press(act);
    row()
        .w_full()
        .py(12.)
        .flex_wrap()
        .gap(6.)
        .items_center()
        .child(phrase(look, theme::SM, look.ink_muted, setting.description.clone()).w_full())
        .child(link)
        .border_sides([0., 0., 1., 0.], look.surface_border)
}

/// A row that's only information: its label and a muted value beside it.
pub(super) fn info(look: Look, setting: &Setting, value: String) -> El {
    let value = phrase(look, theme::BASE, look.ink_muted, value)
        .nowrap()
        .truncate()
        .max_w(220.);
    setting_el(look, setting, line_of(setting), value)
}

/// A row whose smaller line shows a folder under its description, with a control at the right.
pub(super) fn folder(look: Look, setting: &Setting, folder: &str, control: El) -> El {
    let line = if setting.description.is_empty() {
        folder.to_owned()
    } else {
        format!("{} · {folder}", setting.description)
    };
    setting_el(look, setting, Some(line), control)
}

/// A line of a section's rows, spaced like the egui page's list.
pub(super) fn rows(children: impl IntoIterator<Item = El>) -> El {
    rune::col().w_full().gap(2.).children(children)
}
