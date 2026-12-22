//! Headless saved-session restore and offline-reconnect harness.
//!
//! This is a state/input/element fixture, not a production restore screen or controller. The
//! shell supplies one error per Enter and requests backoff steps with R; core owns failure
//! classification and delay state. Credential deletion, offline sessions, tasks, timers, network
//! requests, and navigation stay with the shell and are not carried out here. Enter/R are fixture
//! inputs, not proposed production bindings.

use jellyfin::Error;
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::session::{ReconnectBackoff, RestoreFailure, classify_restore_failure};

/// Shell-owned error input around the shared restore policies.
#[derive(Default)]
pub struct State {
    /// One fixture response: the outer None means no input; the inner None is a missing token.
    pub error: Option<Option<Error>>,
    backoff: ReconnectBackoff,
    action: Option<String>,
}

impl State {
    /// Projects one core restore classification without changing credentials or opening a screen.
    fn classify(&mut self) {
        let error = self.error.take().expect("the fixture supplies one restore error");
        let failure = classify_restore_failure(error.as_ref());
        self.action = Some(match &failure {
            RestoreFailure::MissingToken => "missing-token".to_owned(),
            RestoreFailure::Expired(_) => "expired".to_owned(),
            RestoreFailure::Unreachable(_) => "unreachable".to_owned(),
            RestoreFailure::Failed(error) => format!("failed-{}", error.code),
        });
    }

    /// Advances core's backoff without starting a task or setting a timer.
    fn retry(&mut self) {
        self.action = Some(format!("retry-{}", self.backoff.failed().as_secs()));
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let wait = state.backoff.wait().as_secs();
    let mut page = col().child(text(format!("wait-{wait}")).key(format!("wait-{wait}")));
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    page
}

/// Enter/R are only fixture input mappings around the shared restore policies.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Enter => {
            state.classify();
            true
        }
        Key::Text(text) if text == "r" => {
            state.retry();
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
            "Tabbyfin Rune saved-session restore harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::Error;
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

    fn classify(rt: &mut rune::Runtime<State>, error: Option<Error>) {
        rt.update(|state, _| state.error = Some(error));
        press(rt, Key::Enter);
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
    fn enter_projects_missing_expired_unreachable_and_other_failures() {
        let mut rt = runtime();
        classify(&mut rt, None);
        assert_eq!(keys(&rt, "action-"), ["action-missing-token"]);
        classify(&mut rt, Some(Error::Unauthorized));
        assert_eq!(keys(&rt, "action-"), ["action-expired"]);
        classify(&mut rt, Some(Error::ServerStarting));
        assert_eq!(keys(&rt, "action-"), ["action-unreachable"]);
        classify(
            &mut rt,
            Some(Error::Status {
                status: 500,
                message: "secret response body".into(),
            }),
        );
        assert_eq!(keys(&rt, "action-"), ["action-failed-status"]);
    }

    #[test]
    fn retry_input_projects_the_capped_backoff_without_setting_a_timer() {
        let mut rt = runtime();
        assert_eq!(keys(&rt, "wait-"), ["wait-10"]);
        for expected in [20, 40, 60, 60] {
            press(&mut rt, Key::Text("r".to_owned()));
            assert_eq!(keys(&rt, "action-"), [format!("action-retry-{expected}")]);
            assert_eq!(keys(&rt, "wait-"), [format!("wait-{expected}")]);
        }
    }
}
