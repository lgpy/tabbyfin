//! Headless saved-session restore and offline-reconnect harness.
//!
//! This is not a production restore screen or controller. Enter injects one error into the shared
//! classification policy and R requests backoff steps; S starts the real core restore task on the
//! existing core runtime, with Rune's setup waker and poll hook delivering its result. Credential
//! loading/deletion, offline downloads, reconnect timers, and navigation stay with the shell.
//! Enter/R/S are fixture inputs, not proposed production bindings.

use jellyfin::{Client, ClientInfo, Error};
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, Waker, col, text};
use tabbyfin_core::runtime::Task;
use tabbyfin_core::session::{ReconnectBackoff, RestoreFailure, Session, classify_restore_failure, restore_session};

/// Shell-owned fixture input and the running shared restore task.
#[derive(Default)]
pub struct State {
    /// One fixture response: the outer None means no input; the inner None is a missing token.
    pub error: Option<Option<Error>>,
    /// Shell-supplied address and token for the real async restore fixture.
    pub url: String,
    pub token: String,
    wake: Option<Waker>,
    task: Option<Task<Result<Session, Error>>>,
    session: Option<Session>,
    backoff: ReconnectBackoff,
    action: Option<String>,
}

impl State {
    fn failure_action(failure: &RestoreFailure) -> String {
        match failure {
            RestoreFailure::MissingToken => "missing-token".to_owned(),
            RestoreFailure::Expired(_) => "expired".to_owned(),
            RestoreFailure::Unreachable(_) => "unreachable".to_owned(),
            RestoreFailure::Failed(error) => format!("failed-{}", error.code),
        }
    }

    /// Projects one core restore classification without changing credentials or opening a screen.
    fn classify(&mut self) {
        let error = self.error.take().expect("the fixture supplies one restore error");
        let failure = classify_restore_failure(error.as_ref());
        self.action = Some(Self::failure_action(&failure));
    }

    /// Starts the real shared restore request with the shell-supplied token.
    fn start_restore(&mut self) {
        self.task = None;
        self.session = None;
        self.action = Some("restoring".to_owned());
        let client = Client::new(
            &self.url,
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "rune-restore-test".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .expect("the fixture URL parses")
        .with_token(self.token.clone());
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some(Task::spawn(
            move || wake(),
            async move { restore_session(client).await },
        ));
    }

    /// Advances core's backoff without starting a task or setting a timer.
    fn retry(&mut self) {
        self.action = Some(format!("retry-{}", self.backoff.failed().as_secs()));
    }
}

fn setup(state: &mut State, wake: Waker) {
    state.wake = Some(wake);
}

/// Delivers a completed core restore through Rune's ordinary poll hook.
fn poll(state: &mut State, _: f64, _: &mut Tx) -> bool {
    let Some(result) = state.task.as_mut().and_then(Task::poll) else {
        return false;
    };
    state.task = None;
    match result {
        Ok(session) => {
            state.action = Some("online".to_owned());
            state.session = Some(session);
        }
        Err(error) => {
            let failure = classify_restore_failure(Some(&error));
            state.action = Some(State::failure_action(&failure));
        }
    }
    true
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let wait = state.backoff.wait().as_secs();
    let mut page = col().child(text(format!("wait-{wait}")).key(format!("wait-{wait}")));
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    if let Some(session) = &state.session {
        let saved = session.saved_server();
        let user = format!("user-{}", saved.username);
        let account = format!("account-{}", saved.credential_account());
        page = page
            .child(text(user.as_str()).key(user))
            .child(text(account.as_str()).key(account));
    }
    page
}

/// Enter/R/S are only fixture input mappings around the shared restore policies.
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
        Key::Text(text) if text == "s" => {
            state.start_restore();
            true
        }
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        setup: Some(setup),
        poll: Some(poll),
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
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use jellyfin::Error;
    use rune::{Env, Mods};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const AUTH: &str = include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json");
    const PUBLIC_INFO: &str = include_str!("../../jellyfin/tests/fixtures/12.2/public_info.json");
    const USER_ID: &str = "404bcc4911024851afa0bb88dc53cdf8";
    const SERVER_ID: &str = "a93d3c61bce64f4d8e8456ddf14de713";

    fn runtime() -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(State::default())
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn async_runtime() -> (rune::Runtime<State>, Arc<AtomicUsize>) {
        let mut rt = runtime();
        assert!(rt.state.wake.is_some(), "Rune setup supplies the task waker");
        let wakes = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&wakes);
        let waker: Waker = Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        rt.state.wake = Some(waker.clone());
        rt.set_live_waker(waker);
        (rt, wakes)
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

    fn configure(rt: &mut rune::Runtime<State>, url: String, token: &str) {
        rt.update(|state, _| {
            state.url = url;
            state.token = token.to_owned();
        });
    }

    fn step_until(rt: &mut rune::Runtime<State>, done: impl Fn(&rune::Runtime<State>) -> bool) {
        let started = Instant::now();
        loop {
            rt.step_headless(0.01);
            if done(rt) {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "timed out with elements {:?}",
                keys(rt, "")
            );
            std::thread::sleep(Duration::from_millis(5));
        }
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

    #[tokio::test]
    async fn s_runs_core_restore_and_projects_the_session() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(200).set_body_string(PUBLIC_INFO))
            .expect(1)
            .mount(&server)
            .await;
        let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the auth fixture is JSON");
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
            .expect(1)
            .mount(&server)
            .await;
        let (mut rt, wakes) = async_runtime();
        configure(&mut rt, server.uri(), "saved-token");

        press(&mut rt, Key::Text("s".to_owned()));
        step_until(&mut rt, |rt| {
            keys(rt, "action-").iter().any(|key| key == "action-online")
        });

        assert_eq!(keys(&rt, "action-"), ["action-online"]);
        assert_eq!(keys(&rt, "user-"), ["user-dev"]);
        assert_eq!(keys(&rt, "account-"), [format!("account-{SERVER_ID}/{USER_ID}")]);
        let session = rt.state.session.as_ref().expect("the restored session reaches Rune");
        assert_eq!(session.client.token(), Some("saved-token"));
        assert_eq!(session.user.name, "dev");
        assert_eq!(session.server.id.as_deref(), Some(SERVER_ID));
        assert!(wakes.load(Ordering::SeqCst) > 0, "the core task wakes Rune");
        let requests = server.received_requests().await.expect("the requests were recorded");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        assert_eq!(requests[1].url.path(), "/Users/Me");
        for request in &requests {
            let authorization = request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .expect("the saved token authenticates restore");
            assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        }
        assert!(!keys(&rt, "").iter().any(|key| key.contains("saved-token")));
        server.verify().await;
    }

    #[tokio::test]
    async fn rejected_token_projects_expiry_without_secrets() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(200).set_body_string(PUBLIC_INFO))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(401).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;
        let (mut rt, _) = async_runtime();
        configure(&mut rt, server.uri(), "expired-token");

        press(&mut rt, Key::Text("s".to_owned()));
        step_until(&mut rt, |rt| {
            keys(rt, "action-").iter().any(|key| key == "action-expired")
        });

        assert_eq!(keys(&rt, "action-"), ["action-expired"]);
        assert!(rt.state.session.is_none());
        assert!(keys(&rt, "account-").is_empty());
        assert!(
            !keys(&rt, "")
                .iter()
                .any(|key| key.contains("expired-token") || key.contains("secret response body"))
        );
        assert_eq!(
            server
                .received_requests()
                .await
                .expect("the requests were recorded")
                .len(),
            2
        );
        server.verify().await;
    }
}
