//! Headless Quick Connect sign-in and device-authorization harness.
//!
//! This is a state/input/element fixture, not a production sign-in screen, device dialog, or
//! controller. The shell supplies responses and typed input; core owns poll and authorization
//! classification plus code normalization. Requests, timers, cancellation, authentication,
//! enabled checks, and navigation stay with the shell and are not carried out here. Enter/A/E/N
//! are fixture inputs, not proposed production bindings.

use jellyfin::Error;
use jellyfin::models::QuickConnectResult;
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::quick_connect::{self, QuickConnectAuthorizationStep, QuickConnectEnabled, QuickConnectPoll};

/// Shell-owned responses and input around the shared Quick Connect policies.
#[derive(Default)]
pub struct State {
    pub response: Option<Result<QuickConnectResult, Error>>,
    pub authorization: Option<Result<(), Error>>,
    pub enabled: Option<Result<bool, Error>>,
    pub typed: String,
    action: Option<String>,
}

impl State {
    /// Projects one core poll classification without polling or authenticating.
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

    /// Projects the first authorization result without requesting or checking enabled state.
    fn authorize(&mut self) {
        let response = self
            .authorization
            .take()
            .expect("the fixture supplies one authorization response");
        self.action = Some(match quick_connect::authorize(response) {
            QuickConnectAuthorizationStep::Done => "authorized".to_owned(),
            QuickConnectAuthorizationStep::CheckEnabled => "check-enabled".to_owned(),
            QuickConnectAuthorizationStep::Failed(error) => format!("failed-{}", error.code),
        });
    }

    /// Projects the enabled check without performing the request.
    fn enabled(&mut self) {
        let response = self.enabled.take().expect("the fixture supplies one enabled response");
        self.action = Some(match quick_connect::enabled_after_unauthorized(response) {
            QuickConnectEnabled::Off => "off".to_owned(),
            QuickConnectEnabled::Failed(error) => format!("failed-{}", error.code),
        });
    }

    /// Projects normalized typed input without sending it.
    fn normalize(&mut self) {
        self.action = Some(format!("code-{}", quick_connect::normalize_code(&self.typed)));
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    page
}

/// Enter/A/E/N are only fixture input mappings around the shared Quick Connect policies.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Enter => {
            state.poll();
            true
        }
        Key::Text(text) if text == "a" => {
            state.authorize();
            true
        }
        Key::Text(text) if text == "e" => {
            state.enabled();
            true
        }
        Key::Text(text) if text == "n" => {
            state.normalize();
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

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn poll(rt: &mut rune::Runtime<State>, response: Result<QuickConnectResult, Error>) {
        rt.update(|state, _| state.response = Some(response));
        press(rt, Key::Enter);
    }

    fn authorize(rt: &mut rune::Runtime<State>, response: Result<(), Error>) {
        rt.update(|state, _| state.authorization = Some(response));
        press(rt, Key::Text("a".to_owned()));
    }

    fn enabled(rt: &mut rune::Runtime<State>, response: Result<bool, Error>) {
        rt.update(|state, _| state.enabled = Some(response));
        press(rt, Key::Text("e".to_owned()));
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

    #[test]
    fn authorize_input_projects_done_then_enabled_check_and_off() {
        let mut rt = runtime();
        authorize(&mut rt, Ok(()));
        assert_eq!(actions(&rt), ["action-authorized"]);
        authorize(&mut rt, Err(Error::Unauthorized));
        assert_eq!(actions(&rt), ["action-check-enabled"]);
        enabled(&mut rt, Ok(false));
        assert_eq!(actions(&rt), ["action-off"]);
    }

    #[test]
    fn authorization_preserves_dead_token_check_failure_and_wrong_code() {
        let mut rt = runtime();
        authorize(&mut rt, Err(Error::Unauthorized));
        enabled(&mut rt, Ok(true));
        assert_eq!(actions(&rt), ["action-failed-unauthorized"]);

        authorize(&mut rt, Err(Error::Unauthorized));
        enabled(
            &mut rt,
            Err(Error::Status {
                status: 500,
                message: "secret response body".into(),
            }),
        );
        assert_eq!(actions(&rt), ["action-failed-status"]);

        authorize(&mut rt, Err(Error::NotFound));
        assert_eq!(actions(&rt), ["action-failed-not-found"]);
    }

    #[test]
    fn code_input_projects_normalized_code_without_sending_it() {
        let mut rt = runtime();
        rt.update(|state, _| state.typed = " 123 456\t".to_owned());
        press(&mut rt, Key::Text("n".to_owned()));
        assert_eq!(actions(&rt), ["action-code-123456"]);
    }
}
