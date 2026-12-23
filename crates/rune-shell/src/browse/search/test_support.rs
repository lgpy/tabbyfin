//! The signed-in fixture server and headless runtime shared by the search, favorites and person
//! page tests.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune::{Env, Key, KeyEvent};
use serde_json::{Value, json};
use tabbyfin_core::config::Config;
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::session::Session;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::credentials::{FileOnlyStore, KeyringFileStore};
use crate::screens::{State, spec};

pub type Runtime = rune::Runtime<State>;

/// A fixture show id the common answers know.
pub const SHOW: &str = "129db440ee6554a42e5d8f1350516bab";
/// The films library from the user views fixture.
pub const MOVIES: &str = "f137a2dd21bbc1b99aa5c0f6bf02a805";

/// A JSON fixture as a value.
pub fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("the fixture is JSON")
}

/// A query parameter of a recorded request.
pub fn query(request: &Request, name: &str) -> Option<String> {
    request
        .url
        .query_pairs()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.into_owned())
}

/// An empty items result.
pub fn empty() -> Value {
    json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 })
}

/// A JSON response.
pub fn ok(value: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(value)
}

/// The answers every page shares: Home's lists, item pages from the fixtures, and empty defaults.
pub fn common(request: &Request) -> Option<ResponseTemplate> {
    let path = request.url.path();
    let body = match path {
        "/UserViews" => fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/user_views.json")),
        "/UserItems/Resume" => fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/resume.json")),
        "/Shows/NextUp" => empty(),
        "/Items" if query(request, "parentId").as_deref() == Some(MOVIES) => {
            let items: Vec<_> = (0..8)
                .map(|index| {
                    json!({
                        "Id": format!("film-{index}"),
                        "Name": format!("Film {index}"),
                        "Type": "Movie",
                    })
                })
                .collect();
            json!({ "Items": items, "TotalRecordCount": 8, "StartIndex": 0 })
        }
        "/Items" => empty(),
        path if path.ends_with("/Seasons") => {
            fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/seasons.json"))
        }
        path if path.ends_with("/Episodes") => {
            fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/episodes.json"))
        }
        path if path.ends_with("/Similar") => empty(),
        path if path == format!("/Items/{SHOW}") => fixture(include_str!(
            "../../../../jellyfin/tests/fixtures/12.2/item_series.json"
        )),
        path if path.starts_with("/Items/") && !path.contains("/Images/") => {
            fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/item_movie.json"))
        }
        _ => return None,
    };
    Some(ResponseTemplate::new(200).set_body_json(body))
}

/// A signed-in app over a fixture server, driven through Rune's headless runtime.
pub struct Browsing {
    pub rt: Runtime,
    pub server: MockServer,
    /// Answers everything with its broken status while set.
    pub broken: Arc<AtomicBool>,
    dir: PathBuf,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl Drop for Browsing {
    fn drop(&mut self) {
        Config::flush_stores();
        // SAFETY: the guard is still held, see browsing().
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Signed in to a server that answers with answer, or broken_status while its flag is set.
pub async fn browsing(
    name: &str,
    broken_status: u16,
    start_broken: bool,
    answer: impl Fn(&Request) -> ResponseTemplate + Send + Sync + 'static,
) -> Browsing {
    let server = MockServer::start().await;
    let failing = Arc::new(AtomicBool::new(start_broken));
    let fail = failing.clone();
    Mock::given(any())
        .respond_with(move |request: &Request| {
            if fail.load(Ordering::Relaxed) {
                ResponseTemplate::new(broken_status)
            } else {
                answer(request)
            }
        })
        .mount(&server)
        .await;
    let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
    let dir = std::env::temp_dir().join(format!("tabbyfin-rune-pages-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary config directory");
    // SAFETY: every test that touches the config holds the crate-wide guard while it's set.
    unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
    let store = KeyringFileStore::with_platform(Arc::new(FileOnlyStore), dir.clone());
    let state = State::new(Config::default(), Credentials::new(Arc::new(store)));
    let mut rt = spec()
        .with_state(state)
        .headless_runtime((1280., 860.), Env::new(true, 1.));
    rt.step_headless(0.);
    let auth = fixture(include_str!(
        "../../../../jellyfin/tests/fixtures/12.2/authenticate.json"
    ));
    let info = fixture(include_str!(
        "../../../../jellyfin/tests/fixtures/12.2/public_info.json"
    ));
    rt.state.signed_in(Session {
        client: jellyfin::Client::new(&server.uri(), tabbyfin_engine::session::client_info("test-device"))
            .expect("the fixture address")
            .with_token("token"),
        user: serde_json::from_value(auth["User"].clone()).expect("the fixture user"),
        server: serde_json::from_value(info).expect("the fixture server"),
    });
    Browsing {
        rt,
        server,
        broken: failing,
        dir,
        _serial: serial,
    }
}

impl Browsing {
    /// Steps until done(), failing after ten seconds.
    pub fn wait(&mut self, what: &str, done: impl Fn(&Runtime) -> bool) {
        let started = Instant::now();
        while !done(&self.rt) {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "timed out waiting for {what}"
            );
            self.rt.step_headless(0.016);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    pub fn wait_for(&mut self, key: &str) {
        self.wait(key, |rt| rt.find(key).is_some());
    }

    /// Lets springs, scrolls, focus and debounced work settle.
    pub fn settle(&mut self) {
        for _ in 0..90 {
            self.rt.step_headless(1. / 60.);
        }
    }

    pub fn at(&self, key: &str) -> (f32, f32) {
        self.rt.find(key).unwrap_or_else(|| panic!("the {key} element"))
    }

    pub fn press(&mut self, key: &str) {
        self.settle();
        let (x, y) = self.at(key);
        self.rt.pointer_move(x, y);
        self.rt.step_headless(1. / 60.);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.rt.step_headless(1. / 60.);
    }

    pub fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent::from(key));
        self.settle();
    }

    pub fn key_event(&mut self, event: KeyEvent) {
        self.rt.key(event);
        self.settle();
    }

    pub fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.rt.key(KeyEvent::from(Key::Text(ch.to_string())));
            self.rt.step_headless(0.0);
        }
    }

    pub fn focused(&self) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    }

    pub fn shows(&self, key: &str) -> bool {
        self.rt.find(key).is_some()
    }

    pub fn text(&self, key: &str) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.text)
    }

    pub fn label(&self, key: &str) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.label.or(element.accessible_name))
    }

    pub fn role(&self, key: &str) -> Option<&'static str> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .map(|element| element.role)
    }

    pub fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .map(|element| element.rect)
    }

    pub fn disabled(&self, key: &str) -> Option<bool> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .map(|element| element.disabled)
    }

    /// Bumps the session's watch-data count, as the engine does when something changed elsewhere.
    pub fn bump_user_data(&mut self) {
        self.rt.update(|state: &mut State, _: &mut rune::Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.services.user_data += 1;
            }
            state.redraw();
        });
    }

    pub fn has_text(&self, words: &str) -> bool {
        self.rt
            .elements()
            .iter()
            .any(|element| element.text.as_deref() == Some(words))
    }

    pub fn open_search(&mut self) {
        self.rt.update(|state: &mut State, tx: &mut rune::Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.open_search(tx);
            }
        });
    }

    pub fn open_favorites(&mut self) {
        self.rt.update(|state: &mut State, tx: &mut rune::Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.open_favorites(tx);
            }
        });
    }

    pub async fn requests(&self) -> Vec<Request> {
        self.server.received_requests().await.expect("recorded requests")
    }
}
