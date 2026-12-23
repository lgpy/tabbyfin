//! Headless Rune integration harnesses for Tabbyfin's shared core policies.
//!
//! These are not production screens or visual designs. They prove that a real Rune runtime can
//! drive the UI-independent [`tabbyfin_core::browse`] cursor, [`tabbyfin_core::live`] refresh,
//! [`tabbyfin_core::downloads`] offline watch/pending-report policy and on-disk store
//! paths/JSON shape, [`tabbyfin_core::credentials`] fallback token-file path/write/read,
//! [`tabbyfin_core::hero`] Home selection/crossfade/turn timing/sizing,
//! [`tabbyfin_core::item_menu`] item user-data/action policy,
//! [`tabbyfin_core::markers`] chapter/segment navigation and skip policy,
//! [`tabbyfin_core::local_queue`] solo queue history/repeat/end policy,
//! [`tabbyfin_core::playback`] finished/lost/terminal dispositions, session registration/ownership,
//! generation-tagged subscription delivery/liveness, engine-independent offer negotiation
//! (source selection, stream URLs, language track picks and their delivery, resolved play specs),
//! [`tabbyfin_core::quick_connect`] real async sign-in/device authorization plus poll classification,
//! [`tabbyfin_core::session`] real password sign-in/restore/revocation tasks, restore
//! classification, offline reconnect backoff, multi-account selection/forget policy, and session
//! account persistence/removal,
//! [`tabbyfin_core::server_probe`] real address/startup probe tasks and version/certificate policy,
//! [`tabbyfin_core::library`] value filters and [`tabbyfin_core::library_menu`] menu/year/jump-bar policy,
//! [`tabbyfin_core::layout`] adaptive/scroll policies and [`tabbyfin_core::images`] queue/memory
//! eviction, [`tabbyfin_core::remote`] wire-request projection and [`tabbyfin_core::trickplay`]
//! tile policy, plus [`tabbyfin_core::pip`] aspect geometry while the shell retains input mapping,
//! activation, pointer handling, wakeups, area IDs, sources, and shell flags. No element is
//! focusable, so Rune's focus navigation does not consume the app's keys.

pub mod accounts;
pub mod credential_fallback;
pub mod device_authorization;
pub mod download_persist;
pub mod download_store;
pub mod downloads;
pub mod hero;
pub mod hero_size;
pub mod hero_state;
pub mod image_cache;
pub mod image_queue;
pub mod item_menu;
pub mod layout;
pub mod library_filters;
pub mod library_jump;
pub mod library_menu;
pub mod live;
pub mod local_queue;
pub mod markers;
pub mod page_scroll;
pub mod pip;
pub mod playback_end;
pub mod playback_session;
pub mod playback_spec;
pub mod playback_subscription;
pub mod quick_connect;
pub mod remote;
pub mod restore;
pub mod server_probe;
pub mod session_persistence;
pub mod sign_in;
pub mod trickplay;

use rune::{AppSpec, Color, Cx, El, Key, KeyEvent, Tx, col, el, hex, row, text};
use tabbyfin_core::browse::{Cursor, Move, Position, Section};

const TITLES: [&[&str]; 2] = [
    &["Arrival", "Blade Runner 2049", "Dune", "Heat"],
    &["Severance", "Dark", "Fargo"],
];

fn sections() -> [Section; 2] {
    [Section::row(4), Section::row(3)]
}

/// State inspected by the headless tests. Fields stay private to the harness.
#[derive(Default)]
pub struct State {
    cursor: Cursor,
    open: Option<Position>,
}

impl State {
    fn title(&self, position: Position) -> &'static str {
        TITLES[position.section][position.index]
    }
}

/// Maps Rune's keys to the shared cursor. Enter activates the selection, or shows a hidden cursor
/// like the egui adapter; Escape closes the opened card before hiding the cursor.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Enter => {
            if let Some(position) = state.cursor.selected() {
                state.open = Some(position);
            } else {
                state.cursor.apply(Move::Left, &sections());
            }
            return true;
        }
        Key::Escape => {
            if state.open.take().is_none() {
                state.cursor.hide();
            }
            return true;
        }
        _ => {}
    }
    let mv = match &event.key {
        Key::Left => Move::Left,
        Key::Right => Move::Right,
        Key::Up => Move::Up,
        Key::Down => Move::Down,
        Key::Tab => Move::NextSection,
        _ => return false,
    };
    state.cursor.apply(mv, &sections()).is_some()
}

fn color(value: &str) -> Color {
    hex(value).expect("a valid harness colour")
}

/// A minimal element fixture, not a proposed Tabbyfin layout.
fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col().padding(24.0).gap(12.0);
    for (section, titles) in TITLES.iter().enumerate() {
        let mut line = row().gap(8.0);
        for (index, title) in titles.iter().enumerate() {
            let position = Position { section, index };
            let selected = state.cursor.is_selected(section, index);
            line = line.child(
                el().key(format!("card-{section}-{index}"))
                    .size(140.0, 48.0)
                    .padding(8.0)
                    .fill(if selected { color("#221b31") } else { color("#1a1526") })
                    .on_hover(|state: &mut State| {
                        state.cursor.hide();
                    })
                    .on_press(move |state: &mut State| {
                        state.cursor.hide();
                        state.open = Some(position);
                    })
                    .child(text(*title)),
            );
        }
        page = page.child(line);
    }
    if let Some(position) = state.open {
        page = page.child(text(state.title(position)).key("open-title"));
    }
    page
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new("Tabbyfin Rune browse harness", (640.0, 360.0), State::default, view)
    }
}

#[cfg(test)]
mod tests {
    use rune::{App, Env, Mods};

    use super::*;

    fn pos(section: usize, index: usize) -> Position {
        Position { section, index }
    }

    fn runtime() -> rune::Runtime<State> {
        let mut rt = App::new(spec()).headless_runtime((640.0, 360.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn rune_keys_drive_the_shared_cursor() {
        let mut rt = runtime();
        assert_eq!(rt.state.cursor.selected(), None);
        press(&mut rt, Key::Right);
        assert_eq!(
            rt.state.cursor.selected(),
            Some(pos(0, 0)),
            "the first press only shows"
        );
        press(&mut rt, Key::Right);
        assert_eq!(rt.state.cursor.selected(), Some(pos(0, 1)));
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.cursor.selected(), Some(pos(1, 1)));
        press(&mut rt, Key::Up);
        assert_eq!(rt.state.cursor.selected(), Some(pos(0, 1)));
        press(&mut rt, Key::Tab);
        assert_eq!(rt.state.cursor.selected(), Some(pos(1, 0)));
    }

    #[test]
    fn enter_and_escape_keep_activation_in_the_shell() {
        let mut rt = runtime();
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.open, None);
        assert_eq!(rt.state.cursor.selected(), Some(pos(0, 0)));
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.open, Some(pos(0, 0)));
        press(&mut rt, Key::Escape);
        assert_eq!(rt.state.open, None);
        assert_eq!(rt.state.cursor.selected(), Some(pos(0, 0)));
        press(&mut rt, Key::Escape);
        assert_eq!(rt.state.cursor.selected(), None);
    }

    #[test]
    fn pointer_input_hides_the_cursor_and_opens_a_card() {
        let mut rt = runtime();
        press(&mut rt, Key::Right);
        assert_eq!(rt.state.cursor.selected(), Some(pos(0, 0)));
        let (x, y) = rt.find("card-0-1").expect("the second card");
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.cursor.selected(), None);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.open, Some(pos(0, 1)));
        assert_eq!(rt.state.cursor.selected(), None);
    }
}
