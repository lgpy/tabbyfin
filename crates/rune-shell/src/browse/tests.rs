//! The pages over a fixture server, driven through Rune's headless runtime: what each asks for,
//! how the keyboard walks it and where Back returns.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rune::{Env, Key, KeyEvent};
use serde_json::{Value, json};
use tabbyfin_core::config::Config;
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::library_query::PAGE_SIZE;
use tabbyfin_core::session::Session;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::credentials::{FileOnlyStore, KeyringFileStore};
use crate::screens::{Screen, State, spec};

type Runtime = rune::Runtime<State>;

const MOVIES: &str = "f137a2dd21bbc1b99aa5c0f6bf02a805";
const SHOW: &str = "129db440ee6554a42e5d8f1350516bab";
/// More items than the grid asks for at once.
const LIBRARY: usize = 3 * PAGE_SIZE;

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("the fixture is JSON")
}

fn query(request: &Request, name: &str) -> Option<String> {
    request
        .url
        .query_pairs()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.into_owned())
}

/// A page of a made-up film library.
fn films(request: &Request) -> Value {
    let start: usize = query(request, "startIndex").map_or(0, |start| start.parse().expect("a number"));
    let limit: usize = query(request, "limit").map_or(LIBRARY, |limit| limit.parse().expect("a number"));
    let items: Vec<_> = (start..(start + limit).min(LIBRARY))
        .map(|index| json!({ "Id": format!("film-{index}"), "Name": format!("Film {index}"), "Type": "Movie" }))
        .collect();
    json!({ "Items": items, "TotalRecordCount": LIBRARY, "StartIndex": start })
}

fn answer(request: &Request) -> ResponseTemplate {
    let path = request.url.path();
    let empty = || json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 });
    let body = match path {
        "/UserViews" => fixture(include_str!("../../../jellyfin/tests/fixtures/12.2/user_views.json")),
        "/UserItems/Resume" => fixture(include_str!("../../../jellyfin/tests/fixtures/12.2/resume.json")),
        "/Shows/NextUp" => empty(),
        "/Items" if query(request, "parentId").as_deref() == Some(MOVIES) => films(request),
        "/Items" => empty(),
        path if path.ends_with("/Seasons") => {
            fixture(include_str!("../../../jellyfin/tests/fixtures/12.2/seasons.json"))
        }
        path if path.ends_with("/Episodes") => {
            fixture(include_str!("../../../jellyfin/tests/fixtures/12.2/episodes.json"))
        }
        path if path.ends_with("/Similar") => empty(),
        path if path == format!("/Items/{SHOW}") => {
            fixture(include_str!("../../../jellyfin/tests/fixtures/12.2/item_series.json"))
        }
        path if path.starts_with("/Items/") && !path.contains("/Images/") => {
            fixture(include_str!("../../../jellyfin/tests/fixtures/12.2/item_movie.json"))
        }
        _ => return ResponseTemplate::new(404),
    };
    ResponseTemplate::new(200).set_body_json(body)
}

struct Browsing {
    rt: Runtime,
    server: MockServer,
    /// Answers everything with this instead while set.
    broken: Arc<AtomicBool>,
    dir: std::path::PathBuf,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl Drop for Browsing {
    fn drop(&mut self) {
        Config::flush_stores();
        // SAFETY: the guard is still held, see `browsing`.
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Signed in to a server that answers with `broken`'s status while it's set.
async fn browsing(name: &str, broken: u16, start_broken: bool) -> Browsing {
    let server = MockServer::start().await;
    let failing = Arc::new(AtomicBool::new(start_broken));
    let fail = failing.clone();
    Mock::given(any())
        .respond_with(move |request: &Request| {
            if fail.load(Ordering::Relaxed) {
                ResponseTemplate::new(broken)
            } else {
                answer(request)
            }
        })
        .mount(&server)
        .await;
    let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
    let dir = std::env::temp_dir().join(format!("tabbyfin-rune-browse-{}-{name}", std::process::id()));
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
    let auth = fixture(include_str!("../../../jellyfin/tests/fixtures/12.2/authenticate.json"));
    let info = fixture(include_str!("../../../jellyfin/tests/fixtures/12.2/public_info.json"));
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
    fn wait(&mut self, what: &str, done: impl Fn(&Runtime) -> bool) {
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

    fn wait_for(&mut self, key: &str) {
        self.wait(key, |rt| rt.find(key).is_some());
    }

    /// Lets springs, scrolls and focus settle.
    fn settle(&mut self) {
        for _ in 0..90 {
            self.rt.step_headless(1. / 60.);
        }
    }

    fn press(&mut self, key: &str) {
        self.settle();
        let (x, y) = self.rt.find(key).unwrap_or_else(|| panic!("the {key} element"));
        self.rt.pointer_move(x, y);
        self.rt.step_headless(1. / 60.);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.rt.step_headless(1. / 60.);
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent::from(key));
        self.settle();
    }

    fn focused(&self) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    }

    fn text(&self, key: &str) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.text)
    }

    /// The first items of the library pages asked for so far, by the grid.
    async fn library_pages(&self) -> Vec<String> {
        let requests = self.server.received_requests().await.expect("recorded requests");
        requests
            .iter()
            .filter(|request| request.url.path() == "/Items")
            .filter_map(|request| query(request, "startIndex"))
            .collect()
    }
}

#[tokio::test]
async fn the_arrows_walk_home_and_back_returns_to_the_card() {
    let mut app = browsing("walk", 500, false).await;
    app.wait_for("shelf-movies");
    app.settle();
    // Nothing for the hero in the fixtures' library, so the first row is Continue Watching.
    app.key(Key::Down);
    app.key(Key::Down);
    assert_eq!(app.focused().as_deref(), Some("at-2-0"));
    app.key(Key::Right);
    app.key(Key::Right);
    assert_eq!(app.focused().as_deref(), Some("at-2-2"));

    app.key(Key::Enter);
    app.wait_for("hero-name");
    assert!(app.rt.find("back").is_some());
    app.key(Key::Escape);
    assert!(app.rt.find("shelf-movies").is_some(), "back on Home");
    assert_eq!(app.focused().as_deref(), Some("at-2-2"), "on the card it opened from");
    app.key(Key::Escape);
    assert!(app.rt.find("shelf-movies").is_some(), "Escape on Home stays there");
}

#[tokio::test]
async fn a_library_loads_the_pages_its_rows_reach_and_remembers_its_sort() {
    let mut app = browsing("library", 500, false).await;
    app.wait_for("shelf-movies");
    app.press(&format!("tab-{MOVIES}"));
    app.wait_for("at-0-0");
    assert_eq!(app.text("library-count").as_deref(), Some("300 movies"));
    app.settle();
    assert_eq!(app.library_pages().await, ["0"], "only the page on screen");

    app.rt.wheel(640., 500., -1_000_000.);
    app.settle();
    let last = format!("at-0-{}", LIBRARY - 1);
    app.wait_for(&last);
    app.wait("the last film", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("Film 299"))
    });
    let pages = app.library_pages().await;
    let mut once = pages.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), pages.len(), "no page twice: {pages:?}");

    app.press("tab-home");
    app.press(&format!("tab-{MOVIES}"));
    app.wait_for("at-0-0");
    app.press("sort");
    app.wait_for("sort-rating");
    app.press("sort-rating");
    app.wait_for("at-0-0");
    Config::flush_stores();
    let saved = Config::load().library_views;
    assert_eq!(saved[MOVIES].sort, "rating");
    assert!(app.rt.find("sort-rating").is_none(), "the menu closed");
}

#[tokio::test]
async fn a_show_lists_its_seasons_and_the_open_ones_episodes() {
    let mut app = browsing("show", 500, false).await;
    app.wait_for("shelf-movies");
    let show = jellyfin::models::BaseItemDto {
        id: SHOW.into(),
        kind: jellyfin::models::BaseItemKind::Series,
        ..Default::default()
    };
    app.rt
        .update(move |state: &mut State, tx: &mut rune::Tx| state.open_item(&show, tx));
    app.wait_for("shelf-seasons");
    assert!(app.rt.find("at-0-1").is_some(), "both seasons");
    assert!(app.rt.find("at-1-2").is_some(), "three episodes");
    let first = app.text("season-name");
    app.press("at-0-1");
    app.wait("the other season", |rt| rt.state.settled());
    app.settle();
    let second = app.text("season-name");
    if first == second {
        // It opened on the second season: the first is the other one.
        app.press("at-0-0");
        app.wait("the first season", |rt| rt.state.settled());
        app.settle();
    }
    assert_ne!(app.text("season-name"), first);
}

#[tokio::test]
async fn a_failed_page_says_why_and_retries() {
    let mut app = browsing("retry", 500, true).await;
    app.wait_for("page-error");
    app.broken.store(false, Ordering::Relaxed);
    app.press("page-retry");
    app.wait_for("shelf-movies");
    assert!(app.rt.find("page-error").is_none());
}

#[tokio::test]
async fn an_expired_session_goes_back_to_signing_in() {
    let mut app = browsing("expired", 401, true).await;
    app.wait("the sign-in form", |rt| rt.state.screen != Screen::SignedIn);
    assert!(app.rt.state.browser().is_none());
    assert_eq!(
        app.rt.state.error.as_ref().map(|error| error.message_id.as_str()),
        Some("shell-error-expired")
    );
}

/// What's still on screen on its way out.
fn leaving(app: &Browsing) -> Vec<Option<String>> {
    let elements = app.rt.elements().into_iter();
    elements
        .filter(|element| element.exiting)
        .map(|element| element.key)
        .collect()
}

#[tokio::test]
async fn a_page_gives_way_to_the_next_at_once() {
    let mut app = browsing("at-once", 500, false).await;
    app.wait_for("shelf-movies");
    app.press(&format!("tab-{MOVIES}"));
    assert_eq!(leaving(&app), [], "a tab");
    app.wait_for("at-0-0");
    app.press("at-0-0");
    assert_eq!(leaving(&app), [], "an item");
    app.wait_for("hero-name");
    app.settle();
    app.rt.key(KeyEvent::from(Key::Escape));
    app.rt.step_headless(1. / 60.);
    assert_eq!(leaving(&app), [], "Back");
}

#[tokio::test]
async fn a_menu_grows_from_its_button_and_is_gone_soon_after_it_closes() {
    let mut app = browsing("menu-motion", 500, false).await;
    app.wait_for("shelf-movies");
    app.press("account");
    let popup = |app: &Browsing| {
        let mut elements = app.rt.elements().into_iter();
        elements.rfind(|element| element.key.as_deref() == Some("popup"))
    };
    let opening = popup(&app).expect("the open menu");
    assert!(
        opening.scale >= 0.97 && opening.scale < 1.,
        "it grows: {}",
        opening.scale
    );
    for _ in 0..12 {
        app.rt.step_headless(1. / 60.);
    }
    let open = popup(&app).expect("the open menu");
    assert!(open.scale == 1. && open.opacity == 1., "whole within 200 ms");
    app.rt.key(KeyEvent::from(Key::Escape));
    for _ in 0..10 {
        app.rt.step_headless(1. / 60.);
    }
    assert!(popup(&app).is_none(), "gone within 170 ms");
}
