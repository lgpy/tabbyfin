use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rune::{Env, Key};
use tabbyfin_core::config::Config;
use tabbyfin_core::credentials::{Credentials, fallback_path_in, write_private};
use tabbyfin_i18n::tr;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::credentials::PlatformStore;

const AUTH: &str = include_str!("../../../jellyfin/tests/fixtures/12.2/authenticate.json");
const PUBLIC_INFO: &str = include_str!("../../../jellyfin/tests/fixtures/12.2/public_info.json");
const TOKEN: &str = "00000000000000000000000000000000";
const SERVER_ID: &str = "a93d3c61bce64f4d8e8456ddf14de713";
const USER_ID: &str = "404bcc4911024851afa0bb88dc53cdf8";

fn account() -> String {
    format!("{SERVER_ID}/{USER_ID}")
}

/// Serializes tests that point the process-wide config-directory override at a temp dir,
/// mirroring `tabbyfin-core`'s own config tests. Every screen test holds this guard: the
/// override is process-wide, and a test that never reads the config must not race one that
/// does. The mutex is the crate-wide one (`crate::test_env`), shared with the credential
/// tests' env guard, so two modules never guard the same variable with different mutexes.
/// Tests that persist call `Config::flush_stores()` before the guard drops, so no
/// background config write outlives its temp directory.
struct ConfigDir {
    _serial: MutexGuard<'static, ()>,
    dir: PathBuf,
}

impl ConfigDir {
    fn new(name: &str) -> Self {
        let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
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
        .headless_runtime((960.0, 1000.0), Env::new(true, 1.0));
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
            "timed out waiting for the screen: {:?} error={:?} retry={} task={} browser={} address={:?}",
            rt.state.screen,
            rt.state.error.as_ref().map(|e| e.message_id.as_str()),
            rt.state.retry.is_some(),
            rt.state.task.is_some(),
            rt.state.browser.is_some(),
            rt.state.address.text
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

/// What a screen reader calls the element.
fn element_label(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .and_then(|element| element.label)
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
/// builds it: `setup` runs the real launch path (the current account's restore) on the
/// first frame.
fn launch_state(dir: &ConfigDir, config: Config) -> State {
    let adapter = KeyringFileStore::with_platform(Arc::new(NoStore), dir.dir.clone());
    State::new(config, Credentials::new(Arc::new(adapter)))
}

/// The on-disk state saved accounts leave when none of them is current: a fixture
/// `accounts.toml` in the shared format — the file `Config::load` reads — and each
/// account's token in the fallback file, as the app's fallback writes.
fn saved_accounts_fixture(dir: &ConfigDir, accounts: &[SavedServer], tokens: &[Option<&str>]) {
    assert_eq!(accounts.len(), tokens.len(), "one token slot per account");
    let mut text = "device_id = \"test-device\"\n".to_string();
    for account in accounts {
        text.push_str(&format!(
            "\n[[accounts]]\nurl = {:?}\nserver_id = {:?}\nuser_id = {:?}\nusername = {:?}\n",
            account.url, account.server_id, account.user_id, account.username
        ));
        if let Some(server_name) = &account.server_name {
            text.push_str(&format!("server_name = {:?}\n", server_name));
        }
    }
    std::fs::write(dir.dir.join("accounts.toml"), text).expect("the accounts fixture");
    for (account, token) in accounts.iter().zip(tokens.iter().copied()) {
        if let Some(token) = token {
            write_private(&fallback_path_in(&dir.dir, &account.credential_account()), token).expect("the token file");
        }
    }
}

/// A saved account backed by the wiremock server's fixtures, for the picker's restore tests.
fn picker_account(url: String) -> SavedServer {
    SavedServer {
        url,
        server_id: SERVER_ID.into(),
        user_id: USER_ID.into(),
        username: "dev".into(),
        server_name: Some("tabbyfin dev".into()),
    }
}

/// No access token ever appears in the element tree, in keys or in text.
fn assert_no_token(rt: &rune::Runtime<State>, tokens: &[&str]) {
    for element in rt.elements() {
        let shown = format!("{:?} {:?}", element.key, element.text);
        for token in tokens {
            assert!(!shown.contains(token), "a token stays out of the elements: {shown}");
        }
    }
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
    assert_eq!(element_label(&rt, "account").as_deref(), Some(expected.as_str()));
    assert_eq!(element_label(&rt, "account").as_deref(), Some("dev on tabbyfin dev"));
    let session = rt.state.session().expect("the session");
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

/// The on-disk config state: the settings and sign-ins files' text, when each exists.
fn config_files(dir: &Path) -> (Option<String>, Option<String>) {
    (
        std::fs::read_to_string(dir.join("config.toml")).ok(),
        std::fs::read_to_string(dir.join("accounts.toml")).ok(),
    )
}

/// Writes a snapshotted config state into a fresh directory, so a comparison run starts
/// from the identical bytes (device id and all) as the run being checked.
fn write_config_files(dir: &Path, files: &(Option<String>, Option<String>)) {
    for (name, text) in [("config.toml", &files.0), ("accounts.toml", &files.1)] {
        if let Some(text) = text {
            std::fs::write(dir.join(name), text).expect("the snapshotted config file");
        }
    }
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
    // What follows is Home loading.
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
    assert_eq!(element_label(&rt, "account").as_deref(), Some(expected.as_str()));
    assert_eq!(rt.state.session().expect("the restored session").user.name, "dev");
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

#[tokio::test]
async fn launch_lists_the_saved_accounts_when_none_is_current() {
    let dir = ConfigDir::new("picker-list");
    let first = SavedServer {
        url: "http://127.0.0.1:1".into(),
        server_id: "server-one".into(),
        user_id: "user-one".into(),
        username: "dev".into(),
        server_name: Some("tabbyfin dev".into()),
    };
    let second = SavedServer {
        url: "http://127.0.0.1:2".into(),
        server_id: "server-two".into(),
        user_id: "user-two".into(),
        username: "viewer".into(),
        server_name: None,
    };
    saved_accounts_fixture(&dir, &[first.clone(), second.clone()], &[None, None]);

    // The launch reads the fixture file, as the egui app's launch would.
    let config = Config::load();
    assert_eq!(config.server, None, "the fixture leaves no current account");
    assert_eq!(config.accounts, vec![first.clone(), second.clone()]);

    let rt = runtime(launch_state(&dir, config));
    assert_eq!(rt.state.screen, Screen::Accounts, "the picker opens at launch");

    // The heading and each account render through the shared catalogs, labeled as the egui
    // app labels them: *user on server*, the address when the server has no name.
    assert_eq!(
        element_text(&rt, "accounts-title").as_deref(),
        Some(tr!("login-welcome-back").as_str())
    );
    assert_eq!(
        element_text(&rt, "accounts-subtitle").as_deref(),
        Some(tr!("login-welcome-back-subtitle").as_str())
    );
    let name = "dev".to_string();
    let server = "tabbyfin dev".to_string();
    assert_eq!(
        element_text(&rt, "account-label-0").as_deref(),
        Some(tr!("shell-account-on", name = name, server = server).as_str())
    );
    assert_eq!(
        element_text(&rt, "account-label-0").as_deref(),
        Some("dev on tabbyfin dev")
    );
    let name = "viewer".to_string();
    let server = second.url.clone();
    assert_eq!(
        element_text(&rt, "account-label-1").as_deref(),
        Some(tr!("shell-account-on", name = name, server = server).as_str())
    );
    assert_eq!(
        element_text(&rt, "account-label-1").as_deref(),
        Some("viewer on http://127.0.0.1:2")
    );

    // A restore action per account, and the way back to the address screen.
    assert!(rt.find("account-0").is_some(), "the first account's restore action");
    assert!(rt.find("account-1").is_some(), "the second account's restore action");
    assert!(rt.find("use-another-server").is_some());
    assert!(rt.find("address").is_none(), "the address form is not on the picker");
}

#[tokio::test]
async fn picking_an_account_restores_it_with_its_saved_token() {
    let dir = ConfigDir::new("picker-restore");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .expect(1)
        .mount(&server)
        .await;
    let saved = picker_account(server.uri());
    saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("saved-token")]);

    let mut rt = runtime(launch_state(&dir, Config::load()));
    assert_eq!(rt.state.screen, Screen::Accounts);
    click(&mut rt, "account-0");
    step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);

    // The restore asked the server who the saved token belongs to, with that token.
    let requests = server.received_requests().await.expect("the requests were recorded");
    // What follows is Home loading.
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

    // The existing signed-in confirmation, through the shared catalogs.
    let name = "dev".to_string();
    let server_name = "tabbyfin dev".to_string();
    assert_eq!(
        element_label(&rt, "account").as_deref(),
        Some(tr!("shell-account-on", name = name, server = server_name).as_str())
    );
    assert_eq!(rt.state.session().expect("the restored session").user.name, "dev");
    assert_no_token(&rt, &["saved-token"]);
    server.verify().await;
}

#[tokio::test]
async fn an_expired_picked_token_is_deleted_and_sign_in_is_prefilled() {
    let dir = ConfigDir::new("picker-expired");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&server)
        .await;
    let saved = picker_account(server.uri());
    saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("expired-token")]);
    let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

    let mut rt = runtime(launch_state(&dir, Config::load()));
    click(&mut rt, "account-0");
    step_until(&mut rt, |rt| rt.state.error.is_some());

    assert_eq!(rt.state.screen, Screen::Address);
    let error = rt.state.error.as_ref().expect("the classified failure");
    assert_eq!(error.message_id, "shell-error-expired");
    assert_eq!(
        element_text(&rt, "error").as_deref(),
        Some(tr!("shell-error-expired").as_str())
    );

    // Core's token policy, as the egui app applies it: the rejected token is removed and
    // the account record stays for the other shell.
    rt.state.credentials.flush();
    assert!(!token_path.exists(), "the expired token is deleted");
    assert_eq!(Config::load().accounts, vec![saved.clone()], "the account record stays");

    // Sign-in is offered again with the server prefilled; an expired token is not retried.
    assert_eq!(rt.state.address.text, saved.url);
    assert_eq!(rt.state.username.text, "dev");
    assert!(rt.find("retry").is_none(), "an expired token is not retried");
    assert_no_token(&rt, &["expired-token"]);
    server.verify().await;
}

#[tokio::test]
async fn an_unreachable_picked_server_keeps_its_token_and_offers_a_retry() {
    let dir = ConfigDir::new("picker-unreachable");
    let server = MockServer::start().await;
    // The server answers 503 (still starting) on the first restore and 200 after: core
    // classifies ServerStarting as unreachable, so the token is kept and a retry offered.
    let public_info_calls = Arc::new(AtomicUsize::new(0));
    let calls = public_info_calls.clone();
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(move |_: &wiremock::Request| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(503)
            } else {
                ResponseTemplate::new(200).set_body_string(PUBLIC_INFO)
            }
        })
        .expect(2)
        .mount(&server)
        .await;
    let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .expect(1)
        .mount(&server)
        .await;
    let saved = picker_account(server.uri());
    saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("saved-token")]);
    let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

    let mut rt = runtime(launch_state(&dir, Config::load()));
    click(&mut rt, "account-0");
    step_until(&mut rt, |rt| rt.state.error.is_some());

    // Unreachable: the token is kept and a retry is offered, as the egui app's reconnect.
    assert_eq!(rt.state.screen, Screen::Address);
    assert_eq!(
        rt.state.error.as_ref().expect("the classified failure").message_id,
        "shell-error-starting"
    );
    rt.state.credentials.flush();
    assert!(token_path.exists(), "an unreachable server keeps its token");
    assert!(rt.find("retry").is_some(), "the retry action");
    assert_no_token(&rt, &["saved-token"]);

    // The retry runs the same restore again, and the server has answered by now.
    click(&mut rt, "retry");
    step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);
    assert_eq!(
        public_info_calls.load(Ordering::SeqCst),
        2,
        "the retry re-ran the restore"
    );
    assert_eq!(rt.state.session().expect("the restored session").user.name, "dev");
    assert!(rt.state.error.is_none(), "the retry cleared the failure");
    assert_no_token(&rt, &["saved-token"]);
    server.verify().await;
}

#[tokio::test]
async fn a_picked_account_without_a_token_offers_sign_in_prefilled() {
    let dir = ConfigDir::new("picker-missing-token");
    let saved = picker_account("http://127.0.0.1:1".into());
    saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[None]);

    let mut rt = runtime(launch_state(&dir, Config::load()));
    assert_eq!(rt.state.screen, Screen::Accounts);
    click(&mut rt, "account-0");
    // The prefill is the observable mark that the restore attempt finished.
    step_until(&mut rt, |rt| !rt.state.address.text.is_empty());

    // A missing token has no request error to render; sign-in is offered prefilled, as the
    // egui app's launch does, and there is no token to retry with.
    assert_eq!(rt.state.screen, Screen::Address);
    assert_eq!(rt.state.error, None);
    assert_eq!(rt.state.address.text, saved.url);
    assert_eq!(rt.state.username.text, "dev");
    assert!(rt.find("retry").is_none(), "there is no token to retry with");
    assert_eq!(Config::load().accounts, vec![saved.clone()], "the account record stays");
}

#[tokio::test]
async fn use_another_server_leaves_the_picker_for_the_address_screen() {
    let dir = ConfigDir::new("picker-another-server");
    let saved = picker_account("http://127.0.0.1:1".into());
    saved_accounts_fixture(&dir, &[saved], &[None]);

    let mut rt = runtime(launch_state(&dir, Config::load()));
    assert_eq!(rt.state.screen, Screen::Accounts);
    click(&mut rt, "use-another-server");
    step_until(&mut rt, |rt| rt.find("address").is_some());

    assert_eq!(rt.state.screen, Screen::Address);
    assert!(rt.find("connect").is_some(), "the existing address screen");
    assert!(rt.find("account-0").is_none(), "the picker is gone");
    assert_eq!(
        element_text(&rt, "label-address").as_deref(),
        Some(tr!("login-server-address").as_str())
    );
}

#[tokio::test]
async fn a_successful_launch_restore_marks_the_account_current_exactly_as_the_egui_app_does() {
    let dir = ConfigDir::new("launch-restore-current");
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
    let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

    // The launch load, and the on-disk state it leaves, snapshotted so the egui comparison
    // below starts from the identical bytes (the seeded device id and all).
    let config = Config::load();
    assert_eq!(
        config.server.as_ref().map(SavedServer::credential_account),
        Some(saved.credential_account())
    );
    let before = config_files(&dir.dir);

    let mut rt = runtime(launch_state(&dir, config));
    step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);
    Config::flush_stores();

    // The restored account is current, as core's own load reads it back.
    let session = rt.state.session().expect("the restored session");
    let restored = session.saved_server();
    assert_eq!(restored.credential_account(), saved.credential_account());
    let loaded = Config::load();
    assert_eq!(
        loaded.server.as_ref().map(SavedServer::credential_account),
        Some(restored.credential_account()),
        "the restored account is current"
    );
    assert_eq!(
        loaded.accounts.first().map(SavedServer::credential_account),
        Some(restored.credential_account()),
        "and first in the list"
    );

    // The account record in accounts.toml is preserved, token-free, and the token is
    // unchanged: the restore only read it.
    let accounts_toml = std::fs::read_to_string(dir.dir.join("accounts.toml")).expect("the sign-ins file");
    assert!(accounts_toml.contains(SERVER_ID), "{accounts_toml}");
    assert!(accounts_toml.contains(USER_ID), "{accounts_toml}");
    assert!(!accounts_toml.contains("saved-token"), "no token in the sign-ins file");
    assert_eq!(
        std::fs::read(&token_path).expect("the token file").as_slice(),
        b"saved-token",
        "the token is unchanged"
    );

    let actual = config_files(&dir.dir);
    drop(dir);

    // The same pre-restore bytes, persisted through the exact core call the egui app makes
    // on restore success (`remember` → `persist_account`): core's own serialization, not a
    // hand-written string. The shell's on-disk result must be byte-identical.
    let expected_dir = ConfigDir::new("launch-restore-current-expected");
    write_config_files(&expected_dir.dir, &before);
    persist_account(session);
    Config::flush_stores();
    assert_eq!(
        actual,
        config_files(&expected_dir.dir),
        "config.toml and accounts.toml byte-identical to the egui app's persist_account"
    );
    server.verify().await;
}

#[tokio::test]
async fn a_successful_picked_restore_marks_the_account_current_exactly_as_the_egui_app_does() {
    let dir = ConfigDir::new("picker-restore-current");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .expect(1)
        .mount(&server)
        .await;
    let saved = picker_account(server.uri());
    saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("saved-token")]);
    let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

    // The launch load leaves no current account — the picker's case — and the on-disk state
    // it leaves is snapshotted for the egui comparison below.
    let config = Config::load();
    assert_eq!(config.server, None, "the picker fixture has no current account");
    let before = config_files(&dir.dir);

    let mut rt = runtime(launch_state(&dir, config));
    assert_eq!(rt.state.screen, Screen::Accounts);
    click(&mut rt, "account-0");
    step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);
    Config::flush_stores();

    // The restore made the picked account current, where launch found none.
    let session = rt.state.session().expect("the restored session");
    let restored = session.saved_server();
    assert_eq!(restored.credential_account(), saved.credential_account());
    let loaded = Config::load();
    assert_eq!(
        loaded.server.as_ref().map(SavedServer::credential_account),
        Some(restored.credential_account()),
        "the restored account is current"
    );
    assert_eq!(
        loaded.accounts.first().map(SavedServer::credential_account),
        Some(restored.credential_account()),
        "and first in the list"
    );

    // The account record in accounts.toml is preserved, token-free, and the token is
    // unchanged: the restore only read it.
    let accounts_toml = std::fs::read_to_string(dir.dir.join("accounts.toml")).expect("the sign-ins file");
    assert!(accounts_toml.contains(SERVER_ID), "{accounts_toml}");
    assert!(accounts_toml.contains(USER_ID), "{accounts_toml}");
    assert!(!accounts_toml.contains("saved-token"), "no token in the sign-ins file");
    assert_eq!(
        std::fs::read(&token_path).expect("the token file").as_slice(),
        b"saved-token",
        "the token is unchanged"
    );

    let actual = config_files(&dir.dir);
    drop(dir);

    // The same pre-restore bytes, persisted through the exact core call the egui app makes
    // on restore success (`remember` → `persist_account`): core's own serialization, not a
    // hand-written string. The shell's on-disk result must be byte-identical.
    let expected_dir = ConfigDir::new("picker-restore-current-expected");
    write_config_files(&expected_dir.dir, &before);
    persist_account(session);
    Config::flush_stores();
    assert_eq!(
        actual,
        config_files(&expected_dir.dir),
        "config.toml and accounts.toml byte-identical to the egui app's persist_account"
    );
    server.verify().await;
}

/// The element the harness projects for `key`, still on screen.
fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .unwrap_or_else(|| panic!("the {key} element"))
}

/// Pins a text field's accessible name to its visible label: in the accessibility tree the
/// harness projects, the field keyed `field_key` is labelled by exactly the element keyed
/// `label_key`, that element's words are `expected`, and the name the field itself carries
/// — what a screen reader says — is `expected` too. The debug build's nameless-field warning
/// fires on exactly this condition, so the audit must report no `UnnamedControl` for the
/// field either.
fn assert_field_named_by(rt: &rune::Runtime<State>, field_key: &str, label_key: &str, expected: &str) {
    let tree = rt.accessibility_tree();
    let (_, field) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(field_key))
        .unwrap_or_else(|| panic!("the {field_key} field in the accessibility tree"));
    let labelled_by = field.labelled_by();
    assert_eq!(
        labelled_by.len(),
        1,
        "the {field_key} field is named by exactly one element"
    );
    let (_, label) = tree
        .nodes
        .iter()
        .find(|(id, _)| *id == labelled_by[0])
        .unwrap_or_else(|| panic!("the element the {field_key} field is labelled by"));
    assert_eq!(
        label.author_id(),
        Some(label_key),
        "the {field_key} field names itself by its visible label"
    );
    assert_eq!(
        label.value(),
        Some(expected),
        "the visible label's words, through the shared catalogs"
    );
    assert_eq!(
        field.label(),
        Some(expected),
        "the name a screen reader says for the {field_key} field"
    );
    assert!(
        !rt.a11y_audit().iter().any(|issue| {
            issue.key.as_deref() == Some(field_key) && issue.rule == rune::A11yAuditRule::UnnamedControl
        }),
        "no unnamed-control issue for the {field_key} field: {:?}",
        rt.a11y_audit()
    );
}

#[tokio::test]
async fn the_address_field_is_named_by_its_visible_label() {
    let dir = ConfigDir::new("a11y-address");
    let rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

    // The element tree the harness projects carries the computed name...
    assert_eq!(
        element(&rt, "address").accessible_name.as_deref(),
        Some(tr!("login-server-address").as_str()),
        "the address field's accessible name is its visible label"
    );
    // ...and the accessibility tree carries the labelled_by relation behind it.
    assert_field_named_by(&rt, "address", "label-address", tr!("login-server-address").as_str());
}

#[tokio::test]
async fn the_sign_in_fields_are_named_by_their_visible_labels() {
    let dir = ConfigDir::new("a11y-sign-in");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));
    connect(&mut rt, &server.uri());

    assert_eq!(
        element(&rt, "username").accessible_name.as_deref(),
        Some(tr!("login-username").as_str()),
        "the username field's accessible name is its visible label"
    );
    assert_field_named_by(&rt, "username", "label-username", tr!("login-username").as_str());

    // The password field is secure: the element projection redacts its name and text, so
    // the association is pinned through the accessibility tree, which still carries the
    // relation and the name a screen reader says.
    let password = element(&rt, "password");
    assert_eq!(
        password.accessible_name, None,
        "a secure field redacts its projected name"
    );
    assert_eq!(password.text, None, "a secure field redacts its projected text");
    assert_field_named_by(&rt, "password", "label-password", tr!("login-password").as_str());
    server.verify().await;
}

/// A signed-in runtime over `server` with `token`, in the wider window the account menu
/// needs. The state is created through the real launch setup so `wake` is set.
fn signed_in_runtime(dir: &ConfigDir, config: Config, server: &MockServer, token: &str) -> rune::Runtime<State> {
    let adapter = KeyringFileStore::with_platform(Arc::new(NoStore), dir.dir.clone());
    let server_saved = config.server.clone();
    let mut launch = config;
    launch.server = None;
    let state = State::new(launch, Credentials::new(Arc::new(adapter)));
    let mut rt = spec()
        .with_state(state)
        .headless_runtime((1280., 860.), Env::new(true, 1.));
    rt.step_headless(0.);
    rt.state.config.server = server_saved;
    let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
    let info: serde_json::Value = serde_json::from_str(PUBLIC_INFO).expect("the fixture is JSON");
    rt.state.signed_in(Session {
        client: jellyfin::Client::new(&server.uri(), client_info("test-device"))
            .expect("the mock server's address")
            .with_token(token),
        user: serde_json::from_value(auth["User"].clone()).expect("the fixture user"),
        server: serde_json::from_value(info).expect("the fixture server"),
    });
    rt.step_headless(0.01);
    rt
}

/// Steps frames until `done` or `secs` real seconds, with the core's async work making
/// progress between frames.
#[track_caller]
fn step_until_for(rt: &mut rune::Runtime<State>, secs: u64, done: impl Fn(&rune::Runtime<State>) -> bool) {
    let started = Instant::now();
    loop {
        rt.step_headless(0.01);
        if done(rt) {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(secs),
            "timed out waiting for the screen: {:?} error={:?} task={} browser={} parked={}",
            rt.state.screen,
            rt.state.error.as_ref().map(|e| e.message_id.as_str()),
            rt.state.task.is_some(),
            rt.state.browser.is_some(),
            rt.state.parked.is_some()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[track_caller]
fn open_menu(rt: &mut rune::Runtime<State>) {
    step_until_for(rt, 30, |rt| rt.find("account").is_some());
    click(rt, "account");
    step_until_for(rt, 30, |rt| rt.find("account-menu").is_some());
}

fn two_accounts(dir: &ConfigDir, url: &str) -> (SavedServer, SavedServer) {
    let first = picker_account(url.to_owned());
    let second = SavedServer {
        url: url.to_owned(),
        server_id: "server-two".into(),
        user_id: "user-two".into(),
        username: "viewer".into(),
        server_name: None,
    };
    saved_accounts_fixture(
        dir,
        &[first.clone(), second.clone()],
        &[Some("token-a"), Some("token-b")],
    );
    (first, second)
}

#[tokio::test]
async fn the_account_menu_lists_the_signed_in_account_other_accounts_and_actions() {
    let dir = ConfigDir::new("menu-list");
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/QuickConnect/Enabled"))
        .respond_with(ResponseTemplate::new(200).set_body_string("true"))
        .mount(&server)
        .await;
    let (first, second) = two_accounts(&dir, &server.uri());
    let mut config = Config::load();
    config.server = Some(first.clone());

    let mut rt = signed_in_runtime(&dir, config, &server, "token-a");
    step_until_for(&mut rt, 30, |rt| rt.state.quick_connect == Some(true));
    rt.state.update = Some(Update {
        version: "9.9.9".into(),
        url: "https://example.invalid/tabbyfin".into(),
    });
    rt.state.redraw();
    open_menu(&mut rt);

    assert!(rt.find("account-menu-header").is_some());
    let first_label = tr!(
        "shell-account-on",
        name = first.username.as_str(),
        server = first.server_name.as_deref().unwrap_or("")
    );
    let other_label = tr!(
        "shell-account-on",
        name = second.username.as_str(),
        server = second.url.as_str()
    );
    assert_eq!(
        element_label(&rt, "account-switch-1").as_deref(),
        Some(other_label.as_str())
    );
    assert_eq!(
        element_label(&rt, "account-add").as_deref(),
        Some(tr!("shell-add-account").as_str())
    );
    assert_eq!(
        element_label(&rt, "account-downloads").as_deref(),
        Some(tr!("shell-downloads").as_str())
    );
    assert_eq!(
        element_label(&rt, "account-settings").as_deref(),
        Some(tr!("shell-settings").as_str())
    );
    assert_eq!(
        element_label(&rt, "account-authorise").as_deref(),
        Some(tr!("shell-authorise-device").as_str())
    );
    assert_eq!(
        element_label(&rt, "account-update").as_deref(),
        Some(tr!("shell-update-title").as_str())
    );
    assert_eq!(
        element_label(&rt, "account-sign-out").as_deref(),
        Some(tr!("shell-sign-out").as_str())
    );
    assert_eq!(
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("account-switch-1"))
            .and_then(|element| element.label)
            .as_deref(),
        Some(other_label.as_str())
    );
    assert!(
        rt.elements().iter().all(|element| {
            !element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("account-switch-"))
                || element.label.as_deref() != Some(first_label.as_str())
        }),
        "the signed-in account is the header, not another row"
    );

    // Downloads and Settings open their pages and close the menu.
    click(&mut rt, "account-downloads");
    step_until_for(&mut rt, 30, |rt| {
        rt.find("page-empty").is_some() && rt.find("account-menu").is_none()
    });
    assert!(rt.state.browser_mut().is_some());
    click(&mut rt, "back");
    step_until_for(&mut rt, 30, |rt| rt.find("page-empty").is_none());
    rt.state.redraw();
    open_menu(&mut rt);
    click(&mut rt, "account-settings");
    step_until_for(&mut rt, 30, |rt| {
        rt.state.page::<crate::browse::settings::SettingsPage>().is_some() && rt.find("account-menu").is_none()
    });
    click(&mut rt, "back");
    step_until_for(&mut rt, 30, |rt| {
        rt.state.page::<crate::browse::settings::SettingsPage>().is_none()
    });

    // Add account parks this session and shows the sign-in form; Back returns to it.
    rt.state.redraw();
    open_menu(&mut rt);
    click(&mut rt, "account-add");
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::Address);
    assert!(rt.state.parked.is_some() && rt.state.browser.is_none());
    assert!(
        rt.find("back-to-account").is_some(),
        "the parked session can be returned to"
    );
    assert!(rt.find("saved-account-0").is_some(), "the saved accounts stay listed");
    click(&mut rt, "back-to-account");
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::SignedIn);
    assert!(rt.state.parked.is_none() && rt.state.browser.is_some());
    assert_eq!(
        rt.state.session().expect("the same session").client.token(),
        Some("token-a")
    );

    // Choosing the parked account from the sign-in form returns to its session too.
    rt.state.redraw();
    open_menu(&mut rt);
    click(&mut rt, "account-add");
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::Address);
    click(&mut rt, "saved-account-0");
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::SignedIn);
    assert!(rt.state.parked.is_none() && rt.state.browser.is_some());

    // Backspace closes the account menu, as Escape and Alt+Left do.
    open_menu(&mut rt);
    rt.key(KeyEvent::from(Key::Backspace));
    step_until_for(&mut rt, 30, |rt| rt.find("account-menu").is_none());
}

#[tokio::test]
async fn switching_accounts_restores_the_other_saved_token() {
    let dir = ConfigDir::new("menu-switch");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .mount(&server)
        .await;
    let (first, _second) = two_accounts(&dir, &server.uri());
    let mut config = Config::load();
    config.server = Some(first.clone());

    let mut rt = signed_in_runtime(&dir, config, &server, "token-a");
    open_menu(&mut rt);
    click(&mut rt, "account-switch-1");
    step_until_for(&mut rt, 30, |rt| {
        rt.state.session().and_then(|session| session.client.token()) == Some("token-b")
    });

    assert_eq!(rt.state.screen, Screen::SignedIn);
    assert!(rt.state.parked.is_none());
    let requests = server.received_requests().await.expect("the requests were recorded");
    let restored: Vec<_> = requests
        .iter()
        .filter(|request| matches!(request.url.path(), "/System/Info/Public" | "/Users/Me"))
        .collect();
    assert!(
        restored.len() >= 2,
        "the switch restored the other account's session: {restored:?}"
    );
    for request in restored {
        let authorization = request
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .expect("the restored token authenticates the restore");
        assert!(authorization.contains(r#"Token="token-b""#), "{authorization}");
    }
    assert!(
        !requests.iter().any(|request| request.url.path() == "/Sessions/Logout"),
        "switching keeps the parked account's token"
    );
}

#[tokio::test]
async fn a_parked_session_ticks_keeps_its_events_and_shows_toasts() {
    let dir = ConfigDir::new("menu-parked");
    let server = MockServer::start().await;
    let (first, _) = two_accounts(&dir, &server.uri());
    let mut config = Config::load();
    config.server = Some(first);

    let mut rt = signed_in_runtime(&dir, config, &server, "token-a");
    open_menu(&mut rt);
    click(&mut rt, "account-add");
    step_until_for(&mut rt, 30, |rt| rt.state.parked.is_some());

    let parked = rt.state.parked.as_mut().expect("the parked session");
    parked
        .services
        .events
        .push(AppEvent::Toast(Toast::info("parked toast")));
    parked.services.events.push(AppEvent::SessionExpired);
    parked.services.events.push(AppEvent::AppearanceChanged);
    for _ in 0..20 {
        rt.step_headless(0.02);
    }

    assert_eq!(rt.state.screen, Screen::Address, "the parked expiry is dropped");
    assert!(rt.state.error.is_none());
    assert!(rt.state.parked.is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref().is_some_and(|key| key.starts_with("toast-"))),
        "the parked session's toast showed"
    );
    let kept = &rt.state.parked.as_ref().expect("still parked").services.events;
    assert_eq!(kept.len(), 1, "the event for the shell waited: {kept:?}");
    assert!(matches!(kept[0], AppEvent::AppearanceChanged));
}

#[tokio::test]
async fn signing_out_confirms_revokes_the_token_and_removes_the_account() {
    let dir = ConfigDir::new("menu-sign-out");
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/Sessions/Logout"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let saved = picker_account(server.uri());
    saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("saved-token")]);
    let token_path = fallback_path_in(&dir.dir, &saved.credential_account());
    assert!(token_path.exists());
    let mut config = Config::load();
    config.server = Some(saved.clone());

    let mut rt = signed_in_runtime(&dir, config, &server, "saved-token");
    open_menu(&mut rt);
    click(&mut rt, "account-sign-out");
    step_until_for(&mut rt, 30, |rt| rt.find("dialog").is_some());
    assert_eq!(
        element_text(&rt, "dialog-title").as_deref(),
        Some(tr!("shell-sign-out").as_str())
    );
    assert_eq!(
        element_text(&rt, "dialog-line").as_deref(),
        Some(
            tr!(
                "settings-signed-in-as",
                user = saved.username.as_str(),
                server = saved.server_name.as_deref().unwrap_or("")
            )
            .as_str()
        )
    );

    // Cancel leaves the session signed in.
    click(&mut rt, "dialog-cancel");
    step_until_for(&mut rt, 30, |rt| rt.find("dialog").is_none());
    assert_eq!(rt.state.screen, Screen::SignedIn);
    assert!(rt.state.session().is_some());
    assert!(
        !server
            .received_requests()
            .await
            .expect("the requests")
            .iter()
            .any(|request| request.url.path() == "/Sessions/Logout"),
        "cancelling revoked nothing"
    );

    open_menu(&mut rt);
    click(&mut rt, "account-sign-out");
    step_until_for(&mut rt, 30, |rt| rt.find("dialog").is_some());
    click(&mut rt, "dialog-main");
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::Address);

    assert!(rt.state.browser().is_none() && rt.state.parked.is_none());
    assert_eq!(rt.state.error, None);
    assert_eq!(rt.state.address.text, saved.url);
    assert_eq!(rt.state.username.text, "dev");
    assert!(rt.state.retry.is_none());
    assert!(rt.find("back-to-account").is_none());

    rt.state.credentials.flush();
    Config::flush_stores();
    assert!(!token_path.exists(), "the removed account's token is gone");
    assert!(Config::load().accounts.is_empty(), "the saved account is removed");
    let mut revoked = false;
    for _ in 0..100 {
        let requests = server.received_requests().await.expect("the requests");
        if requests.iter().any(|request| {
            request.url.path() == "/Sessions/Logout"
                && request
                    .headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    .is_some_and(|value| value.contains(r#"Token="saved-token""#))
        }) {
            revoked = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(revoked, "signing out revoked the session token on the server");
}

#[tokio::test]
async fn authorising_another_device_posts_the_code_and_keeps_wrong_codes_in_the_dialog() {
    let dir = ConfigDir::new("menu-authorise");
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/QuickConnect/Enabled"))
        .respond_with(ResponseTemplate::new(200).set_body_string("true"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/QuickConnect/Authorize"))
        .respond_with(|request: &wiremock::Request| {
            if request.url.query().is_some_and(|query| query.contains("code=482913")) {
                ResponseTemplate::new(204)
            } else {
                ResponseTemplate::new(404)
            }
        })
        .mount(&server)
        .await;
    let (first, _) = two_accounts(&dir, &server.uri());
    let mut config = Config::load();
    config.server = Some(first);

    let mut rt = signed_in_runtime(&dir, config, &server, "token-a");
    step_until_for(&mut rt, 30, |rt| rt.state.quick_connect == Some(true));
    open_menu(&mut rt);
    click(&mut rt, "account-authorise");
    step_until_for(&mut rt, 30, |rt| rt.find("dialog").is_some());
    assert_eq!(
        element_text(&rt, "dialog-title").as_deref(),
        Some(tr!("dialog-authorise-title").as_str())
    );
    click(&mut rt, "authorise-code");
    type_text(&mut rt, "482 913");
    click(&mut rt, "dialog-main");
    step_until_for(&mut rt, 30, |rt| rt.find("dialog").is_none());
    let requests = server.received_requests().await.expect("the requests");
    assert!(
        requests.iter().any(|request| {
            request.url.path() == "/QuickConnect/Authorize"
                && request.url.query().is_some_and(|query| query.contains("code=482913"))
        }),
        "whitespace around the code was stripped before authorising"
    );

    open_menu(&mut rt);
    click(&mut rt, "account-authorise");
    step_until_for(&mut rt, 30, |rt| rt.find("dialog").is_some());
    click(&mut rt, "authorise-code");
    type_text(&mut rt, "WRONG");
    click(&mut rt, "dialog-main");
    step_until_for(&mut rt, 30, |rt| rt.find("authorise-error").is_some());
    assert_eq!(
        element_text(&rt, "authorise-error").as_deref(),
        Some(tr!("dialog-authorise-wrong").as_str())
    );
    assert!(
        rt.find("dialog").is_some(),
        "a wrong code keeps the dialog open for another try"
    );
    click(&mut rt, "dialog-cancel");
    step_until_for(&mut rt, 30, |rt| rt.find("dialog").is_none());
}

#[tokio::test]
async fn found_servers_fill_the_address_field() {
    let dir = ConfigDir::new("found-servers");
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));
    rt.state.discovered = vec![DiscoveredServer {
        address: "http://192.168.1.5:8096".into(),
        id: "living-room".into(),
        name: "Living room".into(),
    }];
    rt.state.redraw();
    rt.step_headless(0.01);
    let label = tr!(
        "login-found-server",
        name = "Living room",
        address = "http://192.168.1.5:8096"
    );
    assert_eq!(element_label(&rt, "found-0").as_deref(), Some(label.as_str()));
    click(&mut rt, "found-0");
    assert_eq!(rt.state.address.text, "http://192.168.1.5:8096");
}

#[tokio::test]
async fn saved_accounts_on_the_address_step_can_be_forgotten() {
    let dir = ConfigDir::new("address-accounts");
    let first = picker_account("http://127.0.0.1:1".into());
    let second = SavedServer {
        url: "http://127.0.0.1:2".into(),
        server_id: "server-two".into(),
        user_id: "user-two".into(),
        username: "viewer".into(),
        server_name: None,
    };
    saved_accounts_fixture(&dir, &[first.clone(), second.clone()], &[Some("token-a"), None]);
    let token_path = fallback_path_in(&dir.dir, &first.credential_account());

    let mut rt = runtime(launch_state(&dir, Config::load()));
    click(&mut rt, "use-another-server");
    step_until(&mut rt, |rt| {
        rt.state.screen == Screen::Address && rt.find("saved-account-0").is_some()
    });
    assert!(rt.find("saved-account-1").is_some(), "both saved accounts are listed");
    let label = tr!(
        "shell-account-on",
        name = second.username.as_str(),
        server = second.url.as_str()
    );
    click(&mut rt, "saved-account-0-remove");
    step_until_for(&mut rt, 30, |rt| {
        rt.state.config.accounts.len() == 1 && element_label(rt, "saved-account-0").as_deref() == Some(label.as_str())
    });
    rt.state.credentials.flush();
    Config::flush_stores();
    assert!(!token_path.exists(), "removing the account removed its token");
    assert_eq!(Config::load().accounts, vec![second.clone()]);
    assert_eq!(element_label(&rt, "saved-account-0").as_deref(), Some(label.as_str()));
}

#[tokio::test]
async fn the_password_toggle_shows_and_hides_the_secret() {
    let dir = ConfigDir::new("password-toggle");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));
    connect(&mut rt, &server.uri());

    assert_eq!(
        element_label(&rt, "show-password").as_deref(),
        Some(tr!("login-show-password").as_str())
    );
    assert!(!rt.state.password.is_revealed());
    click(&mut rt, "show-password");
    assert!(rt.state.password.is_revealed());
    assert_eq!(
        element_label(&rt, "show-password").as_deref(),
        Some(tr!("login-hide-password").as_str())
    );
    click(&mut rt, "show-password");
    assert!(!rt.state.password.is_revealed());
    server.verify().await;
}

#[tokio::test]
async fn an_empty_address_or_username_shows_its_required_message() {
    let dir = ConfigDir::new("validation");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

    click(&mut rt, "connect");
    step_until(&mut rt, |rt| rt.state.error.is_some());
    assert_eq!(
        rt.state.error.as_ref().expect("the validation error").message_id,
        "login-address-required"
    );
    assert_eq!(
        element_text(&rt, "error").as_deref(),
        Some(tr!("login-address-required").as_str())
    );

    connect(&mut rt, &server.uri());
    click(&mut rt, "sign-in");
    step_until(&mut rt, |rt| rt.state.error.is_some());
    assert_eq!(rt.state.screen, Screen::SignIn);
    assert_eq!(
        rt.state.error.as_ref().expect("the validation error").message_id,
        "login-username-required"
    );
    assert_eq!(
        element_text(&rt, "error").as_deref(),
        Some(tr!("login-username-required").as_str())
    );
    server.verify().await;
}

#[tokio::test]
async fn a_plain_http_fallback_asks_before_typing_credentials() {
    let dir = ConfigDir::new("plain-http");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));
    let typed = server
        .uri()
        .strip_prefix("http://")
        .expect("the mock address")
        .to_owned();

    click(&mut rt, "address");
    type_text(&mut rt, &typed);
    click(&mut rt, "connect");
    step_until_for(&mut rt, 30, |rt| rt.state.unencrypted.is_some());

    assert_eq!(rt.state.screen, Screen::SignIn);
    assert_eq!(
        element_text(&rt, "heading").as_deref(),
        Some(tr!("login-unencrypted-title").as_str())
    );
    assert_eq!(
        element_text(&rt, "unencrypted-notice").as_deref(),
        Some(tr!("login-unencrypted-notice").as_str())
    );
    assert!(
        rt.find("username").is_none(),
        "no credentials are typed before the user's say"
    );
    click(&mut rt, "connect-anyway");
    step_until_for(&mut rt, 30, |rt| {
        rt.state.server.is_some() && rt.find("username").is_some()
    });
    assert!(rt.state.unencrypted.is_none());

    click(&mut rt, "use-another-server");
    step_until(&mut rt, |rt| rt.state.screen == Screen::Address);
    assert!(rt.state.server.is_none());
    assert_eq!(rt.state.address.text, typed);
    server.verify().await;
}

#[tokio::test]
async fn quick_connect_shows_the_code_and_signs_in_when_approved() {
    let dir = ConfigDir::new("quick-connect");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    Mock::given(method("GET"))
        .and(path("/QuickConnect/Enabled"))
        .respond_with(ResponseTemplate::new(200).set_body_string("true"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/QuickConnect/Initiate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Authenticated": false,
            "Secret": "qc-secret",
            "Code": "482913"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/QuickConnect/Connect"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Authenticated": true,
            "Secret": "qc-secret",
            "Code": "482913"
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/Users/AuthenticateWithQuickConnect"))
        .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
        .mount(&server)
        .await;
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

    connect(&mut rt, &server.uri());
    click(&mut rt, "quick-connect");
    step_until_for(&mut rt, 30, |rt| {
        element_text(rt, "quick-connect-code").as_deref() == Some("482913")
    });
    assert!(rt.find("quick-connect-cancel").is_some());
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::SignedIn);

    assert_eq!(rt.state.session().expect("the session").client.token(), Some(TOKEN));
    assert!(rt.find("quick-connect-code").is_none());
    assert_no_token(&rt, &["qc-secret"]);
    let requests = server.received_requests().await.expect("the requests");
    for path in [
        "/QuickConnect/Enabled",
        "/QuickConnect/Initiate",
        "/QuickConnect/Connect",
        "/Users/AuthenticateWithQuickConnect",
    ] {
        assert!(
            requests.iter().any(|request| request.url.path() == path),
            "quick connect asked {path}: {:?}",
            requests.iter().map(|request| request.url.path()).collect::<Vec<_>>()
        );
    }
    server.verify().await;
}

#[tokio::test]
async fn cancelling_quick_connect_returns_to_the_credentials_step() {
    let dir = ConfigDir::new("quick-connect-cancel");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    Mock::given(method("GET"))
        .and(path("/QuickConnect/Enabled"))
        .respond_with(ResponseTemplate::new(200).set_body_string("true"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/QuickConnect/Initiate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Authenticated": false,
            "Secret": "qc-secret",
            "Code": "482913"
        })))
        .mount(&server)
        .await;
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

    connect(&mut rt, &server.uri());
    click(&mut rt, "quick-connect");
    step_until_for(&mut rt, 30, |rt| {
        element_text(rt, "quick-connect-code").as_deref() == Some("482913")
    });
    click(&mut rt, "quick-connect-cancel");
    step_until(&mut rt, |rt| rt.find("username").is_some());
    assert_eq!(rt.state.screen, Screen::SignIn);
    assert!(rt.state.quick_connect_code.is_none());
    assert!(rt.state.task.is_none());
    assert!(rt.state.progress.is_none());
    tokio::time::sleep(Duration::from_millis(150)).await;
    let requests = server.received_requests().await.expect("the requests");
    assert!(
        !requests
            .iter()
            .any(|request| request.url.path() == "/QuickConnect/Connect"),
        "the cancelled request stopped polling"
    );
    server.verify().await;
}

fn focused(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.key.as_deref() == Some(key) && element.focused && !element.exiting)
}

#[tokio::test]
async fn a_launch_restore_shows_its_waiting_screen_until_the_session_answers() {
    let dir = ConfigDir::new("restoring-screen");
    let server = MockServer::start().await;
    let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(PUBLIC_INFO)
                .set_delay(Duration::from_millis(150)),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .expect(1)
        .mount(&server)
        .await;
    let saved = saved_sign_in(&dir, server.uri(), Some("saved-token"));

    let config = Config::load();
    let mut rt = runtime(launch_state(&dir, config));
    assert_eq!(rt.state.screen, Screen::Restoring);
    step_until_for(&mut rt, 30, |rt| rt.find("restoring").is_some());
    assert_eq!(
        element_text(&rt, "restoring").as_deref(),
        Some(tr!("login-restoring").as_str())
    );
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::SignedIn);
    assert!(rt.find("restoring").is_none());
    assert_eq!(
        rt.state.session().expect("the restored session").user.name,
        saved.username
    );
    server.verify().await;
}

#[tokio::test]
async fn an_unreachable_launch_restores_itself_when_the_server_answers() {
    let dir = ConfigDir::new("launch-reconnect");
    let server = MockServer::start().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(move |_: &wiremock::Request| {
            if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(503)
            } else {
                ResponseTemplate::new(200).set_body_string(PUBLIC_INFO)
            }
        })
        .expect(2)
        .mount(&server)
        .await;
    let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .expect(1)
        .mount(&server)
        .await;
    let saved = picker_account(server.uri());
    saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("saved-token")]);
    let mut config = Config::load();
    config.server = Some(saved.clone());

    let mut rt = runtime(launch_state(&dir, config));
    step_until_for(&mut rt, 30, |rt| {
        rt.state.error.is_some() && element_text(rt, "status").as_deref() == Some(tr!("login-reconnect").as_str())
    });
    assert_eq!(rt.state.screen, Screen::Address);
    assert_eq!(
        rt.state.error.as_ref().expect("the failure").message_id,
        "shell-error-starting"
    );
    assert!(rt.find("retry").is_none(), "it tries again by itself");

    // The launch's unreachable restore tries again by itself once the server answers.
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::SignedIn);
    assert_eq!(
        rt.state.session().expect("the restored session").client.token(),
        Some("saved-token")
    );
    assert!(rt.state.error.is_none());
    assert!(calls.load(Ordering::SeqCst) >= 2);
    Config::flush_stores();
    server.verify().await;
}

#[tokio::test]
async fn focus_follows_the_sign_in_steps() {
    let dir = ConfigDir::new("focus-steps");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    Mock::given(method("POST"))
        .and(path("/Users/AuthenticateByName"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

    // The address field takes the keyboard at launch, and Enter connects from it.
    step_until_for(&mut rt, 30, |rt| focused(rt, "address"));
    type_text(&mut rt, &server.uri());
    rt.key(KeyEvent::from(Key::Enter));
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::SignIn);
    step_until_for(&mut rt, 30, |rt| focused(rt, "username"));

    // Enter moves from the username to the password, which signs in.
    type_text(&mut rt, "dev");
    rt.key(KeyEvent::from(Key::Enter));
    step_until_for(&mut rt, 30, |rt| focused(rt, "password"));
    type_text(&mut rt, "wrong");
    rt.key(KeyEvent::from(Key::Enter));
    step_until_for(&mut rt, 30, |rt| rt.state.error.is_some());
    assert_eq!(
        rt.state.error.as_ref().expect("the failure").message_id,
        "login-wrong-credentials"
    );
    // A failed sign-in puts the keyboard back in the password field.
    step_until_for(&mut rt, 30, |rt| focused(rt, "password"));
    server.verify().await;

    // A failed probe puts the keyboard back in the address field.
    let failing = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&failing)
        .await;
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));
    step_until_for(&mut rt, 30, |rt| focused(rt, "address"));
    type_text(&mut rt, &failing.uri());
    rt.key(KeyEvent::from(Key::Enter));
    step_until_for(&mut rt, 30, |rt| rt.state.error.is_some());
    step_until_for(&mut rt, 30, |rt| focused(rt, "address"));
}

#[tokio::test]
async fn the_quick_connect_code_copies_and_shows_a_check_mark_for_a_moment() {
    let dir = ConfigDir::new("quick-connect-copy");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    Mock::given(method("GET"))
        .and(path("/QuickConnect/Enabled"))
        .respond_with(ResponseTemplate::new(200).set_body_string("true"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/QuickConnect/Initiate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Authenticated": false,
            "Secret": "qc-secret",
            "Code": "482913"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/QuickConnect/Connect"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "Authenticated": false,
            "Secret": "qc-secret",
            "Code": "482913"
        })))
        .mount(&server)
        .await;
    let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);

    connect(&mut rt, &server.uri());
    click(&mut rt, "quick-connect");
    step_until_for(&mut rt, 30, |rt| {
        element_text(rt, "quick-connect-code").as_deref() == Some("482913")
    });
    assert_eq!(
        element_label(&rt, "copy-code").as_deref(),
        Some(tr!("widget-copy-code").as_str())
    );
    click(&mut rt, "copy-code");
    for _ in 0..10 {
        rt.step_headless(0.02);
    }
    assert_eq!(
        board.text().map(|text| text.to_string()).as_deref(),
        Some("482913"),
        "the copy button put the code on the clipboard"
    );
    assert_eq!(
        element_label(&rt, "copy-code").as_deref(),
        Some(tr!("widget-copied").as_str())
    );
    let started = Instant::now();
    loop {
        rt.step_headless(0.05);
        if element_label(&rt, "copy-code").as_deref() == Some(tr!("widget-copy-code").as_str()) {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "now={} until={} label={:?}",
            rt.state.now,
            rt.state.code_copied_until,
            element_label(&rt, "copy-code")
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    server.verify().await;
}

#[tokio::test]
async fn a_newer_release_shows_the_update_notice_and_its_account_menu_row() {
    struct UpdateEnv;
    impl Drop for UpdateEnv {
        fn drop(&mut self) {
            // SAFETY: the test holds the crate-wide config guard for its duration.
            unsafe { std::env::remove_var("TABBYFIN_UPDATE_URL") };
        }
    }

    let dir = ConfigDir::new("update-notice");
    let server = MockServer::start().await;
    mount_probe(&server).await;
    let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/release"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v99.0.0",
            "html_url": "https://example.invalid/release",
            "draft": false,
            "prerelease": false
        })))
        .mount(&server)
        .await;
    saved_sign_in(&dir, server.uri(), Some("saved-token"));
    let _guard = UpdateEnv;
    // SAFETY: the test holds the crate-wide config guard for its duration.
    unsafe { std::env::set_var("TABBYFIN_UPDATE_URL", format!("{}/release", server.uri())) };

    let config = Config::load();
    let mut rt = runtime(launch_state(&dir, config));
    step_until_for(&mut rt, 30, |rt| rt.state.screen == Screen::SignedIn);
    step_until_for(&mut rt, 30, |rt| rt.state.update.is_some());

    let message = tr!(
        "shell-update-message",
        version = "99.0.0",
        current = env!("CARGO_PKG_VERSION")
    );
    step_until_for(&mut rt, 30, |rt| {
        rt.find("toast-0").is_some()
            && rt
                .elements()
                .iter()
                .any(|element| element.text.as_deref() == Some(message.as_str()))
    });
    open_menu(&mut rt);
    assert_eq!(
        element_label(&rt, "account-update").as_deref(),
        Some(tr!("shell-update-title").as_str())
    );
    server.verify().await;
}
