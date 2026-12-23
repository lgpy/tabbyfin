//! Headless Rune integration for real asynchronous session core tasks.
//!
//! This is not a production sign-in screen or controller. Enter starts the shared core sign-in
//! future and L revokes the current fixture session; both run on the existing core runtime, with
//! Rune's setup waker and poll hook delivering their results. Local session removal is best-effort
//! when revocation fails. Credential storage, localization, navigation, and production text editing
//! stay with the shell. Enter/L are fixture inputs, not proposed production bindings.

use jellyfin::models::PublicSystemInfo;
use jellyfin::{Client, ClientInfo};
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, Waker, col, text};
use tabbyfin_core::CoreError;
use tabbyfin_core::runtime::Task;
use tabbyfin_core::session::{Session, revoke_session, sign_in_with_password};

/// One completed core operation delivered to the shell poll.
enum Outcome {
    SignIn(Result<Box<Session>, CoreError>),
    Revoke(Result<(), CoreError>),
}

/// Shell-owned form input and the running core task.
#[derive(Default)]
pub struct State {
    pub url: String,
    pub username: String,
    pub password: String,
    pub server: Option<PublicSystemInfo>,
    wake: Option<Waker>,
    task: Option<Task<Outcome>>,
    session: Option<Session>,
    action: Option<String>,
}

impl State {
    /// Replaces any in-flight attempt, aborting it before starting the shared core request.
    fn start_sign_in(&mut self) {
        self.task = None;
        self.session = None;
        self.action = Some("signing-in".to_owned());
        let client = Client::new(
            &self.url,
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "rune-sign-in-test".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .expect("the fixture URL parses");
        let server = self.server.clone().expect("the fixture supplies public info");
        let username = self.username.clone();
        let password = self.password.clone();
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some(Task::spawn(move || wake(), async move {
            Outcome::SignIn(
                sign_in_with_password(client, username, password, server)
                    .await
                    .map(Box::new),
            )
        }));
    }

    /// Clears the fixture's local session and revokes its token, as the shell's best-effort
    /// sign-out does even when the server request fails.
    fn start_revoke(&mut self) -> bool {
        self.task = None;
        let Some(client) = self.session.take().map(|session| session.client) else {
            return false;
        };
        self.action = Some("revoking".to_owned());
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some(Task::spawn(move || wake(), async move {
            Outcome::Revoke(revoke_session(client).await)
        }));
        true
    }
}

fn setup(state: &mut State, wake: Waker) {
    state.wake = Some(wake);
}

/// Delivers a completed core result through Rune's ordinary poll hook.
fn poll(state: &mut State, _: f64, _: &mut Tx) -> bool {
    let Some(result) = state.task.as_mut().and_then(Task::poll) else {
        return false;
    };
    state.task = None;
    match result {
        Outcome::SignIn(Ok(session)) => {
            state.action = Some("signed-in".to_owned());
            state.session = Some(*session);
        }
        Outcome::SignIn(Err(error)) => state.action = Some(format!("error-{}", error.code)),
        Outcome::Revoke(result) => {
            state.session = None;
            state.action = Some(match result {
                Ok(()) => "revoked".to_owned(),
                Err(error) => format!("revoked-with-error-{}", error.code),
            });
        }
    }
    true
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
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

/// Enter/L are only the fixture's sign-in/revocation input mappings.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Enter => {
            state.start_sign_in();
            true
        }
        Key::Text(text) if text == "l" => state.start_revoke(),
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
            "Tabbyfin Rune password sign-in harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    use jellyfin::models::PublicSystemInfo;
    use rune::{Env, Mods};
    use wiremock::matchers::{body_partial_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const AUTH: &str = include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json");
    const TOKEN: &str = "00000000000000000000000000000000";
    const USER_ID: &str = "404bcc4911024851afa0bb88dc53cdf8";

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

    fn runtime() -> (rune::Runtime<State>, Arc<AtomicUsize>, mpsc::Receiver<()>) {
        let mut rt = spec()
            .with_state(State::default())
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        assert!(rt.state.wake.is_some(), "Rune setup supplies the task waker");

        let wakes = Arc::new(AtomicUsize::new(0));
        let (sender, receiver) = mpsc::channel();
        let counted = Arc::clone(&wakes);
        let waker: Waker = Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            let _ = sender.send(());
        });
        rt.state.wake = Some(waker.clone());
        rt.set_live_waker(waker);
        (rt, wakes, receiver)
    }

    fn configure(rt: &mut rune::Runtime<State>, url: String, server_id: &str) {
        rt.update(|state, _| {
            state.url = url;
            state.username = "dev".to_owned();
            state.password = "secret-password".to_owned();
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

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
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

    fn sign_in(rt: &mut rune::Runtime<State>) {
        press(rt, Key::Enter);
        step_until(rt, |rt| keys(rt, "action-").iter().any(|key| key == "action-signed-in"));
    }

    #[tokio::test]
    async fn enter_runs_core_sign_in_and_projects_the_session() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .and(body_partial_json(serde_json::json!({
                "Username": "dev",
                "Pw": "secret-password"
            })))
            .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
            .expect(1)
            .mount(&server)
            .await;
        let (mut rt, wakes, woke) = runtime();
        configure(&mut rt, server.uri(), "server");

        press(&mut rt, Key::Enter);
        step_until(&mut rt, |rt| {
            keys(rt, "action-").iter().any(|key| key == "action-signed-in")
        });

        assert_eq!(keys(&rt, "action-"), ["action-signed-in"]);
        assert_eq!(keys(&rt, "user-"), ["user-dev"]);
        assert_eq!(keys(&rt, "account-"), [format!("account-server/{USER_ID}")]);
        let session = rt.state.session.as_ref().expect("the core session reaches Rune state");
        assert_eq!(session.client.token(), Some(TOKEN));
        assert_eq!(session.server.id.as_deref(), Some("server"));
        assert!(wakes.load(Ordering::SeqCst) > 0, "the core task wakes Rune");
        woke.recv_timeout(Duration::from_secs(1))
            .expect("the wake callback runs");
        assert!(
            !keys(&rt, "")
                .iter()
                .any(|key| key.contains("secret-password") || key.contains(TOKEN)),
            "credentials never enter the element tree"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn wrong_password_projects_the_core_error_without_secrets() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(401).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;
        let (mut rt, _, _) = runtime();
        configure(&mut rt, server.uri(), "server");

        press(&mut rt, Key::Enter);
        step_until(&mut rt, |rt| {
            keys(rt, "action-")
                .iter()
                .any(|key| key == "action-error-wrong-credentials")
        });

        assert_eq!(keys(&rt, "action-"), ["action-error-wrong-credentials"]);
        assert!(rt.state.session.is_none());
        assert!(keys(&rt, "account-").is_empty());
        assert!(
            !keys(&rt, "")
                .iter()
                .any(|key| key.contains("secret-password") || key.contains("secret response body")),
            "the password and response body stay out of the elements"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn replacing_an_in_flight_sign_in_discards_the_late_session() {
        let first = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(AUTH)
                    .set_delay(Duration::from_millis(200)),
            )
            .expect(1)
            .mount(&first)
            .await;
        let second = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
            .expect(1)
            .mount(&second)
            .await;
        let (mut rt, _, _) = runtime();
        configure(&mut rt, first.uri(), "server-a");
        press(&mut rt, Key::Enter);

        let started = Instant::now();
        while first
            .received_requests()
            .await
            .expect("request recording is enabled")
            .is_empty()
        {
            assert!(started.elapsed() < Duration::from_secs(5), "the first request starts");
            rt.step_headless(0.01);
            std::thread::sleep(Duration::from_millis(5));
        }
        configure(&mut rt, second.uri(), "server-b");
        press(&mut rt, Key::Enter);
        step_until(&mut rt, |rt| {
            keys(rt, "account-")
                .iter()
                .any(|key| key.starts_with("account-server-b/"))
        });

        std::thread::sleep(Duration::from_millis(250));
        for _ in 0..5 {
            rt.step_headless(0.01);
        }
        assert_eq!(keys(&rt, "action-"), ["action-signed-in"]);
        assert_eq!(keys(&rt, "account-"), [format!("account-server-b/{USER_ID}")]);
        assert_eq!(
            rt.state
                .session
                .as_ref()
                .and_then(|session| session.server.id.as_deref()),
            Some("server-b"),
            "the late first response cannot replace the newer session"
        );
        first.verify().await;
        second.verify().await;
    }

    #[tokio::test]
    async fn l_revokes_the_signed_in_session() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/Sessions/Logout"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        let (mut rt, _, _) = runtime();
        configure(&mut rt, server.uri(), "server");
        sign_in(&mut rt);

        press(&mut rt, Key::Text("l".to_owned()));
        step_until(&mut rt, |rt| {
            keys(rt, "action-").iter().any(|key| key == "action-revoked")
        });

        assert_eq!(keys(&rt, "action-"), ["action-revoked"]);
        assert!(rt.state.session.is_none());
        assert!(keys(&rt, "user-").is_empty());
        assert!(keys(&rt, "account-").is_empty());
        let requests = server.received_requests().await.expect("the requests were recorded");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].url.path(), "/Users/AuthenticateByName");
        assert_eq!(requests[1].url.path(), "/Sessions/Logout");
        assert!(requests[1].body.is_empty());
        let authorization = requests[1]
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .expect("the session token authenticates logout");
        assert!(authorization.contains(&format!(r#"Token="{TOKEN}""#)));
        assert!(
            !keys(&rt, "")
                .iter()
                .any(|key| key.contains("secret-password") || key.contains(TOKEN))
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn failed_revocation_still_clears_the_local_session_without_secrets() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/Sessions/Logout"))
            .respond_with(ResponseTemplate::new(500).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;
        let (mut rt, _, _) = runtime();
        configure(&mut rt, server.uri(), "server");
        sign_in(&mut rt);

        press(&mut rt, Key::Text("l".to_owned()));
        step_until(&mut rt, |rt| {
            keys(rt, "action-")
                .iter()
                .any(|key| key == "action-revoked-with-error-status")
        });

        assert_eq!(keys(&rt, "action-"), ["action-revoked-with-error-status"]);
        assert!(rt.state.session.is_none(), "local sign-out is best-effort");
        assert!(keys(&rt, "user-").is_empty());
        assert!(keys(&rt, "account-").is_empty());
        assert!(
            !keys(&rt, "").iter().any(|key| key.contains("secret-password")
                || key.contains(TOKEN)
                || key.contains("secret response body"))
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
