//! Headless server-address and sign-in probe harness.
//!
//! This is a state/input/element fixture, not a production sign-in screen or network controller.
//! The shell supplies addresses, public-info responses, errors, and elapsed time; core owns URL
//! candidates, version validation, error actions, and final failures. Requests, logs, progress,
//! sleeps, certificate handling, and fallback stay with the shell and are not carried out here.
//! Enter/C/E/F are fixture inputs, not proposed production bindings.

use std::time::Duration;

use jellyfin::Error;
use jellyfin::models::PublicSystemInfo;
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::server_probe::{self, ProbeErrorAction};

/// Shell-owned inputs around the shared server-probe policies.
#[derive(Default)]
pub struct State {
    pub input: String,
    pub server: Option<PublicSystemInfo>,
    /// One fixture error: the outer None means no input; the inner None is no recorded error.
    pub error: Option<Option<Error>>,
    pub elapsed: Duration,
    urls: Vec<String>,
    action: Option<String>,
}

impl State {
    /// Projects core's URL candidates without parsing or requesting them.
    fn candidate_urls(&mut self) {
        self.urls = server_probe::candidates(&self.input);
        self.action = None;
    }

    /// Projects version validation without connecting to the server.
    fn version(&mut self) {
        let server = self.server.take().expect("the fixture supplies one server response");
        self.action = Some(match server_probe::probe_version(&server) {
            Ok(version) => format!("supported-{version}"),
            Err(error) => format!("failed-{}", error.code),
        });
    }

    /// Projects one request-error action without sleeping or trying another URL.
    fn error_action(&mut self) {
        let error = self.error.take().expect("the fixture supplies one request error");
        let error = error.as_ref().expect("an error action needs a request error");
        self.action = Some(match server_probe::probe_error_action(error, self.elapsed) {
            ProbeErrorAction::RetryStarting => "retry-starting".to_owned(),
            ProbeErrorAction::RefuseCertificate(error) => format!("certificate-{}", error.code),
            ProbeErrorAction::NextCandidate => "next-candidate".to_owned(),
        });
    }

    /// Projects the final failure without rendering it in a shell locale.
    fn final_failure(&mut self) {
        let error = self.error.take().expect("the fixture supplies one final error");
        self.action = Some(format!("failed-{}", server_probe::probe_failure(error.as_ref()).code));
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for (index, url) in state.urls.iter().enumerate() {
        page = page.child(text(url.as_str()).key(format!("candidate-{index}-{url}")));
    }
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    page
}

/// Enter/C/E/F are only fixture input mappings around the shared probe policies.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Enter => {
            state.version();
            true
        }
        Key::Text(text) if text == "c" => {
            state.candidate_urls();
            true
        }
        Key::Text(text) if text == "e" => {
            state.error_action();
            true
        }
        Key::Text(text) if text == "f" => {
            state.final_failure();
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
            "Tabbyfin Rune server probe harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::Error;
    use jellyfin::models::PublicSystemInfo;
    use rune::{Env, Mods};
    use tabbyfin_core::server_probe::STARTUP_WAIT;

    use super::*;

    fn info(version: Option<&str>) -> PublicSystemInfo {
        PublicSystemInfo {
            id: None,
            server_name: None,
            version: version.map(str::to_owned),
            product_name: None,
            local_address: None,
            startup_wizard_completed: Some(true),
        }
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

    fn candidates(rt: &mut rune::Runtime<State>, input: &str) {
        rt.update(|state, _| state.input = input.to_owned());
        press(rt, Key::Text("c".to_owned()));
    }

    fn version(rt: &mut rune::Runtime<State>, server: PublicSystemInfo) {
        rt.update(|state, _| state.server = Some(server));
        press(rt, Key::Enter);
    }

    fn error_action(rt: &mut rune::Runtime<State>, error: Error, elapsed: Duration) {
        rt.update(|state, _| {
            state.error = Some(Some(error));
            state.elapsed = elapsed;
        });
        press(rt, Key::Text("e".to_owned()));
    }

    fn final_failure(rt: &mut rune::Runtime<State>, error: Option<Error>) {
        rt.update(|state, _| state.error = Some(error));
        press(rt, Key::Text("f".to_owned()));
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
    fn candidate_input_projects_https_then_http_fallback() {
        let mut rt = runtime();
        candidates(&mut rt, "jellyfin.example.com");
        assert_eq!(
            keys(&rt, "candidate-"),
            [
                "candidate-0-https://jellyfin.example.com",
                "candidate-1-http://jellyfin.example.com",
            ]
        );
        candidates(&mut rt, "http://192.168.1.10:8096");
        assert_eq!(keys(&rt, "candidate-"), ["candidate-0-http://192.168.1.10:8096"]);
    }

    #[test]
    fn version_input_projects_supported_missing_and_unsupported_servers() {
        let mut rt = runtime();
        version(&mut rt, info(Some("12.2.0")));
        assert_eq!(keys(&rt, "action-"), ["action-supported-12.2.0"]);
        version(&mut rt, info(None));
        assert_eq!(keys(&rt, "action-"), ["action-failed-missing-version"]);
        version(&mut rt, info(Some("10.10.7")));
        assert_eq!(keys(&rt, "action-"), ["action-failed-unsupported-version"]);
    }

    #[test]
    fn error_inputs_project_the_deadline_and_final_failures() {
        let mut rt = runtime();
        error_action(&mut rt, Error::ServerStarting, STARTUP_WAIT - Duration::from_millis(1));
        assert_eq!(keys(&rt, "action-"), ["action-retry-starting"]);
        error_action(&mut rt, Error::ServerStarting, STARTUP_WAIT);
        assert_eq!(keys(&rt, "action-"), ["action-next-candidate"]);
        final_failure(&mut rt, None);
        assert_eq!(keys(&rt, "action-"), ["action-failed-unreachable"]);
        final_failure(&mut rt, Some(Error::NotFound));
        assert_eq!(keys(&rt, "action-"), ["action-failed-not-jellyfin"]);
    }
}
