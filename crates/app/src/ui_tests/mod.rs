//! The UI tests: Rune driven headless (no window, no GPU), the captured fixtures served by
//! wiremock, and behaviour asserted on the accessibility tree — the same oracle the egui suite
//! used, through Rune's runtime instead of egui_kittest. The suite is being rewritten onto
//! this harness page by page; ConfigDir moved first because unit tests across the crate
//! already depend on it.

use std::future::Future;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use jellyfin::Client;
use jellyfin::models::{AuthenticationResult, PublicSystemInfo};
use serde::de::DeserializeOwned;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, PointerButton, Runtime, TouchPhase};

use crate::app::State;
use crate::config::Config;
use crate::nav::{NavRequest, Route};
use crate::runtime;
use crate::services::Services;
use crate::session::{self, Session};
use crate::views::shell::Shell;

pub mod dialogs;
pub mod downloads;
pub mod favorites;
pub mod home;
pub mod item;
pub mod library;
pub mod login;
pub mod menus;
pub mod person;
pub mod player;
pub mod queue;
pub mod settings;
pub mod shell;
pub mod states;
pub mod subtitle_search;
pub mod subtitle_sync;
pub mod toasts;
pub mod touch;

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
        HOLDS_CONFIG_DIR.with(|holds| holds.set(false));
        // SAFETY: see `new`; the guard is still held here.
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const FIXTURES: &str = "12.2";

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
fn block_on<F>(future: F) -> F::Output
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

/// A mocked server answering with the captured fixtures. `Arc` because setting up a mock hands
/// the server to the test's runtime, and wiremock's server has no `Clone`.
pub struct FixtureServer {
    mock: std::sync::Arc<MockServer>,
}

#[allow(dead_code)]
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

    /// [`FixtureServer::json`] for a route built from an id: the string is leaked, which is
    /// fine for a test's server.
    pub fn json_owned(&self, http_method: &'static str, route: String, name: &str) {
        self.json(http_method, Box::leak(route.into_boxed_str()), name)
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
    #[cfg(feature = "mockup")]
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

/// How long a test waits for a server answer or a page before it fails.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// One harness frame: the app's poll (services tick, shell page poll, nav) runs inside
/// 'Runtime::frame', then pending input routes, then the view commits.
const DT: f64 = 1.0 / 60.0;

/// The app under test, headless: Rune's 'Runtime' built from the app's own 'AppSpec' parts
/// (fonts, setup, poll) plus its 'on_key_capture', so keys take exactly the path the shell
/// routes in the windowed app. The old egui suite's single-page harness is gone: pages are
/// reached the way the app reaches them, by nav requests on the state or by the keys and
/// clicks that queue them, and assertions read the AccessKit tree Rune builds.
pub struct AppHarness {
    rt: Runtime<State>,
}

#[allow(dead_code)]
impl AppHarness {
    /// A desktop window, landscape: the old desktop harness's size.
    pub const DESKTOP: (f32, f32) = (1280.0, 800.0);
    /// A phone in points, as the old touch harness sized it.
    pub const PHONE: (f32, f32) = (369.0, 760.0);

    fn build(state: State, size: (f32, f32), touch: bool, dark: bool) -> Self {
        assert_config_dir();
        let spec: AppSpec<State> = AppSpec {
            fonts: crate::FONTS,
            families: ("Inter", "IBM Plex Mono"),
            setup: Some(crate::app::setup),
            poll: Some(crate::app::poll),
            ..AppSpec::new(
                "Tabbyfin",
                size,
                || unreachable!("the state comes from App::init below"),
                crate::app::view,
            )
        };
        let mut rt = App::new(spec)
            .on_key_capture(crate::app::on_key_capture)
            .media_keys()
            .init(move || state)
            .headless_runtime(size, Env::new(dark, 1.0));
        if touch {
            rt.set_touch_controls(true);
        }
        rt.frame(0.0);
        Self { rt }
    }

    /// The config a harness state starts from: the update check off (there is no network
    /// behind wiremock), saved into the test's own config directory as every test's is.
    fn test_config() -> Config {
        let mut config = Config::load();
        config.check_for_updates = Some(false);
        let _ = config.save();
        config
    }

    fn signed_in_state(server: &FixtureServer, config: Config, online: bool) -> State {
        State::for_test_signed_in(
            session(server),
            config,
            std::sync::Arc::new(std::sync::Mutex::new(None)),
            online,
        )
    }

    /// Signed in on 'server' at 'AppHarness::DESKTOP'.
    pub fn signed_in(server: &FixtureServer) -> Self {
        Self::signed_in_sized(server, Self::DESKTOP)
    }

    /// Signed in on 'server' in a window of 'size'.
    pub fn signed_in_sized(server: &FixtureServer, size: (f32, f32)) -> Self {
        let state = Self::signed_in_state(server, Self::test_config(), true);
        Self::build(state, size, false, true)
    }

    /// Signed in offline on 'server' (the downloads-only shell).
    pub fn signed_in_offline(server: &FixtureServer) -> Self {
        let state = Self::signed_in_state(server, Self::test_config(), false);
        Self::build(state, Self::DESKTOP, false, true)
    }

    /// Signed in on 'server' with 'config' as the state's config (for a test that seeds the
    /// config file first and wants the state to carry the same values).
    pub fn signed_in_with(server: &FixtureServer, config: Config, size: (f32, f32)) -> Self {
        let state = Self::signed_in_state(server, config, true);
        Self::build(state, size, false, true)
    }

    /// Signed in on 'server' with the session tweaked first (a subtitle-management policy
    /// for the subtitle search tests).
    pub fn signed_in_as(server: &FixtureServer, tweak: impl FnOnce(&mut Session)) -> Self {
        let mut session = session(server);
        tweak(&mut session);
        let state = State::for_test_signed_in(
            session,
            Self::test_config(),
            std::sync::Arc::new(std::sync::Mutex::new(None)),
            true,
        );
        Self::build(state, Self::DESKTOP, false, true)
    }

    /// A phone window with touch controls, signed in on 'server'.
    pub fn phone(server: &FixtureServer) -> Self {
        let state = Self::signed_in_state(server, Self::test_config(), true);
        Self::build(state, Self::PHONE, true, true)
    }

    /// The state 'make' builds, in a window of 'size': the sign-in form (config with no
    /// server), or a restore (config with one, token seeded by the test).
    pub fn from_state(make: impl FnOnce() -> State + 'static, size: (f32, f32)) -> Self {
        Self::build(make(), size, false, true)
    }

    /// The sign-in form for 'config' (no saved server in it).
    pub fn sign_in(config: Config) -> Self {
        Self::sign_in_sized(config, Self::DESKTOP)
    }

    /// The sign-in form for 'config' in a window of 'size'.
    pub fn sign_in_sized(config: Config, size: (f32, f32)) -> Self {
        let state = State::new(config, std::sync::Arc::new(std::sync::Mutex::new(None)));
        Self::build(state, size, false, true)
    }

    /// The top page's title (its route's name): which page is on top, for assertions.
    pub fn top_title(&self) -> Option<String> {
        self.shell().top().map(|page| page.title())
    }

    /// Whether the player page is showing.
    pub fn is_player(&self) -> bool {
        self.shell().is_player()
    }

    /// Whether touch controls are reported (the phone layout).
    pub fn set_touch(&mut self, touch: bool) {
        self.rt.set_touch_controls(touch);
        self.frame();
    }

    /// One frame.
    pub fn frame(&mut self) {
        self.rt.frame(DT);
    }

    /// 'n' frames.
    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    /// Steps frames until 'done' holds, sleeping between them so a request has time to
    /// answer on the app's runtime.
    #[track_caller]
    pub fn step_until(&mut self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(
                start.elapsed() < TIMEOUT,
                "timed out waiting for {what}; labels now: {:?}",
                self.all_names()
            );
            self.frame();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Steps frames until a node named 'name' is drawn.
    #[track_caller]
    pub fn wait_for_label(&mut self, name: &str) {
        self.step_until(name, |h| h.has_label(name));
    }

    /// Steps frames until a node's name contains 'sub'.
    #[track_caller]
    pub fn wait_for_label_contains(&mut self, sub: &str) {
        self.step_until(sub, |h| h.has_label_contains(sub));
    }

    /// Steps frames until a 'role' node named 'name' is drawn.
    #[track_caller]
    pub fn wait_for_role_label(&mut self, role: &str, name: &str) {
        self.step_until(name, |h| h.has_role_label(role, name));
    }

    /// The app state.
    pub fn state(&self) -> &State {
        &self.rt.state
    }

    /// The app state, mutably (push a nav request, start a test playback).
    pub fn state_mut(&mut self) -> &mut State {
        &mut self.rt.state
    }

    /// The signed-in session's services.
    pub fn services(&self) -> &Services {
        &self.state().signed_in().services
    }

    /// The signed-in session's services, mutably.
    pub fn services_mut(&mut self) -> &mut Services {
        &mut self.state_mut().signed_in_mut().services
    }

    /// The signed-in shell.
    pub fn shell(&self) -> &Shell {
        &self.state().signed_in().shell
    }

    /// The signed-in shell, mutably.
    pub fn shell_mut(&mut self) -> &mut Shell {
        &mut self.state_mut().signed_in_mut().shell
    }

    /// Whether the signed-in screen is up.
    pub fn is_signed_in(&self) -> bool {
        self.state().screen_is_signed_in()
    }

    /// Whether the sign-in form is up.
    pub fn is_sign_in(&self) -> bool {
        self.state().screen_is_sign_in()
    }

    /// Pushes 'route' the way a page or button does (a nav request); the next frame's poll
    /// applies it.
    pub fn push(&mut self, route: Route) {
        self.state_mut().nav.push(NavRequest::Push(route));
        self.frame();
    }

    /// A key press with modifiers, through the app's capture hook as the window routes it.
    pub fn press_mods(&mut self, mods: Mods, key: Key) {
        let event = KeyEvent { key: key.clone(), mods };
        self.rt.key(event.clone());
        self.frame();
        self.rt.key_up(event);
    }

    /// A key press.
    pub fn press(&mut self, key: Key) {
        self.press_mods(Mods::default(), key);
    }

    /// A typed character press (the bindings read characters, not physical keys).
    pub fn press_char(&mut self, c: char) {
        let mods = Mods {
            shift: c.is_uppercase(),
            ..Mods::default()
        };
        self.press_mods(mods, Key::Text(c.to_string()));
    }

    /// Types 'text' character by character, as a focused field or the letter jump hears it.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.press_char(c);
        }
    }

    pub fn right(&mut self) {
        self.press(Key::Right);
    }
    pub fn left(&mut self) {
        self.press(Key::Left);
    }
    pub fn up(&mut self) {
        self.press(Key::Up);
    }
    pub fn down(&mut self) {
        self.press(Key::Down);
    }
    pub fn enter(&mut self) {
        self.press(Key::Enter);
    }
    pub fn escape(&mut self) {
        self.press(Key::Escape);
    }
    pub fn backspace(&mut self) {
        self.press(Key::Backspace);
    }
    pub fn delete(&mut self) {
        self.press(Key::Delete);
    }
    pub fn space(&mut self) {
        self.press(Key::Text(" ".into()));
    }

    /// Tab, with Shift when 'shift'.
    pub fn tab(&mut self, shift: bool) {
        let mods = Mods {
            shift,
            ..Mods::default()
        };
        self.press_mods(mods, Key::Tab);
    }

    /// A press and release at '(x, y)', then a frame.
    pub fn click_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.frame();
    }

    /// Clicks the element keyed 'key' (Rune settles its animation first, as a reader's
    /// click would land once it stops).
    #[track_caller]
    pub fn click_key(&mut self, key: &str) {
        self.rt.click(key);
    }

    /// Clicks the centre of the first node named 'name'.
    #[track_caller]
    pub fn click_label(&mut self, name: &str) {
        let bounds = self
            .bounds_of("", name)
            .unwrap_or_else(|| panic!("no node named {name:?}; labels now: {:?}", self.all_names()));
        self.click_at(bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5);
    }

    /// Clicks the centre of the first node whose name contains 'sub'.
    #[track_caller]
    pub fn click_label_contains(&mut self, sub: &str) {
        let bounds = self
            .bounds_of_contains(sub)
            .unwrap_or_else(|| panic!("no node containing {sub:?}; labels now: {:?}", self.all_names()));
        self.click_at(bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5);
    }

    /// Clicks the centre of the first 'role' node named 'name'.
    #[track_caller]
    pub fn click_role_label(&mut self, role: &str, name: &str) {
        let bounds = self
            .bounds_of(role, name)
            .unwrap_or_else(|| panic!("no {role} node named {name:?}; labels now: {:?}", self.all_names()));
        self.click_at(bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5);
    }

    /// A secondary press and release at '(x, y)' (a right-click, a card's context menu).
    pub fn right_click_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.button_down(x, y, PointerButton::Secondary);
        self.rt.button_up(x, y, PointerButton::Secondary);
        self.frame();
    }

    /// Right-clicks the centre of the first 'role' node named 'name'.
    #[track_caller]
    pub fn right_click_role_label(&mut self, role: &str, name: &str) {
        let bounds = self
            .bounds_of(role, name)
            .unwrap_or_else(|| panic!("no {role} node named {name:?}; labels now: {:?}", self.all_names()));
        self.right_click_at(bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5);
    }

    /// Hovers '(x, y)' and draws a frame.
    pub fn hover_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.frame();
    }

    /// A wheel over the window's middle, 'dy' points (negative scrolls down, as Rune's
    /// wheel reports it), then frames for the glide.
    pub fn wheel(&mut self, dy: f32) {
        let (x, y) = (self.rt.window_viewport().0 * 0.5, self.rt.window_viewport().1 * 0.5);
        self.rt.pointer_move(x, y);
        self.rt.wheel(x, y, dy);
        self.frames(12);
    }

    /// A finger down at '(x, y)' (finger 0), then a frame.
    pub fn touch_down(&mut self, x: f32, y: f32) {
        self.rt.touch(0, TouchPhase::Started, x, y, self.rt.clock());
        self.frame();
    }

    /// The finger up at '(x, y)', then a frame.
    pub fn touch_up(&mut self, x: f32, y: f32) {
        self.rt.touch(0, TouchPhase::Ended, x, y, self.rt.clock());
        self.frame();
    }

    /// Drags a finger from '(x, y)' by '(dx, dy)' in steps (a scroll pan), then lifts it.
    pub fn touch_drag(&mut self, x: f32, y: f32, dx: f32, dy: f32) {
        self.rt.touch(0, TouchPhase::Started, x, y, self.rt.clock());
        for step in 1..=5 {
            let t = step as f32 / 5.0;
            self.rt
                .touch(0, TouchPhase::Moved, x + dx * t, y + dy * t, self.rt.clock());
            self.frame();
        }
        self.rt.touch(0, TouchPhase::Ended, x + dx, y + dy, self.rt.clock());
        self.frame();
    }

    /// Holds a finger at '(x, y)' past the long-press, then lifts it: the card-menu path.
    pub fn long_press_at(&mut self, x: f32, y: f32) {
        self.touch_down(x, y);
        self.frames(40);
        self.touch_up(x, y);
    }

    /// The whole AccessKit tree as nested JSON (role, key, name, states, bounds, children).
    pub fn tree(&self) -> serde_json::Value {
        self.rt.accessibility_json()
    }

    /// Every node flattened, in tree order.
    fn nodes(&self) -> Vec<serde_json::Value> {
        fn walk(node: &serde_json::Value, out: &mut Vec<serde_json::Value>) {
            out.push(node.clone());
            if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
                for child in children {
                    walk(child, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.tree(), &mut out);
        out
    }

    fn find_node(&self, role: &str, name: &str) -> Option<serde_json::Value> {
        self.nodes().into_iter().find(|node| {
            (role.is_empty() || node.get("role").and_then(|r| r.as_str()) == Some(role))
                && node.get("name").and_then(|n| n.as_str()) == Some(name)
        })
    }

    /// Whether any node is named 'name' (a label's text, or a control's computed name).
    pub fn has_label(&self, name: &str) -> bool {
        self.find_node("", name).is_some()
    }

    /// Whether any node's name contains 'sub'.
    pub fn has_label_contains(&self, sub: &str) -> bool {
        self.nodes().iter().any(|node| {
            node.get("name")
                .and_then(|n| n.as_str())
                .is_some_and(|name| name.contains(sub))
        })
    }

    /// Whether a 'role' node named 'name' is drawn.
    pub fn has_role_label(&self, role: &str, name: &str) -> bool {
        self.find_node(role, name).is_some()
    }

    /// How many 'role' nodes named 'name' are drawn.
    pub fn role_label_count(&self, role: &str, name: &str) -> usize {
        self.nodes()
            .iter()
            .filter(|node| {
                node.get("role").and_then(|r| r.as_str()) == Some(role)
                    && node.get("name").and_then(|n| n.as_str()) == Some(name)
            })
            .count()
    }

    /// The names of every 'role' node, in tree order.
    pub fn labels(&self, role: &str) -> Vec<String> {
        self.nodes()
            .iter()
            .filter(|node| node.get("role").and_then(|r| r.as_str()) == Some(role))
            .filter_map(|node| node.get("name").and_then(|n| n.as_str()).map(str::to_owned))
            .collect()
    }

    /// Every node's name, in tree order (for a failure message).
    pub fn all_names(&self) -> Vec<String> {
        self.nodes()
            .iter()
            .filter_map(|node| node.get("name").and_then(|n| n.as_str()).map(str::to_owned))
            .collect()
    }

    /// The first 'role' node named 'name', as JSON (bounds, states, value).
    pub fn node(&self, role: &str, name: &str) -> Option<serde_json::Value> {
        self.find_node(role, name)
    }

    /// Bounds '[x, y, w, h]' of the first node whose name contains 'sub'.
    pub fn bounds_of_contains(&self, sub: &str) -> Option<[f32; 4]> {
        let node = self.nodes().into_iter().find(|node| {
            node.get("name")
                .and_then(|n| n.as_str())
                .is_some_and(|name| name.contains(sub))
        })?;
        let bounds = node.get("bounds")?.as_array()?;
        Some([
            bounds[0].as_f64()? as f32,
            bounds[1].as_f64()? as f32,
            bounds[2].as_f64()? as f32,
            bounds[3].as_f64()? as f32,
        ])
    }

    /// Bounds '[x, y, w, h]' of the first node named 'name' (any role when 'role' is empty).
    pub fn bounds_of(&self, role: &str, name: &str) -> Option<[f32; 4]> {
        let node = self.find_node(role, name)?;
        let bounds = node.get("bounds")?.as_array()?;
        Some([
            bounds[0].as_f64()? as f32,
            bounds[1].as_f64()? as f32,
            bounds[2].as_f64()? as f32,
            bounds[3].as_f64()? as f32,
        ])
    }

    /// The states ("focused", "checked", "selected", ...) of the first 'role' node named 'name'.
    pub fn states_of(&self, role: &str, name: &str) -> Vec<String> {
        self.find_node(role, name)
            .and_then(|node| node.get("states").and_then(|s| s.as_array()).cloned())
            .map(|states| {
                states
                    .iter()
                    .filter_map(|state| state.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether the first 'role' node named 'name' carries 'state'.
    pub fn has_state(&self, role: &str, name: &str, state: &str) -> bool {
        self.states_of(role, name).iter().any(|s| s == state)
    }

    /// The value of the first 'role' node named 'name'.
    pub fn value_of(&self, role: &str, name: &str) -> Option<String> {
        self.find_node(role, name)?
            .get("value")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    }

    /// The key of the element holding the keyboard focus, if it has one.
    pub fn focused_key(&self) -> Option<String> {
        self.rt.presented_focus_key().map(str::to_owned)
    }

    /// Whether a text field holds the keyboard focus.
    pub fn has_focus(&self) -> bool {
        self.rt.has_focus()
    }

    /// The text a keyed text field shows, if it is drawn.
    pub fn element_text(&self, key: &str) -> Option<String> {
        // The keyed node, or the text node inside it: kit fields key the outer box with
        // `key` and their editor inside it, so match by path segment as well.
        self.rt
            .elements()
            .into_iter()
            .find(|element| {
                element.text.is_some()
                    && (element.key.as_deref() == Some(key) || element.path.split('/').any(|seg| seg == key))
            })
            .and_then(|element| element.text)
    }

    /// Whether the element keyed 'key' holds the keyboard focus.
    pub fn element_focused(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|element| {
            element.focused && (element.key.as_deref() == Some(key) || element.path.split('/').any(|seg| seg == key))
        })
    }

    /// The presented rect '[x, y, w, h]' of the element keyed 'key'.
    pub fn presented_rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt.presented(key).map(|(rect, _opacity)| rect)
    }

    /// How many nodes' names contain 'sub'.
    pub fn count_label_contains(&self, sub: &str) -> usize {
        self.nodes()
            .iter()
            .filter(|node| {
                node.get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|name| name.contains(sub))
            })
            .count()
    }

    /// Whether any node's value is 'value' (a picker showing its choice).
    pub fn has_value(&self, value: &str) -> bool {
        self.nodes()
            .iter()
            .any(|node| node.get("value").and_then(|v| v.as_str()) == Some(value))
    }

    /// The label (or key) of the element holding the keyboard focus, if any.
    pub fn focused_name(&self) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .map(|element| element.label.or(element.key).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The home server's answers, as the old suite's home harness mounted them.
    pub fn home_server() -> FixtureServer {
        let server = FixtureServer::start();
        server.json("GET", "/UserViews", "user_views");
        server.json("GET", "/UserItems/Resume", "resume");
        server.json("GET", "/Shows/NextUp", "next_up");
        server.json("GET", "/Items/Latest", "latest");
        server.json("GET", "/Items", "items_movies");
        server.json("GET", "/Items/Filters", "item_filters");
        server
    }

    #[test]
    fn signed_in_home_loads() {
        let _config = ConfigDir::new("smoke-home");
        let server = home_server();
        let mut h = AppHarness::signed_in(&server);
        h.wait_for_label("Continue Watching");
        assert!(h.is_signed_in());
    }

    #[test]
    fn sign_in_form_shows() {
        let _config = ConfigDir::new("smoke-login");
        let server = FixtureServer::start();
        server.json("GET", "/System/Info/Public", "public_info");
        let config = Config {
            check_for_updates: Some(false),
            device_id: "ui-test-device".into(),
            ..Config::default()
        };
        config.save().expect("the test config saves");
        let mut h = AppHarness::sign_in(config);
        h.frames(3);
        assert!(h.is_sign_in(), "labels: {:?}", h.all_names());
        assert!(
            h.has_label("Connect") || h.has_label_contains("Connect"),
            "labels: {:?}",
            h.all_names()
        );
    }
}
