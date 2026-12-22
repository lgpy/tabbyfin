//! The sign-in screens, driven through real Rune elements: a server-address field with Connect,
//! then the probed server's username + password form (a real `text_input` and a real
//! `secret_input` now that the pin enables `text-edit`), then a minimal signed-in confirmation.
//! Every label and error renders through the shared `tr!`, so this shell shows the same
//! translations as the egui app.
//!
//! The flows call the UI-independent core directly: `server_probe::candidates`/`probe` for the
//! address, `session::sign_in_with_password` for the form, `persist_sign_in` on success, and the
//! launch path `Config::load` → saved account → token load → `restore_session` with
//! `classify_restore_failure`, so a sign-in the egui app made is recognized here.
//!
//! Deliberately NOT here (each is a later slice): browsing, playback, settings, an account
//! picker, Quick Connect, offline reconnect UI, and startup-progress rendering. Rollback is
//! deleting this crate; the egui app is untouched.

use std::sync::Arc;

use jellyfin::models::PublicSystemInfo;
use jellyfin::{Client, Error};
use rune::edit::SecretInput;
use rune::{AppSpec, Cx, El, TextEdit, TextStyle, Tx, Waker, col, el, secret_input, text, text_input};
use tabbyfin_core::CoreError;
use tabbyfin_core::config::{Config, SavedServer};
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::runtime::Task;
use tabbyfin_core::server_probe;
use tabbyfin_core::session::{
    RestoreFailure, Session, classify_restore_failure, persist_sign_in, restore_session, sign_in_with_password,
};
use tabbyfin_i18n::tr;

use crate::credentials::KeyringFileStore;
use crate::session::{client_info, describe_core_error};

/// Which screen the shell shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The server address field and Connect.
    Address,
    /// The probed server's username + password form.
    SignIn,
    /// The signed-in confirmation; browsing does not exist yet.
    SignedIn,
}

/// One completed core operation delivered to the shell's poll.
enum Outcome {
    Probe(Result<(Client, PublicSystemInfo), CoreError>),
    SignIn(Result<Box<Session>, CoreError>),
    /// `Err(None)` is a missing token, as the egui app's restore reports it.
    Restore(Result<Box<Session>, Option<Error>>),
}

/// The shell's state: the launch config, the platform credential store, the form models, and
/// the running core task.
pub struct State {
    /// The config loaded at launch: the device id and the account to restore.
    config: Config,
    /// The platform credential store, sharing the egui app's on-disk state.
    credentials: Credentials,
    screen: Screen,
    address: TextEdit,
    username: TextEdit,
    password: SecretInput,
    /// The probed server and its client, parked behind the sign-in form.
    server: Option<PublicSystemInfo>,
    client: Option<Client>,
    /// The failure to render, through the shared message ids.
    error: Option<CoreError>,
    wake: Option<Waker>,
    task: Option<Task<Outcome>>,
    /// The signed-in session the confirmation shows.
    session: Option<Session>,
    /// The saved account a launch restore is trying, for the expired-token policy and prefill.
    restoring: Option<SavedServer>,
}

impl State {
    /// The launch state: the loaded config and the platform credential store.
    pub fn new(config: Config, credentials: Credentials) -> Self {
        Self {
            config,
            credentials,
            screen: Screen::Address,
            address: TextEdit::default(),
            username: TextEdit::default(),
            password: SecretInput::empty().single_line(),
            server: None,
            client: None,
            error: None,
            wake: None,
            task: None,
            session: None,
            restoring: None,
        }
    }

    /// Connect: probe the address's candidates on the core runtime. Startup-progress rendering
    /// is deliberately not wired yet; the probe's retry policy still runs inside core.
    fn connect(&mut self) {
        self.task = None;
        self.error = None;
        self.server = None;
        self.client = None;
        let input = self.address.text.trim().to_owned();
        if input.is_empty() {
            self.error = Some(CoreError::new("address-required", "login-address-required"));
            return;
        }
        let candidates = server_probe::candidates(&input);
        let info = client_info(&self.config.device_id);
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some(Task::spawn(move || wake(), async move {
            Outcome::Probe(server_probe::probe(candidates, info, |_| {}).await)
        }));
    }

    /// Sign in: exchange the username and password for a session on the probed server. The
    /// password is exposed only here, at submit, and never kept in the element tree.
    fn sign_in(&mut self) {
        self.task = None;
        self.error = None;
        let username = self.username.text.trim().to_owned();
        if username.is_empty() {
            self.error = Some(CoreError::new("username-required", "login-username-required"));
            return;
        }
        let (Some(client), Some(server)) = (self.client.clone(), self.server.clone()) else {
            return;
        };
        let password = self.password.expose_secret(str::to_owned);
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some(Task::spawn(move || wake(), async move {
            Outcome::SignIn(
                sign_in_with_password(client, username, password, server)
                    .await
                    .map(Box::new),
            )
        }));
    }

    /// The launch path: a saved account from the last sign-in — whichever shell made it — is
    /// restored with its stored token, so an existing egui sign-in is recognized. Credential
    /// loading blocks its caller, so it runs on a blocking thread, as the egui app's restore
    /// does.
    fn begin_restore(&mut self) {
        let Some(saved) = self.config.server.clone() else {
            return;
        };
        self.restoring = Some(saved.clone());
        let account = saved.credential_account();
        let credentials = self.credentials.clone();
        let info = client_info(&self.config.device_id);
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some(Task::spawn(move || wake(), async move {
            let token = tokio::task::spawn_blocking(move || credentials.load(&account))
                .await
                .ok()
                .flatten();
            let Some(token) = token else {
                return Outcome::Restore(Err(None));
            };
            let client = match Client::new(&saved.url, info) {
                Ok(client) => client.with_token(token),
                Err(error) => return Outcome::Restore(Err(Some(error))),
            };
            Outcome::Restore(restore_session(client).await.map(Box::new).map_err(Some))
        }));
    }
}

/// The production launch state: the loaded config and the OS credential store. Runs when the
/// app launches, after `run` set the platform capabilities.
fn production() -> State {
    State::new(Config::load(), Credentials::new(Arc::new(KeyringFileStore::system())))
}

fn setup(state: &mut State, wake: Waker) {
    state.wake = Some(wake);
    state.begin_restore();
}

/// Delivers a completed core result through Rune's ordinary poll hook.
fn poll(state: &mut State, _: f64, _: &mut Tx) -> bool {
    let Some(outcome) = state.task.as_mut().and_then(Task::poll) else {
        return false;
    };
    state.task = None;
    match outcome {
        Outcome::Probe(Ok((client, server))) => {
            state.client = Some(client);
            state.server = Some(server);
            state.screen = Screen::SignIn;
        }
        Outcome::Probe(Err(error)) => state.error = Some(error),
        Outcome::SignIn(Ok(session)) => {
            // Persist through the shared on-disk state: the token to the credential store under
            // the same service and account key the egui app uses, the account to accounts.toml.
            persist_sign_in(&session, &state.credentials);
            state.session = Some(*session);
            state.screen = Screen::SignedIn;
            state.password.clear();
        }
        Outcome::SignIn(Err(error)) => state.error = Some(error),
        Outcome::Restore(Ok(session)) => {
            state.session = Some(*session);
            state.screen = Screen::SignedIn;
            state.restoring = None;
        }
        Outcome::Restore(Err(error)) => {
            let failure = classify_restore_failure(error.as_ref());
            if let RestoreFailure::Expired(_) = &failure
                && let Some(saved) = &state.restoring
            {
                // Core's token policy: a rejected token is removed. The saved account record
                // stays, as the egui app's launch keeps it for the other shell.
                state.credentials.delete_ordered(saved.credential_account());
            }
            state.error = failure.core_error().cloned();
            state.screen = Screen::Address;
            // Pre-fill the saved server and username, as the egui app's launch does.
            if let Some(saved) = state.restoring.take() {
                state.address = TextEdit::new(saved.url);
                state.username = TextEdit::new(saved.username);
            }
        }
    }
    true
}

/// A push button: a keyed element whose press runs the screen action.
fn button(label: String, key: &'static str, action: fn(&mut State)) -> El {
    el().key(key)
        .padding(8.0)
        .on_press(move |state: &mut State| action(state))
        .child(text(label))
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col().padding(24.0).gap(12.0).w_full();
    match state.screen {
        Screen::Address => {
            page = page
                .child(text(tr!("login-server-address")).key("label-address"))
                .child(
                    text_input(&state.address, TextStyle::new(14.0, 400.0))
                        .key("address")
                        .single_line()
                        .w_full()
                        .on_edit(|state: &mut State| &mut state.address),
                )
                .child(button(tr!("login-connect"), "connect", State::connect));
        }
        Screen::SignIn => {
            let mut form = col().gap(12.0).w_full();
            if let (Some(server), Some(client)) = (&state.server, &state.client) {
                let version = server
                    .server_version()
                    .map(|version| version.to_string())
                    .unwrap_or_default();
                let host = server_probe::server_host(client.base_url());
                form = form.child(text(tr!("login-server-line", version = version, host = host)).key("server-line"));
            }
            page = page
                .child(form)
                .child(text(tr!("login-username")).key("label-username"))
                .child(
                    text_input(&state.username, TextStyle::new(14.0, 400.0))
                        .key("username")
                        .single_line()
                        .w_full()
                        .on_edit(|state: &mut State| &mut state.username),
                )
                .child(text(tr!("login-password")).key("label-password"))
                .child(
                    secret_input(&state.password, TextStyle::new(14.0, 400.0))
                        .key("password")
                        .w_full()
                        .on_secret_edit(|state: &mut State| &mut state.password),
                )
                .child(button(tr!("login-sign-in"), "sign-in", State::sign_in));
        }
        Screen::SignedIn => {
            if let Some(session) = &state.session {
                let saved = session.saved_server();
                let name = saved.username.clone();
                let server = saved.server_name.clone().unwrap_or_else(|| saved.url.clone());
                page = page.child(text(tr!("shell-account-on", name = name, server = server)).key("account"));
            }
        }
    }
    if let Some(error) = &state.error {
        page = page.child(text(describe_core_error(error)).key("error"));
    }
    page
}

/// The Rune app specification for the sign-in slice.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::new("Tabbyfin", (480.0, 320.0), production, view)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    use rune::{Env, Key, KeyEvent};
    use tabbyfin_core::config::Config;
    use tabbyfin_core::credentials::{Credentials, fallback_path_in, write_private};
    use tabbyfin_i18n::tr;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::credentials::PlatformStore;

    const AUTH: &str = include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json");
    const PUBLIC_INFO: &str = include_str!("../../jellyfin/tests/fixtures/12.2/public_info.json");
    const TOKEN: &str = "00000000000000000000000000000000";
    const SERVER_ID: &str = "a93d3c61bce64f4d8e8456ddf14de713";
    const USER_ID: &str = "404bcc4911024851afa0bb88dc53cdf8";

    fn account() -> String {
        format!("{SERVER_ID}/{USER_ID}")
    }

    /// Serializes tests that point the process-wide config-directory override at a temp dir,
    /// mirroring `tabbyfin-core`'s own config tests. Every screen test holds this guard: the
    /// override is process-wide, and a test that never reads the config must not race one that
    /// does. Tests that persist call `Config::flush_stores()` before the guard drops, so no
    /// background config write outlives its temp directory.
    struct ConfigDir {
        _serial: MutexGuard<'static, ()>,
        dir: PathBuf,
    }

    static CONFIG_DIR: Mutex<()> = Mutex::new(());

    impl ConfigDir {
        fn new(name: &str) -> Self {
            let serial = CONFIG_DIR.lock().unwrap_or_else(|err| err.into_inner());
            let dir = std::env::temp_dir().join(format!("tabbyfin-rune-shell-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a temporary config directory");
            // SAFETY: every test that reads the config holds this guard for as long as the
            // variable is set, and no background thread reads it in between: the credential
            // adapter takes its directory explicitly, and config paths are captured at call
            // time on the thread holding the guard.
            unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
            Self { _serial: serial, dir }
        }
    }

    impl Drop for ConfigDir {
        fn drop(&mut self) {
            // SAFETY: see `new`; the guard is still held here.
            unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// Every call the store would make of the OS, with its service, account and token.
    #[derive(Default)]
    struct RecordingStore {
        calls: Mutex<Vec<(String, String, String, String)>>,
    }

    impl RecordingStore {
        fn calls(&self) -> Vec<(String, String, String, String)> {
            self.calls.lock().expect("the recording is not poisoned").clone()
        }
    }

    impl PlatformStore for RecordingStore {
        fn load(&self, service: &str, account: &str) -> Result<Option<String>, String> {
            self.calls.lock().expect("the recording is not poisoned").push((
                "load".into(),
                service.into(),
                account.into(),
                String::new(),
            ));
            Ok(None)
        }

        fn store(&self, service: &str, account: &str, token: &str) -> Result<(), String> {
            self.calls.lock().expect("the recording is not poisoned").push((
                "store".into(),
                service.into(),
                account.into(),
                token.into(),
            ));
            Ok(())
        }

        fn delete(&self, service: &str, account: &str) -> Result<(), String> {
            self.calls.lock().expect("the recording is not poisoned").push((
                "delete".into(),
                service.into(),
                account.into(),
                String::new(),
            ));
            Ok(())
        }
    }

    /// No OS store answered, as on WSL without a Secret Service daemon: the file fallback covers it.
    struct NoStore;

    impl PlatformStore for NoStore {
        fn load(&self, _: &str, _: &str) -> Result<Option<String>, String> {
            Err("no credential store".into())
        }
        fn store(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Err("no credential store".into())
        }
        fn delete(&self, _: &str, _: &str) -> Result<(), String> {
            Err("no credential store".into())
        }
    }

    fn state(dir: &ConfigDir, store: Arc<dyn PlatformStore>) -> State {
        let config = Config {
            device_id: "test-device".into(),
            ..Config::default()
        };
        let adapter = KeyringFileStore::with_platform(store, dir.dir.clone());
        State::new(config, Credentials::new(Arc::new(adapter)))
    }

    fn runtime(state: State) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(state)
            .headless_runtime((480.0, 320.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn click(rt: &mut rune::Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("the {key} element"));
        rt.pointer_move(x, y);
        rt.step_headless(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.step_headless(1.0 / 60.0);
    }

    fn type_text(rt: &mut rune::Runtime<State>, text: &str) {
        for ch in text.chars() {
            rt.key(KeyEvent::from(Key::Text(ch.to_string())));
            rt.step_headless(0.0);
        }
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
                "timed out waiting for the screen"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// What the element shows, for the rendered-text assertions.
    fn element_text(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.text)
    }

    fn connect(rt: &mut rune::Runtime<State>, uri: &str) {
        click(rt, "address");
        type_text(rt, uri);
        click(rt, "connect");
        step_until(rt, |rt| rt.state.screen == Screen::SignIn);
    }

    async fn mount_probe(server: &MockServer) {
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(200).set_body_string(PUBLIC_INFO))
            .expect(1)
            .mount(server)
            .await;
    }

    /// The launch state over the loaded config and the file-fallback store, as production
    /// builds it: `setup` runs the real launch path (`begin_restore`) on the first frame.
    fn launch_state(dir: &ConfigDir, config: Config) -> State {
        let adapter = KeyringFileStore::with_platform(Arc::new(NoStore), dir.dir.clone());
        State::new(config, Credentials::new(Arc::new(adapter)))
    }

    #[tokio::test]
    async fn connect_probes_the_typed_address_and_opens_the_sign_in_form() {
        let dir = ConfigDir::new("probe");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

        click(&mut rt, "address");
        type_text(&mut rt, &server.uri());
        assert_eq!(
            rt.state.address.text,
            server.uri(),
            "the real field holds the typed address"
        );
        click(&mut rt, "connect");
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignIn);

        // The probe request shape: one public-info GET carrying this shell's client identity.
        let requests = server.received_requests().await.expect("the request was recorded");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "GET");
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        let authorization = requests[0]
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .expect("the identity header");
        assert!(authorization.contains(r#"Client="Tabbyfin""#), "{authorization}");
        assert!(authorization.contains(r#"DeviceId="test-device""#), "{authorization}");
        let version = format!(r#"Version="{}""#, env!("CARGO_PKG_VERSION"));
        assert!(authorization.contains(&version), "{authorization}");
        assert!(
            !authorization.contains("Token="),
            "a probe carries no token: {authorization}"
        );

        // The sign-in form shows the probed server through the shared catalogs.
        let client = rt.state.client.as_ref().expect("the probed client");
        let server_info = rt.state.server.as_ref().expect("the probed server");
        let version = server_info.server_version().expect("a version").to_string();
        let host = server_probe::server_host(client.base_url());
        let expected = tr!("login-server-line", version = version, host = host);
        assert_eq!(element_text(&rt, "server-line").as_deref(), Some(expected.as_str()));
        assert_eq!(
            element_text(&rt, "label-username").as_deref(),
            Some(tr!("login-username").as_str())
        );
        assert_eq!(
            element_text(&rt, "label-password").as_deref(),
            Some(tr!("login-password").as_str())
        );
        assert!(rt.find("sign-in").is_some(), "the sign-in button");
        assert!(rt.find("address").is_none(), "the address form is gone");
        server.verify().await;
    }

    #[tokio::test]
    async fn wrong_password_renders_the_shared_wrong_credentials_message() {
        let dir = ConfigDir::new("wrong-password");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(401).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;
        let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

        connect(&mut rt, &server.uri());
        click(&mut rt, "username");
        type_text(&mut rt, "dev");
        click(&mut rt, "password");
        type_text(&mut rt, "wrong-password");
        let password = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("password"))
            .expect("the password field");
        assert!(password.focused, "clicking the real field focuses it");
        assert_eq!(password.text, None, "a secure field reports no text");
        click(&mut rt, "sign-in");
        step_until(&mut rt, |rt| rt.state.error.is_some());

        // The typed credentials reached the request, and the failure is core's structured error.
        let requests = server.received_requests().await.expect("the requests were recorded");
        let sign_in = requests
            .iter()
            .find(|request| request.url.path() == "/Users/AuthenticateByName")
            .expect("the sign-in request");
        let body: serde_json::Value = serde_json::from_slice(&sign_in.body).expect("the request is JSON");
        assert_eq!(body["Username"], "dev");
        assert_eq!(body["Pw"], "wrong-password");

        let error = rt.state.error.as_ref().expect("the failure");
        assert_eq!(error.code, "wrong-credentials");
        assert_eq!(error.message_id, "login-wrong-credentials");
        assert_eq!(rt.state.screen, Screen::SignIn, "the form stays for another try");
        let expected = tr!("login-wrong-credentials");
        assert_eq!(element_text(&rt, "error").as_deref(), Some(expected.as_str()));
        assert_eq!(
            element_text(&rt, "error").as_deref(),
            Some("Wrong username or password.")
        );

        // Neither the password nor the server's response body enters the element tree.
        for element in rt.elements() {
            let shown = format!("{:?} {:?}", element.key, element.text);
            assert!(!shown.contains("wrong-password"), "the password stays out: {shown}");
            assert!(
                !shown.contains("secret response body"),
                "the response body stays out: {shown}"
            );
        }
        server.verify().await;
    }

    #[tokio::test]
    async fn successful_sign_in_stores_the_token_under_the_shared_service_and_account_key() {
        let dir = ConfigDir::new("sign-in-success");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
            .expect(1)
            .mount(&server)
            .await;
        let recording = Arc::new(RecordingStore::default());
        let mut rt = runtime(state(&dir, recording.clone()));

        connect(&mut rt, &server.uri());
        click(&mut rt, "username");
        type_text(&mut rt, "dev");
        click(&mut rt, "password");
        type_text(&mut rt, "secret-password");
        click(&mut rt, "sign-in");
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);

        // Wait for the queued credential store and the sign-ins file write, both off-thread.
        Config::flush_stores();

        assert_eq!(
            recording.calls(),
            [(
                "store".to_string(),
                "tabbyfin".to_string(),
                account(),
                TOKEN.to_string()
            )],
            "the token lands under the exact service and account key the egui app files under"
        );

        // The account reached accounts.toml in the shared format, without the token.
        let accounts_toml = std::fs::read_to_string(dir.dir.join("accounts.toml")).expect("the sign-ins file");
        assert!(accounts_toml.contains(SERVER_ID), "{accounts_toml}");
        assert!(accounts_toml.contains(USER_ID), "{accounts_toml}");
        assert!(accounts_toml.contains("dev"), "{accounts_toml}");
        assert!(!accounts_toml.contains(TOKEN), "no token in the sign-ins file");

        // The confirmation renders the shared account message, and the session is the fixture's.
        let name = "dev".to_string();
        let server_name = "tabbyfin dev".to_string();
        let expected = tr!("shell-account-on", name = name, server = server_name);
        assert_eq!(element_text(&rt, "account").as_deref(), Some(expected.as_str()));
        assert_eq!(element_text(&rt, "account").as_deref(), Some("dev on tabbyfin dev"));
        let session = rt.state.session.as_ref().expect("the session");
        assert_eq!(session.client.token(), Some(TOKEN));
        assert_eq!(session.user.name, "dev");
        assert!(rt.state.password.is_empty(), "the plaintext is not kept after submit");
        server.verify().await;
    }

    #[tokio::test]
    async fn a_sign_in_without_an_os_store_writes_the_fallback_file_the_app_reads() {
        let dir = ConfigDir::new("sign-in-fallback");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
            .expect(1)
            .mount(&server)
            .await;
        let mut rt = runtime(state(&dir, Arc::new(NoStore)));

        connect(&mut rt, &server.uri());
        click(&mut rt, "username");
        type_text(&mut rt, "dev");
        click(&mut rt, "password");
        type_text(&mut rt, "secret-password");
        click(&mut rt, "sign-in");
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);
        Config::flush_stores();

        // The real file-fallback case: the token file lands where the egui app's fallback
        // writes and reads, under the account key's mapped file name.
        let path = fallback_path_in(&dir.dir, &account());
        assert_eq!(path, dir.dir.join("tokens").join(format!("{SERVER_ID}_{USER_ID}")));
        assert_eq!(
            std::fs::read(&path).expect("the token file").as_slice(),
            TOKEN.as_bytes()
        );

        // ... and reads back through the same adapter, as the other shell's launch would.
        let adapter = KeyringFileStore::with_platform(Arc::new(NoStore), dir.dir.clone());
        let credentials = Credentials::new(Arc::new(adapter));
        assert_eq!(credentials.load(&account()).as_deref(), Some(TOKEN));
        server.verify().await;
    }

    /// The on-disk state an egui sign-in leaves: the account in accounts.toml, written through
    /// core's own persistence, and the token in the fallback file, as the app's fallback writes.
    fn saved_sign_in(dir: &ConfigDir, url: String, token: Option<&str>) -> SavedServer {
        let saved = SavedServer {
            url,
            server_id: SERVER_ID.into(),
            user_id: USER_ID.into(),
            username: "dev".into(),
            server_name: Some("tabbyfin dev".into()),
        };
        Config::update_and_store_sign_ins(|config| config.use_account(saved.clone()));
        if let Some(token) = token {
            write_private(&fallback_path_in(&dir.dir, &saved.credential_account()), token).expect("the token file");
        }
        Config::flush_stores();
        saved
    }

    #[tokio::test]
    async fn launch_restores_a_saved_session_from_the_shared_on_disk_state() {
        let dir = ConfigDir::new("launch-restore");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
            .expect(1)
            .mount(&server)
            .await;
        let saved = saved_sign_in(&dir, server.uri(), Some("saved-token"));

        // The launch path reads what the other shell saved, and `setup` restores it.
        let config = Config::load();
        assert_eq!(
            config.server.as_ref().map(SavedServer::credential_account),
            Some(saved.credential_account())
        );
        assert!(!config.device_id.is_empty(), "Config::load seeds a device id");

        let mut rt = runtime(launch_state(&dir, config));
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);

        // The restore asked the server who the saved token belongs to, with that token.
        let requests = server.received_requests().await.expect("the requests were recorded");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        assert_eq!(requests[1].url.path(), "/Users/Me");
        for request in &requests {
            let authorization = request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .expect("the token header");
            assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        }

        let name = "dev".to_string();
        let server_name = "tabbyfin dev".to_string();
        let expected = tr!("shell-account-on", name = name, server = server_name);
        assert_eq!(element_text(&rt, "account").as_deref(), Some(expected.as_str()));
        assert_eq!(
            rt.state.session.as_ref().expect("the restored session").user.name,
            "dev"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn an_expired_saved_token_is_classified_and_removed() {
        let dir = ConfigDir::new("launch-expired");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(401))
            .expect(1)
            .mount(&server)
            .await;
        let saved = saved_sign_in(&dir, server.uri(), Some("expired-token"));
        let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

        let config = Config::load();
        let mut rt = runtime(launch_state(&dir, config));
        step_until(&mut rt, |rt| rt.state.error.is_some());

        assert_eq!(rt.state.screen, Screen::Address);
        let error = rt.state.error.as_ref().expect("the classified failure");
        assert_eq!(error.message_id, "shell-error-expired");
        let expected = tr!("shell-error-expired");
        assert_eq!(element_text(&rt, "error").as_deref(), Some(expected.as_str()));

        // Core's token policy: the rejected token is removed; the account record stays.
        rt.state.credentials.flush();
        assert!(!token_path.exists(), "the expired token is deleted");
        let reloaded = Config::load();
        assert_eq!(
            reloaded.server.as_ref().map(SavedServer::credential_account),
            Some(saved.credential_account()),
            "the account record stays for the other shell"
        );

        // The form comes back pre-filled, as the egui app's launch does.
        assert_eq!(rt.state.address.text, saved.url);
        assert_eq!(rt.state.username.text, "dev");
        server.verify().await;
    }

    #[tokio::test]
    async fn a_saved_account_without_a_token_returns_to_the_address_screen() {
        let dir = ConfigDir::new("launch-missing-token");
        let saved = saved_sign_in(&dir, "http://127.0.0.1:1".into(), None);

        let config = Config::load();
        let mut rt = runtime(launch_state(&dir, config));
        // The prefill is the observable mark that the restore attempt finished.
        step_until(&mut rt, |rt| !rt.state.address.text.is_empty());

        assert_eq!(rt.state.screen, Screen::Address);
        assert_eq!(rt.state.error, None, "a missing token has no request error to render");
        assert_eq!(rt.state.address.text, saved.url);
        assert_eq!(rt.state.username.text, "dev");
    }

    #[tokio::test]
    async fn an_unreachable_saved_server_keeps_its_token() {
        let dir = ConfigDir::new("launch-unreachable");
        // A closed local port refuses the connection, as core's own restore test does.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local address");
        let url = format!("http://{}", listener.local_addr().expect("the local address"));
        drop(listener);
        let saved = saved_sign_in(&dir, url, Some("saved-token"));
        let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

        let config = Config::load();
        let mut rt = runtime(launch_state(&dir, config));
        step_until(&mut rt, |rt| rt.state.error.is_some());

        assert_eq!(rt.state.screen, Screen::Address);
        let error = rt.state.error.as_ref().expect("the classified failure");
        assert_eq!(error.message_id, "shell-error-connect");
        let expected = tr!("shell-error-connect");
        assert_eq!(element_text(&rt, "error").as_deref(), Some(expected.as_str()));
        rt.state.credentials.flush();
        assert!(
            token_path.exists(),
            "an unreachable server keeps its token for the reconnect"
        );
    }
}
