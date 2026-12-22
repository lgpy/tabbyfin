//! Headless Quick Connect polling harness.
//!
//! This is a state/input/element fixture, not a production sign-in screen or controller. The
//! shell supplies one response per Enter; core owns wait/authenticate/expired/failure
//! classification. Requests, timers, cancellation, authentication, and navigation stay with the
//! shell and are not carried out here. Enter is a fixture input, not a proposed production binding.

use jellyfin::Error;
use jellyfin::models::QuickConnectResult;
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::quick_connect::{self, QuickConnectPoll};

/// Shell-owned responses around the shared Quick Connect polling policy.
#[derive(Default)]
pub struct State {
    pub response: Option<Result<QuickConnectResult, Error>>,
    action: Option<String>,
}

impl State {
    /// Projects one core classification without polling or authenticating.
    fn poll(&mut self) {
        let response = self
            .response
            .take()
            .expect("the fixture supplies one response per poll");
        self.action = Some(match quick_connect::poll(response) {
            QuickConnectPoll::Wait => "wait".to_owned(),
            QuickConnectPoll::Authenticate => "authenticate".to_owned(),
            QuickConnectPoll::Expired => "expired".to_owned(),
            QuickConnectPoll::Failed(error) => format!("failed-{}", error.code),
        });
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    page
}

/// Enter is only a fixture input mapping around the shared poll policy.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    if event.key == Key::Enter {
        state.poll();
        true
    } else {
        false
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune Quick Connect harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::Error;
    use jellyfin::models::QuickConnectResult;
    use rune::{Env, Mods};

    use super::*;

    fn state(authenticated: bool) -> Result<QuickConnectResult, Error> {
        Ok(QuickConnectResult {
            authenticated,
            secret: "secret".into(),
            code: "482913".into(),
        })
    }

    fn runtime() -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(State::default())
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn poll(rt: &mut rune::Runtime<State>, response: Result<QuickConnectResult, Error>) {
        rt.update(|state, _| state.response = Some(response));
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn actions(rt: &rune::Runtime<State>) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with("action-"))
            .collect()
    }

    #[test]
    fn enter_projects_wait_then_authenticate() {
        let mut rt = runtime();
        poll(&mut rt, state(false));
        assert_eq!(actions(&rt), ["action-wait"]);
        poll(&mut rt, state(true));
        assert_eq!(actions(&rt), ["action-authenticate"]);
    }

    #[test]
    fn enter_distinguishes_expiry_from_other_failures() {
        let mut rt = runtime();
        poll(&mut rt, Err(Error::NotFound));
        assert_eq!(actions(&rt), ["action-expired"]);
        poll(&mut rt, Err(Error::Unauthorized));
        assert_eq!(actions(&rt), ["action-failed-unauthorized"]);
        poll(
            &mut rt,
            Err(Error::Status {
                status: 503,
                message: "secret response body".into(),
            }),
        );
        assert_eq!(actions(&rt), ["action-failed-status"]);
    }
}
