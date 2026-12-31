//! Watching together: the bar's button and its panel, with the server's groups or the group this
//! session is in.

use jellyfin::{GroupInfo, GroupState, PlayQueue, RepeatMode, ShuffleMode};
use rune::{Color, Cursor, El, FocusGroupAxis, Key, KeyEvent, ScrollSpec, Tx, col, el, icon, row};
use tabbyfin_engine::toast::Kind;
use tabbyfin_i18n::tr;

use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{
    Button, Dialog, Ready, Round, avatar, dialog_buttons, dialog_heading, handles, icons, list_block, list_row, notice,
    number_slot, phrase, status_dot,
};

/// The panel's width, and the room its contents have inside the popover's padding.
const PANEL_W: f32 = 340.;
const PANEL_PAD: f32 = 16.;
const CONTENT_W: f32 = PANEL_W - 2. * PANEL_PAD;
/// How tall the join list may grow before it scrolls, and the group's queue.
const JOIN_MAX_H: f32 = 420.;
const QUEUE_MAX_H: f32 = 320.;
/// The overline's controls: shuffle and repeat.
const TOGGLE: f32 = 30.;
const TOGGLE_ICON: f32 = 18.;

/// The SyncPlay button: in the bar, lit while this session is in a group. None offline, where
/// SyncPlay can't be used.
pub fn button(_: &State, scene: Scene) -> Option<El> {
    let services = scene.services;
    if !services.online {
        return None;
    }
    let look = scene.look;
    let mut round = Round::new("syncplay", &icons::GROUPS, tr!("shell-syncplay"))
        .size(42., 22.)
        .frosted();
    if services.in_group() {
        round = round.on(true);
    }
    Some(round.build(look).on_press(|state: &mut State| {
        if !state.popup_open("syncplay")
            && let Some(browser) = state.browser_mut()
        {
            browser.services.syncplay.refresh_groups();
        }
        state.toggle_panel("syncplay", panel);
    }))
}

/// A choice the panel makes that may need the cast stopped first.
#[derive(Clone, Debug, PartialEq, Eq)]
enum GroupAction {
    Join(String),
    Create(String),
}

fn panel(_: &State, scene: Scene) -> El {
    let look = scene.look;
    let services = scene.services;
    let syncplay = &services.syncplay;
    let user = services.session.user.name.as_str();
    let body = match &syncplay.group {
        Some(group) => in_group(look, syncplay, group, user),
        None => join_list(look, syncplay),
    };
    body.key("syncplay-panel")
        .w(CONTENT_W)
        .gap(12.)
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .on_key(panel_keys)
}

/// The panel while in a group: its heading and state, who's watching, its queue and Leave group.
fn in_group(look: Look, syncplay: &tabbyfin_engine::syncplay::SyncPlay, group: &GroupInfo, user: &str) -> El {
    let (status, dot) = group_status(look, group.state);
    let mut page = col()
        .w_full()
        .gap(12.)
        .child(heading(
            look,
            group.group_name.clone(),
            Some((status, dot)),
            tr!("shell-syncplay-anything"),
        ))
        .child(members(look, group, user));
    if let Some(queue) = syncplay.queue.as_ref().filter(|queue| !queue.playlist.is_empty()) {
        page = page.child(queue_section(look, syncplay, queue));
    }
    page.child(
        Button::quiet_danger("syncplay-leave", tr!("shell-syncplay-leave"))
            .wide()
            .build(look)
            .on_press(|state: &mut State, _: &mut Tx| {
                state.close_popup();
                if let Some(browser) = state.browser_mut() {
                    browser.services.syncplay.leave();
                }
            }),
    )
}

/// The panel without a group: the server's groups to join, or New group.
fn join_list(look: Look, syncplay: &tabbyfin_engine::syncplay::SyncPlay) -> El {
    let mut body = col().w_full().gap(8.);
    if let Some(error) = &syncplay.groups_error {
        let message = tr!("shell-syncplay-groups-error", message = error.as_str());
        body = body.child(
            row()
                .w_full()
                .gap(8.)
                .items_center()
                .child(
                    el().grow(1.)
                        .shrink()
                        .child(notice(look, Kind::Error, message).key("syncplay-groups-error")),
                )
                .child(
                    Button::quiet("syncplay-retry", tr!("widget-retry"))
                        .compact()
                        .build(look)
                        .on_press(|state: &mut State, _: &mut Tx| {
                            if let Some(browser) = state.browser_mut() {
                                browser.services.syncplay.refresh_groups();
                            }
                        }),
                ),
        );
    } else if syncplay.groups.is_empty() {
        body = body.child(
            col()
                .w_full()
                .py(16.)
                .center()
                .gap(10.)
                .child(icon(&icons::GROUPS, 34.).color(look.ink_muted))
                .child(phrase(look, theme::SM, look.ink_muted, tr!("shell-syncplay-empty")).key("syncplay-empty")),
        );
    } else {
        body = body.child(
            phrase(look, theme::XS, look.ink_muted, tr!("shell-syncplay-join-section")).key("syncplay-join-section"),
        );
        body = body.children(syncplay.groups.iter().map(|group| join_row(look, group)));
    }
    let label = tr!("shell-syncplay-new-group");
    let new_group = if syncplay.groups.is_empty() {
        Button::brand("syncplay-new-group", label)
    } else {
        Button::quiet("syncplay-new-group", label)
    };
    let body = body.child(new_group.wide().build(look).on_press(|state: &mut State, _: &mut Tx| {
        let name = new_group_name(state);
        choose(state, GroupAction::Create(name));
    }));
    col()
        .w_full()
        .gap(12.)
        .child(heading(
            look,
            tr!("shell-syncplay-title"),
            None,
            tr!("shell-syncplay-description"),
        ))
        .child(body.max_h(JOIN_MAX_H).scroll(ScrollSpec::default()))
}

/// A panel heading: its title, an optional state note and dot at the right, and a muted line.
fn heading(look: Look, title: String, status: Option<(String, Color)>, line: String) -> El {
    let mut top = row().w_full().items_center().gap(8.).child(
        phrase(look, theme::LG, look.ink, title)
            .key("syncplay-title")
            .grow(1.)
            .truncate(),
    );
    if let Some((note, dot)) = status {
        top = top
            .child(
                phrase(look, theme::XS, look.ink_muted, note)
                    .key("syncplay-status")
                    .nowrap(),
            )
            .child(status_dot(dot));
    }
    col()
        .w_full()
        .gap(4.)
        .child(top)
        .child(phrase(look, theme::SM, look.ink_muted, line).key("syncplay-line"))
}

/// Who's in the group, one row each, the user marked "you".
fn members(look: Look, group: &GroupInfo, user: &str) -> El {
    let watching = tr!("shell-group-watching", count = group.participants.len().to_string());
    let mut section = col()
        .w_full()
        .gap(2.)
        .child(phrase(look, theme::XS, look.ink_muted, watching).key("syncplay-watching"));
    for name in &group.participants {
        let you = name == user;
        let label = if you {
            format!("{name}, {}", tr!("shell-group-you"))
        } else {
            name.clone()
        };
        let mut person = row()
            .key(format!("syncplay-member-{name}"))
            .w_full()
            .min_h(36.)
            .gap(10.)
            .items_center()
            .role("listitem")
            .label(label)
            .child(avatar(look, name, 28.))
            .child(phrase(look, theme::BASE, look.ink, name.clone()).truncate());
        if you {
            person = person.child(phrase(look, theme::XS, look.ink_muted, tr!("shell-group-you")));
        }
        section = section.child(person);
    }
    section
}

/// A group to join: its members' avatars, its name, who's in it and what it's doing, and a Join
/// action at the right end.
fn join_row(look: Look, group: &GroupInfo) -> El {
    let mut names: Vec<&str> = group.participants.iter().map(String::as_str).collect();
    if names.is_empty() {
        names.push(&group.group_name);
    }
    let shown = &names[..names.len().min(3)];
    let (status, dot) = group_status(look, group.state);
    let people = people(&group.participants);
    let subtitle = tr!(
        "shell-group-subtitle",
        people = people.as_str(),
        status = status.as_str()
    );
    let label = tr!(
        "shell-syncplay-join-label",
        group = group.group_name.as_str(),
        people = people.as_str()
    );
    let avatars = row()
        .shrink_by(0.)
        .gap(2.)
        .children(shown.iter().map(|name| avatar(look, name, 28.)));
    let words = col()
        .grow(1.)
        .shrink()
        .gap(2.)
        .child(phrase(look, theme::BASE, look.ink, group.group_name.clone()).truncate())
        .child(
            row()
                .gap(6.)
                .items_center()
                .child(status_dot(dot))
                .child(phrase(look, theme::XS, look.ink_muted, subtitle).truncate()),
        );
    let action = row()
        .shrink_by(0.)
        .h(30.)
        .px(12.)
        .center()
        .radius(10.)
        .fill(look.brand)
        .child(phrase(look, theme::SM, look.brand_foreground, tr!("shell-syncplay-join")).nowrap());
    let id = group.group_id.clone();
    row()
        .key(format!("syncplay-join-{id}"))
        .w_full()
        .min_h(56.)
        .px(12.)
        .gap(12.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(look.inset)
        .hover_fill(look.inset_hover)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .focus_ring(2., -2., look.brand)
        .on_press(move |state: &mut State, _: &mut Tx| choose(state, GroupAction::Join(id.clone())))
        .child(avatars)
        .child(words)
        .child(action)
}

/// The group's queue: its overline with shuffle and repeat, then its entries.
fn queue_section(look: Look, syncplay: &tabbyfin_engine::syncplay::SyncPlay, queue: &PlayQueue) -> El {
    let (icon_repeat, repeat_tip, repeat_on) = match queue.repeat_mode {
        RepeatMode::RepeatNone => (&icons::REPEAT, tr!("shell-queue-repeat-off"), false),
        RepeatMode::RepeatAll => (&icons::REPEAT, tr!("shell-queue-repeat-all"), true),
        RepeatMode::RepeatOne => (&icons::REPEAT_ONE, tr!("shell-queue-repeat-one"), true),
    };
    let repeat = Round::new("syncplay-repeat", icon_repeat, repeat_tip)
        .size(TOGGLE, TOGGLE_ICON)
        .on(repeat_on)
        .build(look)
        .on_press(|state: &mut State, _: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.services.syncplay.cycle_repeat();
            }
        });
    let shuffled = queue.shuffle_mode == ShuffleMode::Shuffle;
    let shuffle_tip = if shuffled {
        tr!("shell-queue-shuffle-on")
    } else {
        tr!("shell-queue-shuffle-off")
    };
    let shuffle = Round::new("syncplay-shuffle", &icons::SHUFFLE, shuffle_tip)
        .size(TOGGLE, TOGGLE_ICON)
        .on(shuffled)
        .build(look)
        .on_press(|state: &mut State, _: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.services.syncplay.toggle_shuffle();
            }
        });
    let overline = row()
        .w_full()
        .h(30.)
        .items_center()
        .gap(4.)
        .child(
            phrase(look, theme::XS, look.ink_muted, tr!("shell-queue"))
                .key("syncplay-queue-title")
                .grow(1.),
        )
        .child(shuffle)
        .child(repeat);
    let last = queue.playlist.len() - 1;
    let rows = queue.playlist.iter().enumerate().map(|(index, entry)| {
        let id = entry.playlist_item_id.clone();
        let key = queue_key(&id);
        let name = syncplay
            .names
            .get(&entry.item_id)
            .cloned()
            .unwrap_or_else(|| "…".into());
        let playing = queue.playing_item_index == index as i32;
        let moves = handles(look, &key, index > 0, index < last, tr!("shell-queue-remove"), {
            let id = id.clone();
            move |state: &mut State, by: i32, _: &mut Tx| {
                let Some(browser) = state.browser_mut() else {
                    return;
                };
                match by {
                    0 => browser.services.syncplay.remove_entry(id.clone()),
                    by => browser.services.syncplay.move_entry(id.clone(), by as isize),
                }
            }
        });
        let label = if playing {
            tr!("shell-queue-playing", name = name.clone())
        } else {
            name.clone()
        };
        list_row(
            look,
            key.clone(),
            Some(number_slot(look, index + 1, playing)),
            name,
            None,
            Some(moves),
        )
        .label(label)
        .on_press(move |state: &mut State, _: &mut Tx| {
            state.close_popup();
            if let Some(browser) = state.browser_mut() {
                browser.services.syncplay.play_entry(id.clone());
            }
        })
    });
    col()
        .w_full()
        .gap(8.)
        .child(overline)
        .child(list_block(look, rows).max_h(QUEUE_MAX_H).scroll(ScrollSpec::default()))
}

fn queue_key(playlist_item_id: &str) -> String {
    format!("syncplay-queue-{playlist_item_id}")
}

/// The queue entry a focused key names, if it's one of the group's.
fn queue_id_for(state: &State, focused: &str) -> Option<String> {
    let queue = state.browser()?.services.syncplay.queue.as_ref()?;
    queue
        .playlist
        .iter()
        .find(|entry| queue_key(&entry.playlist_item_id) == focused)
        .map(|entry| entry.playlist_item_id.clone())
}

/// The panel's keys beyond the focus group's arrows and Enter: Alt+Up/Down move the focused
/// queue entry, Delete removes it, Backspace or Alt+Left closes the panel, and Ctrl/Cmd+F closes
/// it and opens Search.
fn panel_keys(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let plain = event.mods.is_empty();
    if (plain && event.key == Key::Backspace) || (event.mods.alt && event.key == Key::Left) {
        state.close_popup();
        return true;
    }
    if event.is_command('f')
        || (event.mods.ctrl && matches!(&event.key, Key::Text(typed) if typed.eq_ignore_ascii_case("f")))
    {
        state.close_popup();
        if let Some(browser) = state.browser_mut() {
            browser.open_search(tx);
        }
        return true;
    }
    if event.mods.alt && matches!(event.key, Key::Up | Key::Down) {
        let step = if event.key == Key::Up { -1 } else { 1 };
        if let Some(id) = tx.focused().and_then(|key| queue_id_for(state, key))
            && let Some(browser) = state.browser_mut()
        {
            browser.services.syncplay.move_entry(id, step);
        }
        return true;
    }
    if plain && event.key == Key::Delete {
        if let Some(id) = tx.focused().and_then(|key| queue_id_for(state, key))
            && let Some(browser) = state.browser_mut()
        {
            browser.services.syncplay.remove_entry(id);
        }
        return true;
    }
    false
}

/// Does what a SyncPlay choice says, closing the panel. Joining or starting a group while
/// casting asks first, since casting and SyncPlay don't mix.
fn choose(state: &mut State, action: GroupAction) {
    state.close_popup();
    if state.browser().is_some_and(|browser| browser.services.is_casting()) {
        state.open_dialog(StopCast { action });
        return;
    }
    if let Some(browser) = state.browser_mut() {
        match action {
            GroupAction::Join(id) => browser.services.syncplay.join(id),
            GroupAction::Create(name) => browser.services.syncplay.create(name),
        }
    }
}

/// The question before joining or starting a group while casting: the cast stops first. Enter
/// confirms, as it does in the egui app.
struct StopCast {
    action: GroupAction,
}

impl Dialog for StopCast {
    fn view(&self, scene: Scene) -> El {
        let look = scene.look;
        let device = scene
            .services
            .cast
            .session
            .as_ref()
            .map_or_else(String::new, |session| session.device.name.clone());
        let title = match &self.action {
            GroupAction::Join(_) => tr!("cast-stop-join-title"),
            GroupAction::Create(_) => tr!("cast-stop-create-title"),
        };
        let note = tr!("cast-stop-note", device = device.as_str());
        let action = self.action.clone();
        let button_action = action.clone();
        let main = Button::danger("dialog-main", tr!("cast-stop")).build(look).on_press(
            move |state: &mut State, tx: &mut Tx| {
                state.close_dialog();
                stop_cast_and_then(state, &button_action, tx);
            },
        );
        col()
            .w_full()
            .on_key(move |state: &mut State, event: &KeyEvent, tx: &mut Tx| {
                if event.mods.is_empty() && event.key == Key::Enter {
                    state.close_dialog();
                    stop_cast_and_then(state, &action, tx);
                    return true;
                }
                false
            })
            .child(dialog_heading(look, title, Some(note)))
            .child(dialog_buttons(look, Ready::Usable, main))
    }

    fn width(&self) -> f32 {
        460.
    }
}

/// Stops the cast and carries out `action` once the dialog is answered.
fn stop_cast_and_then(state: &mut State, action: &GroupAction, _: &mut Tx) {
    if let Some(browser) = state.browser_mut() {
        browser.services.stop_cast();
        match action {
            GroupAction::Join(id) => browser.services.syncplay.join(id.clone()),
            GroupAction::Create(name) => browser.services.syncplay.create(name.clone()),
        }
    }
}

/// The name New group gives the group: "{user}'s group".
fn new_group_name(state: &State) -> String {
    let user = state
        .browser()
        .map_or_else(String::new, |browser| browser.services.session.user.name.clone());
    tr!("shell-new-group-name", user = user.as_str())
}

/// Who's in a group, as a sentence: "dev", "dev and ana", "dev, ana and bo".
fn people(names: &[String]) -> String {
    match names {
        [] => tr!("shell-people-nobody"),
        [one] => one.clone(),
        [rest @ .., last] => {
            let others = rest.join(", ");
            tr!("shell-people-and", others = others.as_str(), last = last.as_str())
        }
    }
}

/// A group's state as a note and the colour of the dot beside it.
fn group_status(look: Look, state: GroupState) -> (String, Color) {
    match state {
        GroupState::Playing => (tr!("shell-group-status-playing"), look.success),
        GroupState::Waiting => (tr!("shell-group-status-waiting"), look.warning),
        GroupState::Paused => (tr!("shell-group-status-paused"), look.ink_muted),
        GroupState::Idle => (tr!("shell-group-status-idle"), look.ink_muted),
    }
}

#[cfg(test)]
mod tests;
