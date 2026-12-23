//! What a shell's tests sign in to: a server answering with the captured fixtures
//! (`crates/jellyfin/tests/fixtures/12.2`) through `wiremock`, a session on it, and a config
//! directory of the test's own.

use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use jellyfin::Client;
use jellyfin::models::{AuthenticationResult, PublicSystemInfo};
use serde::de::DeserializeOwned;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::runtime;
use crate::session::{self, Session};

/// The fixtures' server version: 12.2, the one the app is developed against.
const FIXTURES: &str = "12.2";

/// The token [`session`] signs in with, as `authenticate.json` has it.
pub const TOKEN: &str = "00000000000000000000000000000000";

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../jellyfin/tests/fixtures")
        .join(FIXTURES)
        .join(format!("{name}.json"))
}

/// A captured server response, as text.
pub fn fixture_text(name: &str) -> String {
    let path = fixture_path(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// A captured server response, parsed into the client's model.
pub fn fixture_json<T: DeserializeOwned>(name: &str) -> T {
    serde_json::from_str(&fixture_text(name)).unwrap_or_else(|err| panic!("{name}.json: {err}"))
}

/// Waits for `future` without needing a runtime context of the test's own: it runs on the
/// app's tokio runtime, as the UI's work does, and the test thread waits for the answer.
pub fn block_on<F>(future: F) -> F::Output
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let (send, receive) = std::sync::mpsc::channel();
    runtime::detach(async move {
        let _ = send.send(future.await);
    });
    receive.recv().expect("the runtime answered")
}

/// The one config directory tests may use at a time. Held for the whole test: while it lives,
/// `TABBYFIN_CONFIG_DIR` points at its temporary directory, and on drop the directory goes.
///
/// Declare it *before* the harness: the services and pages read the config again as they're
/// dropped (the volume is saved with playback's end).
pub struct ConfigDir {
    _serial: MutexGuard<'static, ()>,
    dir: PathBuf,
}

static CONFIG_DIR: Mutex<()> = Mutex::new(());

thread_local! {
    /// Whether this thread holds the [`ConfigDir`]. The environment variable is the process's,
    /// so it can't tell a test that holds one from one running beside the holder.
    static HOLDS_CONFIG_DIR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl ConfigDir {
    pub fn new(name: &str) -> Self {
        let serial = CONFIG_DIR.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = std::env::temp_dir().join(format!("tabbyfin-ui-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temporary config directory");
        // SAFETY: every test that reads the config holds this guard for as long as the variable
        // is set, and no background thread reads it in between.
        unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
        HOLDS_CONFIG_DIR.with(|holds| holds.set(true));
        Self { _serial: serial, dir }
    }
}

/// Sessions stopped but still finishing in the background, which ends with saving the volume.
static SAVING: AtomicUsize = AtomicUsize::new(0);

/// One of them. A [`ConfigDir`] waits for them all before it goes: a save landing later would be
/// in the next test's directory, or in the developer's own config.
pub(crate) struct Saving;

impl Saving {
    pub(crate) fn new() -> Self {
        SAVING.fetch_add(1, Ordering::SeqCst);
        Self
    }

    /// Whether a save would land in a test's directory rather than the developer's own config.
    pub(crate) fn has_config_dir(&self) -> bool {
        std::env::var_os("TABBYFIN_CONFIG_DIR").is_some()
    }
}

impl Drop for Saving {
    fn drop(&mut self) {
        SAVING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Fails a test that is about to build services without a [`ConfigDir`]: they load and save the
/// config, which would otherwise be the developer's own. It asks the calling thread, which is the
/// test's own: the variable would be set whenever any other test holds a directory.
#[track_caller]
pub fn assert_config_dir() {
    assert!(
        HOLDS_CONFIG_DIR.with(std::cell::Cell::get),
        "this test builds Services without a ConfigDir: declare `let _config = ConfigDir::new(..)` first"
    );
}

impl Drop for ConfigDir {
    fn drop(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while SAVING.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        tabbyfin_core::config::Config::flush_stores();
        HOLDS_CONFIG_DIR.with(|holds| holds.set(false));
        // SAFETY: see `new`; the guard is still held here.
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A mocked server answering with the captured fixtures. `Arc` because setting up a mock hands
/// the server to the test's runtime, and wiremock's server has no `Clone`.
pub struct FixtureServer {
    pub mock: std::sync::Arc<MockServer>,
}

impl FixtureServer {
    pub fn start() -> Self {
        Self {
            mock: std::sync::Arc::new(block_on(MockServer::start())),
        }
    }

    pub fn uri(&self) -> String {
        self.mock.uri()
    }

    /// Answers `route` with fixture `name`, whatever the request.
    pub fn json(&self, http_method: &'static str, route: &'static str, name: &str) {
        self.respond(
            http_method,
            route,
            ResponseTemplate::new(200).set_body_string(fixture_text(name)),
        )
    }

    /// Answers `route` with `body`: a response the fixtures only hold inside another one, such
    /// as an episode out of a season's list.
    pub fn json_value(&self, http_method: &'static str, route: &'static str, body: &serde_json::Value) {
        self.respond(
            http_method,
            route,
            ResponseTemplate::new(200).set_body_string(body.to_string()),
        )
    }

    /// Answers `route` with `body`, only for requests whose query has `key=value`: one of the
    /// several requests a page makes to the same route. Mount the specific answers before any
    /// general one.
    pub fn json_value_for_query(
        &self,
        http_method: &'static str,
        route: &'static str,
        key: &'static str,
        value: &'static str,
        body: &serde_json::Value,
    ) {
        let template = ResponseTemplate::new(200)
            .set_body_string(body.to_string())
            .insert_header("content-type", "application/json");
        let mock = self.mock.clone();
        block_on(async move {
            Mock::given(method(http_method))
                .and(path(route))
                .and(wiremock::matchers::query_param(key, value))
                .respond_with(template)
                .mount(&mock)
                .await;
        });
    }

    /// Answers `route` with `body` after `delay`: a state that shows while the answer is on its
    /// way.
    pub fn json_delayed(
        &self,
        http_method: &'static str,
        route: &'static str,
        body: &serde_json::Value,
        delay: Duration,
    ) {
        self.respond(
            http_method,
            route,
            ResponseTemplate::new(200)
                .set_body_string(body.to_string())
                .set_delay(delay),
        )
    }

    /// Answers the first request to `route` with `body`, and the ones after it by whatever else
    /// is mounted there: an item before and after the server's refresh adds a stream to it.
    /// Mount this before the answer for the rest.
    pub fn json_once(&self, http_method: &'static str, route: &'static str, body: &serde_json::Value) {
        let template = ResponseTemplate::new(200)
            .set_body_string(body.to_string())
            .insert_header("content-type", "application/json");
        let mock = self.mock.clone();
        block_on(async move {
            Mock::given(method(http_method))
                .and(path(route))
                .respond_with(template)
                .up_to_n_times(1)
                .mount(&mock)
                .await;
        });
    }

    /// Answers `route` with `body`, only for requests whose query has `key=value`, `delay` after
    /// the request arrives: one of the several requests a page makes to the same route, still on
    /// its way while the test does something else.
    pub fn json_value_for_query_after(
        &self,
        http_method: &'static str,
        route: &'static str,
        key: &'static str,
        value: &'static str,
        body: &serde_json::Value,
        delay: Duration,
    ) {
        let template = ResponseTemplate::new(200)
            .set_body_string(body.to_string())
            .insert_header("content-type", "application/json")
            .set_delay(delay);
        let mock = self.mock.clone();
        block_on(async move {
            Mock::given(method(http_method))
                .and(path(route))
                .and(wiremock::matchers::query_param(key, value))
                .respond_with(template)
                .mount(&mock)
                .await;
        });
    }

    /// Answers `route` with fixture `name`, only for a request whose JSON body has `body`'s
    /// fields: a sign-in mock that only matches the credentials the test typed.
    pub fn json_for_body(&self, http_method: &'static str, route: &'static str, name: &str, body: serde_json::Value) {
        let template = ResponseTemplate::new(200).set_body_string(fixture_text(name));
        let mock = self.mock.clone();
        block_on(async move {
            Mock::given(method(http_method))
                .and(path(route))
                .and(wiremock::matchers::body_partial_json(body))
                .respond_with(template)
                .mount(&mock)
                .await;
        });
    }

    /// Answers `route` with the file at `path`, as `content_type`: an image for a mockup, where
    /// the fixtures only carry blurhashes.
    pub fn file(&self, http_method: &'static str, route: &'static str, path: &str, content_type: &str) {
        let body = std::fs::read(path).unwrap_or_else(|err| panic!("{path}: {err}"));
        self.respond(
            http_method,
            route,
            ResponseTemplate::new(200).set_body_raw(body, content_type),
        )
    }

    /// Answers `route` with `body` from now on, over whatever answered it before.
    pub fn json_value_now(&self, http_method: &'static str, route: &'static str, body: &serde_json::Value) {
        let mock = self.mock.clone();
        let body = body.to_string();
        block_on(async move {
            Mock::given(method(http_method))
                .and(path(route))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_string(body)
                        .insert_header("content-type", "application/json"),
                )
                .with_priority(1)
                .mount(&mock)
                .await;
        });
    }

    /// Answers `route` with a bare status, e.g. a 401 for a wrong password.
    pub fn status(&self, http_method: &'static str, route: &'static str, status: u16) {
        self.respond(http_method, route, ResponseTemplate::new(status))
    }

    /// Answers `route` with a bare status from now on, over whatever answered it before.
    pub fn status_now(&self, http_method: &'static str, route: &'static str, status: u16) {
        let mock = self.mock.clone();
        block_on(async move {
            Mock::given(method(http_method))
                .and(path(route))
                .respond_with(ResponseTemplate::new(status))
                .with_priority(1)
                .mount(&mock)
                .await;
        });
    }

    /// [`FixtureServer::json_value`], answering `delay` after the request arrives.
    pub fn json_value_after(
        &self,
        http_method: &'static str,
        route: &'static str,
        body: &serde_json::Value,
        delay: Duration,
    ) {
        self.respond(
            http_method,
            route,
            ResponseTemplate::new(200)
                .set_body_string(body.to_string())
                .set_delay(delay),
        )
    }

    /// [`FixtureServer::status`], answering `delay` after the request arrives: a request still
    /// out while the test does something else.
    pub fn status_after(&self, http_method: &'static str, route: &'static str, status: u16, delay: Duration) {
        self.respond(http_method, route, ResponseTemplate::new(status).set_delay(delay))
    }

    fn respond(&self, http_method: &'static str, route: &'static str, template: ResponseTemplate) {
        let mock = self.mock.clone();
        block_on(async move {
            Mock::given(method(http_method))
                .and(path(route))
                .respond_with(template.insert_header("content-type", "application/json"))
                .mount(&mock)
                .await;
        });
    }

    /// The JSON bodies of every `http_method` request to `route` served, in order.
    pub fn bodies(&self, http_method: &str, route: &str) -> Vec<serde_json::Value> {
        let mock = self.mock.clone();
        let requests = block_on(async move { mock.received_requests().await.unwrap_or_default() });
        requests
            .iter()
            .filter(|request| request.method.as_str() == http_method && request.url.path() == route)
            .map(|request| serde_json::from_slice(&request.body).expect("a JSON body"))
            .collect()
    }

    /// The query string of every `http_method` request to `route` served, in order.
    pub fn queries(&self, http_method: &str, route: &str) -> Vec<String> {
        let mock = self.mock.clone();
        let requests = block_on(async move { mock.received_requests().await.unwrap_or_default() });
        requests
            .iter()
            .filter(|request| request.method.as_str() == http_method && request.url.path() == route)
            .map(|request| request.url.query().unwrap_or_default().to_owned())
            .collect()
    }

    /// How many `http_method` requests to `route` were served.
    pub fn requests(&self, http_method: &str, route: &str) -> usize {
        let mock = self.mock.clone();
        let requests = block_on(async move { mock.received_requests().await.unwrap_or_default() });
        requests
            .iter()
            .filter(|request| request.method.as_str() == http_method && request.url.path() == route)
            .count()
    }

    /// The `sortBy` of every `/Items` request served, in order.
    pub fn sorts_requested(&self) -> Vec<String> {
        let mock = self.mock.clone();
        let requests = block_on(async move { mock.received_requests().await.unwrap_or_default() });
        requests
            .iter()
            .filter(|request| request.url.path() == "/Items")
            .filter_map(|request| {
                request
                    .url
                    .query_pairs()
                    .find(|(key, _)| key == "sortBy")
                    .map(|(_, value)| value.into_owned())
            })
            .collect()
    }
}

/// A signed-in session on `server`: the token and user from `authenticate.json` and the
/// server's `public_info.json`, so the services see what a real sign-in gives them.
pub fn session(server: &FixtureServer) -> Session {
    let auth: AuthenticationResult = fixture_json("authenticate");
    let info: PublicSystemInfo = fixture_json("public_info");
    let client = Client::new(&server.uri(), session::client_info("ui-tests"))
        .expect("the mock server's URL")
        .with_token(TOKEN);
    Session {
        client,
        user: auth.user,
        server: info,
    }
}
