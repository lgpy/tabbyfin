//! Headless playback-session registration harness.
//!
//! This is a state/input/element harness, not a production playback controller. The shell maps
//! fixture keys to starts, registrations, and retirements; core `SessionBook` owns generation,
//! current-slot, pending-value, and retirement decisions. Only a registered retirement increments
//! the fixture's shell end-effect counter. No player, open request, reporting, or real async task
//! exists here, and Right/Enter/L/E are fixture inputs rather than proposed production bindings.

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::playback::{Retirement, SessionBook};

/// Shell-owned observations around the core-owned session book.
#[derive(Default)]
pub struct State {
    book: SessionBook<String>,
    action: Option<String>,
    end_effects: usize,
}

impl State {
    fn start(&mut self) {
        let generation = self.book.start();
        self.action = Some(format!("start-{generation}"));
    }

    fn register(&mut self, generation: u64, value: String) {
        let registered = self.book.register(generation, value);
        self.action = Some(if registered {
            format!("registered-{generation}")
        } else {
            format!("rejected-{generation}")
        });
    }

    fn register_current(&mut self) {
        let generation = self.book.generation();
        self.register(generation, format!("item-{generation}"));
    }

    /// Simulates an old open completing after a newer start claimed the slot.
    fn register_oldest(&mut self) {
        let Some(generation) = self.book.generations().first().copied() else {
            self.action = Some("rejected-none".to_owned());
            return;
        };
        self.register(generation, "stale".to_owned());
    }

    /// Retires the oldest generation and counts only the shell effects of a registered value.
    fn end_oldest(&mut self) {
        let Some(generation) = self.book.generations().first().copied() else {
            self.action = Some("absent-none".to_owned());
            return;
        };
        self.action = Some(match self.book.retire(generation) {
            Retirement::Registered(value) => {
                self.end_effects += 1;
                self.book.release(generation);
                format!("ended-{value}")
            }
            Retirement::Pending => format!("pending-{generation}"),
            Retirement::Absent => format!("absent-{generation}"),
        });
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    let current = state.book.generation();
    let ownership = if state.book.is_current(current) {
        "current"
    } else {
        "released"
    };
    page = page.child(text(ownership).key(format!("owner-{current}-{ownership}")));
    for generation in state.book.generations() {
        let value = state.book.with_mut(generation, |value| value.clone());
        let status = value.as_deref().unwrap_or("pending");
        page = page.child(text(status).key(format!("session-{generation}-{status}")));
    }
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    page = page.child(text("end-effects").key(format!("end-effects-{}", state.end_effects)));
    page
}

/// Right/Enter/L/E are only fixture mappings around the shared session book.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Right => {
            state.start();
            true
        }
        Key::Enter => {
            state.register_current();
            true
        }
        Key::Text(key) if key == "l" => {
            state.register_oldest();
            true
        }
        Key::Text(key) if key == "e" => {
            state.end_oldest();
            true
        }
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune playback session harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods};

    use super::*;

    fn runtime() -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(State::default())
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn text_key(key: &str) -> Key {
        Key::Text(key.to_owned())
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    #[test]
    fn current_registration_and_retirement_project_through_real_elements() {
        let mut rt = runtime();
        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "session-"), ["session-1-pending"]);
        assert_eq!(keys(&rt, "owner-"), ["owner-1-current"]);

        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-registered-1"]);
        assert_eq!(keys(&rt, "session-"), ["session-1-item-1"]);

        press(&mut rt, text_key("e"));
        assert_eq!(keys(&rt, "action-"), ["action-ended-item-1"]);
        assert_eq!(keys(&rt, "end-effects-"), ["end-effects-1"]);
        assert!(keys(&rt, "session-").is_empty());
        assert_eq!(keys(&rt, "owner-"), ["owner-1-released"]);
    }

    #[test]
    fn late_registration_after_supersession_has_no_value_or_end_effects() {
        let mut rt = runtime();
        press(&mut rt, Key::Right);
        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "session-"), ["session-1-pending", "session-2-pending"]);
        assert_eq!(keys(&rt, "owner-"), ["owner-2-current"]);

        press(&mut rt, text_key("l"));
        assert_eq!(keys(&rt, "action-"), ["action-rejected-1"]);
        assert_eq!(keys(&rt, "session-"), ["session-1-pending", "session-2-pending"]);
        assert_eq!(keys(&rt, "end-effects-"), ["end-effects-0"]);

        press(&mut rt, text_key("e"));
        assert_eq!(keys(&rt, "action-"), ["action-pending-1"]);
        assert_eq!(keys(&rt, "end-effects-"), ["end-effects-0"]);
        assert_eq!(keys(&rt, "session-"), ["session-2-pending"]);
        assert_eq!(keys(&rt, "owner-"), ["owner-2-current"]);

        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-registered-2"]);
        assert_eq!(keys(&rt, "session-"), ["session-2-item-2"]);
        press(&mut rt, text_key("e"));
        assert_eq!(keys(&rt, "action-"), ["action-ended-item-2"]);
        assert_eq!(keys(&rt, "end-effects-"), ["end-effects-1"]);
    }

    #[test]
    fn registered_values_are_not_replaced_or_retired_twice() {
        let mut rt = runtime();
        press(&mut rt, Key::Right);
        press(&mut rt, Key::Enter);
        press(&mut rt, text_key("l"));
        assert_eq!(keys(&rt, "action-"), ["action-rejected-1"]);
        assert_eq!(keys(&rt, "session-"), ["session-1-item-1"]);

        press(&mut rt, text_key("e"));
        assert_eq!(keys(&rt, "action-"), ["action-ended-item-1"]);
        assert_eq!(keys(&rt, "end-effects-"), ["end-effects-1"]);
        press(&mut rt, text_key("e"));
        assert_eq!(keys(&rt, "action-"), ["action-absent-none"]);
        assert_eq!(keys(&rt, "end-effects-"), ["end-effects-1"]);
    }
}
