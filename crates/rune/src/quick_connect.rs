//! Headless Quick Connect sign-in and device-authorization harness.
//!
//! This is not a production sign-in screen, device dialog, or controller. Enter/A/E/N inject
//! fixture responses into the shared classification and normalization policies. Q starts the real
//! core Quick Connect sign-in future on the existing core runtime; Rune's setup waker and poll hook
//! deliver its code-only progress and final session or structured error. Credential storage,
//! localization, navigation, and production text editing stay with the shell. Enter/A/E/N/Q are
//! fixture inputs, not proposed production bindings.

use std::sync::{Arc, Mutex};

use jellyfin::models::{PublicSystemInfo, QuickConnectResult};
use jellyfin::{Client, ClientInfo, Error};
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, Waker, col, text};
use tabbyfin_core::CoreError;
use tabbyfin_core::quick_connect::{
    self, QuickConnectAuthorizationStep, QuickConnectEnabled, QuickConnectPoll, QuickConnectProgress,
};
use tabbyfin_core::runtime::Task;
use tabbyfin_core::session::Session;

/// Shell-owned responses and input around the shared Quick Connect policies.
#[derive(Default)]
pub struct State {
    pub response: Option<Result<QuickConnectResult, Error>>,
    pub authorization: Option<Result<(), Error>>,
    pub enabled: Option<Result<bool, Error>>,
    pub typed: String,
    /// Shell-supplied address and public identity for the real async sign-in fixture.
    pub url: String,
    pub server: Option<PublicSystemInfo>,
    wake: Option<Waker>,
    task: Option<Task<(u64, Result<Session, CoreError>)>>,
    generation: u64,
    progress: Arc<Mutex<Vec<(u64, QuickConnectProgress)>>>,
    session: Option<Session>,
    code: Option<String>,
    action: Option<String>,
    action_history: Vec<String>,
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

    /// Starts the real shared Quick Connect flow with shell-supplied server identity.
    fn start_sign_in(&mut self) {
        self.task = None;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.session = None;
        self.code = None;
        self.action = Some("signing-in".to_owned());
        self.action_history.push("signing-in".to_owned());
        let client = Client::new(
            &self.url,
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "rune-quick-connect-test".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .expect("the fixture URL parses");
        let server = self.server.clone().expect("the fixture supplies public info");
        let progress = Arc::clone(&self.progress);
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        let reported = wake.clone();
        self.task = Some(Task::spawn(move || wake(), async move {
            let result = quick_connect::sign_in(client, server, move |event| {
                progress
                    .lock()
                    .expect("the progress log is not poisoned")
                    .push((generation, event));
                reported();
            })
            .await;
            (generation, result)
        }));
    }
}

fn setup(state: &mut State, wake: Waker) {
    state.wake = Some(wake);
}

/// Delivers code-only progress and the final core result through Rune's ordinary poll hook.
fn poll(state: &mut State, _: f64, _: &mut Tx) -> bool {
    let current_generation = state.generation;
    // Poll the task first, but commit its result after draining progress. If the final result is
    // ready, every callback from that future has already run, so this preserves code-before-result
    // ordering even when the callback and the poll race on different threads.
    let final_result = state.task.as_mut().and_then(Task::poll);
    if let Some((generation, _)) = &final_result
        && *generation != current_generation
    {
        state.task = None;
        return false;
    }
    let events = {
        let mut progress = state.progress.lock().expect("the progress log is not poisoned");
        std::mem::take(&mut *progress)
    };
    let mut changed = false;
    for (generation, event) in events {
        if generation != current_generation || state.task.is_none() {
            continue;
        }
        match event {
            QuickConnectProgress::Code(code) => {
                state.code = Some(code.clone());
                let action = format!("code-{code}");
                state.action = Some(action.clone());
                state.action_history.push(action);
                changed = true;
            }
        }
    }
    if let Some((generation, result)) = final_result {
        if generation != current_generation {
            state.task = None;
            return changed;
        }
        state.task = None;
        state.code = None;
        state.session = None;
        let action = match result {
            Ok(session) => {
                state.session = Some(session);
                "signed-in".to_owned()
            }
            Err(error) => format!("failed-{}", error.code),
        };
        state.action = Some(action.clone());
        state.action_history.push(action);
        changed = true;
    }
    changed
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    if let Some(code) = &state.code {
        page = page.child(text(code.as_str()).key(format!("code-{code}")));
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

/// Enter/A/E/N/Q are only fixture input mappings around the shared Quick Connect policies.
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
        Key::Text(text) if text == "q" => {
            state.start_sign_in();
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
            "Tabbyfin Rune Quick Connect harness",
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
    use jellyfin::models::{PublicSystemInfo, QuickConnectResult};
    use rune::{Env, Mods};
    use wiremock::matchers::{body_partial_json, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const AUTH: &str = include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json");
    const TOKEN: &str = "00000000000000000000000000000000";
    const USER_ID: &str = "404bcc4911024851afa0bb88dc53cdf8";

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

    fn server_info(id: &str) -> PublicSystemInfo {
        PublicSystemInfo {
            id: Some(id.into()),
            server_name: Some(format!("test-{id}")),
            version: Some("12.2.0".into()),
            product_name: None,
            local_address: None,
            startup_wizard_completed: Some(true),
        }
    }

    fn configure(rt: &mut rune::Runtime<State>, url: String, server_id: &str) {
        rt.update(|state, _| {
            state.url = url;
            state.server = Some(server_info(server_id));
        });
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

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    fn actions(rt: &rune::Runtime<State>) -> Vec<String> {
        keys(rt, "action-")
    }

    fn step_until(rt: &mut rune::Runtime<State>, done: impl Fn(&rune::Runtime<State>) -> bool) {
        let started = Instant::now();
        loop {
            rt.step_headless(0.01);
            if done(rt) {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(8),
                "timed out with elements {:?}",
                keys(rt, "")
            );
            std::thread::sleep(Duration::from_millis(5));
        }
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

    fn qc_json(authenticated: bool, secret: &str, code: &str) -> serde_json::Value {
        serde_json::json!({
            "Authenticated": authenticated,
            "Secret": secret,
            "Code": code,
        })
    }

    #[tokio::test]
    async fn q_runs_core_sign_in_and_projects_code_then_session() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Enabled"))
            .respond_with(ResponseTemplate::new(200).set_body_json(true))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/QuickConnect/Initiate"))
            .respond_with(ResponseTemplate::new(200).set_body_json(qc_json(false, "secret", "482913")))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Connect"))
            .and(query_param("secret", "secret"))
            .respond_with(ResponseTemplate::new(200).set_body_json(qc_json(true, "secret", "482913")))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateWithQuickConnect"))
            .and(body_partial_json(serde_json::json!({"Secret": "secret"})))
            .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
            .expect(1)
            .mount(&server)
            .await;
        let (mut rt, wakes) = async_runtime();
        configure(&mut rt, server.uri(), "server");
        let started = Instant::now();

        press(&mut rt, Key::Text("q".to_owned()));
        step_until(&mut rt, |rt| !keys(rt, "code-").is_empty());
        assert_eq!(keys(&rt, "code-"), ["code-482913"]);
        assert_eq!(actions(&rt), ["action-code-482913"]);
        assert!(rt.state.session.is_none(), "the code precedes authentication");
        assert!(wakes.load(Ordering::SeqCst) > 0, "code progress wakes Rune");
        assert!(!keys(&rt, "").iter().any(|key| key.contains("secret")));

        step_until(&mut rt, |rt| actions(rt).iter().any(|key| key == "action-signed-in"));
        assert!(started.elapsed() >= tabbyfin_core::quick_connect::QUICK_CONNECT_POLL);
        assert_eq!(actions(&rt), ["action-signed-in"]);
        assert!(keys(&rt, "code-").is_empty(), "the transient code clears on completion");
        assert_eq!(keys(&rt, "user-"), ["user-dev"]);
        assert_eq!(keys(&rt, "account-"), [format!("account-server/{USER_ID}")]);
        let session = rt.state.session.as_ref().expect("the core session reaches Rune");
        assert_eq!(session.client.token(), Some(TOKEN));
        assert_eq!(session.user.name, "dev");
        assert_eq!(session.server.id.as_deref(), Some("server"));
        assert!(
            !keys(&rt, "")
                .iter()
                .any(|key| key.contains("secret") || key.contains(TOKEN)),
            "the polling secret and access token never enter the element tree"
        );
        let requests = server.received_requests().await.expect("requests are recorded");
        let paths: Vec<&str> = requests.iter().map(|request| request.url.path()).collect();
        assert_eq!(
            paths,
            [
                "/QuickConnect/Enabled",
                "/QuickConnect/Initiate",
                "/QuickConnect/Connect",
                "/Users/AuthenticateWithQuickConnect",
            ]
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn q_projects_disabled_service_without_a_code() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Enabled"))
            .respond_with(ResponseTemplate::new(200).set_body_json(false))
            .expect(1)
            .mount(&server)
            .await;
        let (mut rt, _) = async_runtime();
        configure(&mut rt, server.uri(), "server");

        press(&mut rt, Key::Text("q".to_owned()));
        step_until(&mut rt, |rt| {
            actions(rt).iter().any(|key| key == "action-failed-quick-connect-off")
        });

        assert_eq!(actions(&rt), ["action-failed-quick-connect-off"]);
        assert!(rt.state.session.is_none());
        assert!(keys(&rt, "code-").is_empty());
        assert_eq!(
            server.received_requests().await.expect("requests are recorded").len(),
            1
        );
        assert!(!keys(&rt, "").iter().any(|key| key.contains("secret")));
        server.verify().await;
    }

    #[tokio::test]
    async fn q_discards_queued_code_from_a_replaced_sign_in() {
        let first = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Enabled"))
            .respond_with(ResponseTemplate::new(200).set_body_json(true))
            .expect(1)
            .mount(&first)
            .await;
        Mock::given(method("POST"))
            .and(path("/QuickConnect/Initiate"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(qc_json(false, "first-secret", "first-code"))
                    .set_delay(Duration::from_millis(100)),
            )
            .expect(1)
            .mount(&first)
            .await;
        let second = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Enabled"))
            .respond_with(ResponseTemplate::new(200).set_body_json(false))
            .expect(1)
            .mount(&second)
            .await;
        let (mut rt, _) = async_runtime();
        configure(&mut rt, first.uri(), "first-server");

        // Start without a frame so the first code is queued but cannot be committed yet.
        rt.update(|state, _| state.start_sign_in());
        let started = Instant::now();
        loop {
            let queued = rt
                .state
                .progress
                .lock()
                .expect("the progress log is not poisoned")
                .len();
            if queued > 0 {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "the first code is queued");
            std::thread::sleep(Duration::from_millis(5));
        }
        {
            let queued = rt.state.progress.lock().expect("the progress log is not poisoned");
            assert_eq!(queued.len(), 1);
            assert_eq!(queued[0].0, 1);
            assert!(matches!(&queued[0].1, QuickConnectProgress::Code(code) if code == "first-code"));
        }

        configure(&mut rt, second.uri(), "second-server");
        rt.update(|state, _| state.start_sign_in());
        step_until(&mut rt, |rt| {
            actions(rt).iter().any(|key| key == "action-failed-quick-connect-off")
        });

        assert_eq!(actions(&rt), ["action-failed-quick-connect-off"]);
        assert!(rt.state.session.is_none());
        assert!(keys(&rt, "code-").is_empty());
        assert!(
            !rt.state.action_history.iter().any(|action| action == "code-first-code"),
            "a replaced sign-in's queued code is not committed: {:?}",
            rt.state.action_history
        );
        assert!(!keys(&rt, "").iter().any(|key| key.contains("first-secret")));
        first.verify().await;
        second.verify().await;
    }
}
