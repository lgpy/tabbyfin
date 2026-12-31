//! The library page and bar over a fixture server, driven through Rune's headless runtime.

use std::path::PathBuf;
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
use crate::screens::{State, spec};

type Runtime = rune::Runtime<State>;

const MOVIES: &str = "f137a2dd21bbc1b99aa5c0f6bf02a805";
const COLLECTIONS: &str = "9d7ad6afe9afa2dab1a2f6e00ad28fa6";
const LIBRARY: usize = 3 * PAGE_SIZE;

struct Flags {
    broken: AtomicBool,
    empty_filtered: AtomicBool,
    movie_backdrops: AtomicBool,
}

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

fn films(request: &Request) -> Value {
    let start: usize = query(request, "startIndex").map_or(0, |start| start.parse().expect("a number"));
    let limit: usize = query(request, "limit").map_or(LIBRARY, |limit| limit.parse().expect("a number"));
    let items: Vec<_> = (start..(start + limit).min(LIBRARY))
        .map(|index| json!({ "Id": format!("film-{index}"), "Name": format!("Film {index}"), "Type": "Movie" }))
        .collect();
    json!({ "Items": items, "TotalRecordCount": LIBRARY, "StartIndex": start })
}

fn hero_films() -> Value {
    let items = [("film-a", "Alpha"), ("film-b", "Beta")].map(|(id, name)| {
        json!({
            "Id": id,
            "Name": name,
            "Type": "Movie",
            "BackdropImageTags": ["tag"],
            "ImageTags": { "Primary": "tag" },
            "RunTimeTicks": 10000000000i64,
            "UserData": {
                "PlaybackPositionTicks": if id == "film-a" { 2000000000i64 } else { 0 },
                "PlayedPercentage": if id == "film-a" { 20.0 } else { 0.0 },
                "Played": false
            }
        })
    });
    json!({ "Items": items, "TotalRecordCount": 2, "StartIndex": 0 })
}

fn answer(request: &Request, flags: &Flags) -> ResponseTemplate {
    let path = request.url.path();
    let empty = || json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 });
    let body = match path {
        "/UserViews" => fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/user_views.json")),
        "/UserItems/Resume" => empty(),
        "/Shows/NextUp" => empty(),
        "/Items/Filters" if query(request, "parentId").as_deref() == Some(MOVIES) => json!({
            "Genres": ["Action", "Comedy"],
            "Tags": ["4K"],
            "OfficialRatings": ["PG", "R"],
            "Years": [2024, 1999, 2025]
        }),
        "/Items" if query(request, "parentId").as_deref() == Some(MOVIES) => {
            if query(request, "nameLessThan").is_some() {
                json!({ "Items": [], "TotalRecordCount": 150, "StartIndex": 0 })
            } else if query(request, "ids").is_some()
                || query(request, "enableImages").as_deref() == Some("false")
                || query(request, "startIndex").is_some()
            {
                if query(request, "enableImages").is_none()
                    && flags.empty_filtered.load(Ordering::Relaxed)
                    && query(request, "officialRatings").is_some()
                {
                    empty()
                } else {
                    films(request)
                }
            } else if flags.movie_backdrops.load(Ordering::Relaxed) {
                hero_films()
            } else {
                films(request)
            }
        }
        // Home's unwatched picks.
        "/Items" if query(request, "includeItemTypes").is_some() && flags.movie_backdrops.load(Ordering::Relaxed) => {
            hero_films()
        }
        "/Items" if query(request, "includeItemTypes").is_some() => empty(),
        "/Items" => empty(),
        _ => return ResponseTemplate::new(404),
    };
    ResponseTemplate::new(200).set_body_json(body)
}

struct App {
    rt: Runtime,
    server: MockServer,
    flags: Arc<Flags>,
    dir: PathBuf,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl Drop for App {
    fn drop(&mut self) {
        Config::flush_stores();
        // SAFETY: the guard is still held, see `app`.
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn app(name: &str, width: f32) -> App {
    let server = MockServer::start().await;
    let flags = Arc::new(Flags {
        broken: AtomicBool::new(false),
        empty_filtered: AtomicBool::new(false),
        movie_backdrops: AtomicBool::new(false),
    });
    let shared = flags.clone();
    Mock::given(any())
        .respond_with(move |request: &Request| {
            if shared.broken.load(Ordering::Relaxed) {
                ResponseTemplate::new(500)
            } else {
                answer(request, &shared)
            }
        })
        .mount(&server)
        .await;
    let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
    let dir = std::env::temp_dir().join(format!("tabbyfin-rune-library-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary config directory");
    // SAFETY: every test that touches the config holds the crate-wide guard while it's set.
    unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
    let store = KeyringFileStore::with_platform(Arc::new(FileOnlyStore), dir.clone());
    let state = State::new(Config::default(), Credentials::new(Arc::new(store)));
    let mut rt = spec()
        .with_state(state)
        .headless_runtime((width, 860.), Env::new(true, 1.));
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
    App {
        rt,
        server,
        flags,
        dir,
        _serial: serial,
    }
}

impl App {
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

    async fn requests_with(&self, name: &str, value: &str) -> usize {
        self.server
            .received_requests()
            .await
            .expect("recorded requests")
            .iter()
            .filter(|request| request.url.path() == "/Items")
            .filter(|request| query(request, name).as_deref() == Some(value))
            .count()
    }

    async fn last_library_query(&self, name: &str) -> Option<String> {
        self.server
            .received_requests()
            .await
            .expect("recorded requests")
            .iter()
            .rev()
            .filter(|request| request.url.path() == "/Items")
            .filter(|request| query(request, "parentId").as_deref() == Some(MOVIES))
            .filter(|request| query(request, "startIndex").as_deref() == Some("0"))
            .find_map(|request| query(request, name))
    }

    fn open_library(&mut self) {
        self.wait_for("tab-home");
        self.wait_for("shelf-movies");
        self.press(&format!("tab-{MOVIES}"));
        self.wait_for("at-0-0");
    }
}

#[tokio::test]
async fn filters_load_are_remembered_and_clear_reloads() {
    let mut it = app("filters", 1280.).await;
    it.open_library();
    it.wait("filter values", |rt| {
        rt.find("rating").is_some() && rt.find("year").is_some()
    });
    it.press("rating");
    it.wait_for("rating-1");
    it.press("rating-1");
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].rating.as_deref(), Some("PG"));
    assert!(it.requests_with("officialRatings", "PG").await > 0);
    it.wait_for("clear-filters");
    it.press("clear-filters");
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].rating, None);
    assert!(it.rt.find("clear-filters").is_none());

    it.press("progress");
    it.wait_for("progress-unwatched");
    it.press("progress-unwatched");
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].filter, "unwatched");
    assert_eq!(it.last_library_query("filters").await.as_deref(), Some("IsUnplayed"));

    it.press("year");
    it.wait_for("year-1");
    it.press("year-1");
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].year.as_deref(), Some("2020s"));
    assert!(
        it.last_library_query("years")
            .await
            .is_some_and(|years| years.starts_with("2020,2021"))
    );

    it.press("resolution");
    it.wait_for("resolution-hd");
    it.press("resolution-hd");
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].resolution.as_deref(), Some("hd"));
    assert_eq!(it.last_library_query("minWidth").await.as_deref(), Some("1200"));
    assert_eq!(it.last_library_query("maxWidth").await.as_deref(), Some("3799"));
}

#[tokio::test]
async fn a_filter_with_no_matches_clears_from_the_empty_state() {
    let mut it = app("empty", 1280.).await;
    it.flags.empty_filtered.store(true, Ordering::Relaxed);
    it.open_library();
    it.wait_for("rating");
    it.press("rating");
    it.wait_for("rating-1");
    it.press("rating-1");
    it.wait_for("page-empty");
    it.wait("the empty message", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("Nothing matches these filters."))
    });
    it.wait_for("empty-clear-filters");
    it.flags.empty_filtered.store(false, Ordering::Relaxed);
    it.press("empty-clear-filters");
    it.wait_for("at-0-0");
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].rating, None);
}

#[tokio::test]
async fn value_filters_cycle_search_and_order_by_id() {
    let mut it = app("values", 1280.).await;
    it.open_library();
    it.wait_for("values");
    it.press("values");
    it.wait_for("value-genre-Action");
    it.press("value-genre-Action");
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].genres, ["Action"]);
    it.press("value-genre-Action");
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].exclude_genres, ["Action"]);
    assert!(
        it.requests_with("enableImages", "false").await > 0,
        "excluding lists ids first"
    );
    it.press("value-genre-Action");
    it.settle();
    // Search narrows the list; Down and Enter include the highlighted value.
    it.press("values-search");
    it.settle();
    it.wait("the search field", |rt| {
        rt.elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
            .as_deref()
            == Some("values-search")
    });
    for ch in "com".chars() {
        it.rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        it.rt.step_headless(0.016);
    }
    it.settle();
    it.key(Key::Down);
    it.key(Key::Enter);
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].genres, ["Comedy"]);
}

#[tokio::test]
async fn typing_a_letter_and_the_letter_bar_jump() {
    let mut it = app("jump", 1280.).await;
    it.open_library();
    it.settle();
    assert!(it.rt.find("letter-M").is_some(), "the letter bar shows by name");
    it.rt.key(KeyEvent::from(Key::Text("m".into())));
    it.wait("the jump", |rt| {
        rt.elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
            .as_deref()
            == Some("at-0-150")
    });
    assert!(it.requests_with("nameLessThan", "M").await > 0);
    it.settle();
    let before = it.requests_with("nameLessThan", "M").await;
    it.press("letter-M");
    it.settle();
    assert!(it.requests_with("nameLessThan", "M").await > before);

    let after = it.requests_with("nameLessThan", "M").await;
    let (ax, ay) = it.rt.find("letter-A").expect("the A letter");
    let (mx, my) = it.rt.find("letter-M").expect("the M letter");
    it.rt.pointer_move(ax, ay);
    it.rt.step_headless(1. / 60.);
    it.rt.pointer_down(ax, ay);
    it.rt.step_headless(1. / 60.);
    it.rt.pointer_move(mx, my);
    it.rt.step_headless(1. / 60.);
    assert!(it.rt.find("letter-bubble").is_some());
    it.rt.pointer_up(mx, my);
    it.rt.step_headless(1. / 60.);
    it.settle();
    assert!(it.requests_with("nameLessThan", "M").await > after);
    assert!(it.rt.find("letter-bubble").is_none());
}

#[tokio::test]
async fn the_toolbar_keyboard_steps_choices_and_opens_values() {
    let mut it = app("toolbar-keys", 1280.).await;
    it.open_library();
    it.wait_for("progress");
    it.press("library-title");
    it.key(Key::Down);
    assert_eq!(it.focused().as_deref(), Some("at-0-0"));
    it.key(Key::Up);
    assert_eq!(it.focused().as_deref(), Some("progress"));
    it.key(Key::Enter);
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].filter, "unwatched");

    it.press("sort");
    it.wait_for("sort-added");
    it.key(Key::Escape);
    it.wait("the menu to close", |rt| rt.find("sort-added").is_none());
    assert_eq!(it.focused().as_deref(), Some("sort"));
    it.key(Key::Enter);
    it.settle();
    Config::flush_stores();
    assert_eq!(Config::load().library_views[MOVIES].sort, "added");
    assert!(Config::load().library_views[MOVIES].descending);

    it.wait_for("values");
    it.press("values");
    it.wait_for("values-search");
    it.key(Key::Escape);
    it.wait("the values panel to close", |rt| rt.find("values-search").is_none());
    assert_eq!(it.focused().as_deref(), Some("values"));
    it.key(Key::Enter);
    it.wait_for("values-search");
}

#[tokio::test]
async fn a_late_page_failure_keeps_the_grid_and_retries_when_its_rows_return() {
    let mut it = app("late-retry", 1280.).await;
    it.open_library();
    it.settle();
    it.flags.broken.store(true, Ordering::Relaxed);
    it.rt.wheel(640., 500., -4500.);
    it.settle();
    assert!(
        it.rt.find("page-error").is_none(),
        "a later page failure keeps the grid"
    );
    it.rt.wheel(640., 500., 9000.);
    it.settle();
    it.flags.broken.store(false, Ordering::Relaxed);
    it.rt.wheel(640., 500., -4500.);
    it.settle();
    it.wait("the retried page", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref().is_some_and(|text| text.starts_with("Film 1")))
    });
}

#[tokio::test]
async fn a_collection_folder_opens_as_an_empty_library() {
    let mut it = app("collections", 1280.).await;
    it.wait_for("shelf-movies");
    it.wait_for(&format!("tab-{COLLECTIONS}"));
    it.press(&format!("tab-{COLLECTIONS}"));
    it.wait_for("page-empty");
    it.wait("the empty message", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("Nothing here yet."))
    });
}

#[tokio::test]
async fn a_library_page_failure_retries() {
    let mut it = app("retry", 1280.).await;
    it.wait_for("shelf-movies");
    it.flags.broken.store(true, Ordering::Relaxed);
    it.press(&format!("tab-{MOVIES}"));
    it.wait_for("page-error");
    assert!(
        it.rt.find("library-title").is_some(),
        "the toolbar stays on a failed page"
    );
    it.flags.broken.store(false, Ordering::Relaxed);
    it.press("page-retry");
    it.wait_for("at-0-0");
}

#[tokio::test]
async fn libraries_that_do_not_fit_fold_into_more() {
    let mut it = app("more", 700.).await;
    it.wait_for("shelf-movies");
    it.wait_for("more");
    it.press("more");
    it.wait_for(&format!("more-{MOVIES}"));
    it.press(&format!("more-{MOVIES}"));
    it.wait_for("at-0-0");
}

#[tokio::test]
async fn the_bar_slides_away_on_scroll_down_and_returns() {
    let mut it = app("bar", 1280.).await;
    it.open_library();
    it.settle();
    assert!(!it.rt.state.browser().expect("signed in").bar.hidden());
    it.rt.wheel(640., 500., -400.);
    it.wait("the bar to hide", |rt| {
        rt.state.browser().expect("signed in").bar.hidden()
    });
    it.rt.step_headless(1. / 60.);
    let elements = it.rt.elements();
    let tabs = elements.iter().find(|element| element.key.as_deref() == Some("tabs"));
    let through = tabs.expect("the tabs").opacity;
    assert!(
        through > 0. && through < 1.,
        "it fades rather than vanishing: {through}"
    );
    it.rt.wheel(640., 500., 120.);
    it.wait("the bar to return", |rt| {
        !rt.state.browser().expect("signed in").bar.hidden()
    });
}

#[tokio::test]
async fn home_hero_turns_and_its_bars_pick_an_item() {
    let mut it = app("hero", 1280.).await;
    it.flags.movie_backdrops.store(true, Ordering::Relaxed);
    it.rt.state.signed_in(Session {
        client: jellyfin::Client::new(&it.server.uri(), tabbyfin_engine::session::client_info("test-device"))
            .expect("the fixture address")
            .with_token("token"),
        user: serde_json::from_value(
            fixture(include_str!(
                "../../../../jellyfin/tests/fixtures/12.2/authenticate.json"
            ))["User"]
                .clone(),
        )
        .expect("the fixture user"),
        server: serde_json::from_value(fixture(include_str!(
            "../../../../jellyfin/tests/fixtures/12.2/public_info.json"
        )))
        .expect("the fixture server"),
    });
    it.wait("the hero", |rt| rt.find("hero").is_some());
    it.wait_for("hero-progress");
    it.wait("the first hero item", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some("hero-name") && element.text.as_deref() == Some("Alpha"))
    });
    // The pointer on it holds the turn where it is, and off it the turn goes on from there.
    let steps = |it: &mut App, count: usize| {
        for _ in 0..count {
            it.rt.step_headless(0.05);
        }
        let elements = it.rt.elements();
        let bar = elements
            .iter()
            .find(|element| element.key.as_deref() == Some("hero-progress"));
        bar.expect("the turn's bar").rect[2]
    };
    let ran = steps(&mut it, 40);
    let (x, y) = it.rt.find("hero").expect("the hero");
    it.rt.pointer_move(x, y);
    let held = steps(&mut it, 2);
    assert!(held >= ran && held < 60., "{ran} then {held}");
    assert_eq!(steps(&mut it, 200), held, "it moved while the pointer was on the hero");
    it.rt.pointer_move(5., 850.);
    let on = steps(&mut it, 10);
    assert!(on > held && on < held + 20., "{held} then {on}");
    for _ in 0..260 {
        it.rt.step_headless(0.05);
    }
    it.wait("the hero to turn", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some("hero-name") && element.text.as_deref() == Some("Beta"))
    });
    it.press("at-0-2");
    it.wait("the first hero item again", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some("hero-name") && element.text.as_deref() == Some("Alpha"))
    });
    // With animations off the next one is there whole.
    it.rt.update(|state: &mut State, _: &mut rune::Tx| {
        let config = Config {
            animations: Some(false),
            ..Config::default()
        };
        state.browser_mut().expect("signed in").restyle(&config);
    });
    it.press("at-0-3");
    let elements = it.rt.elements();
    let name = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("hero-name"));
    let name = name.expect("the hero's name");
    assert_eq!((name.text.as_deref(), name.opacity), (Some("Beta"), 1.));
}

/// Signs in again with a hero of two films, animated or not.
async fn hero(name: &str, animations: bool) -> App {
    let mut it = app(name, 1280.).await;
    it.flags.movie_backdrops.store(true, Ordering::Relaxed);
    let config = Config::update(|config| config.animations = Some(animations)).expect("the config is saved");
    let browser = it.rt.state.browser_mut().expect("signed in");
    browser.restyle(&config);
    browser.retry();
    it.wait_for("hero-progress");
    it.settle();
    it
}

#[tokio::test]
async fn the_hero_turns_without_building_the_page_for_every_frame() {
    let mut it = hero("hero-builds", true).await;
    let before = it.rt.stats.rebuilds;
    let mut faded = false;
    for _ in 0..60 * 20 {
        it.rt.step_headless(1. / 60.);
        faded |= it.rt.elements().iter().any(|element| {
            element.key.as_deref() == Some("hero-front") && element.opacity > 0.1 && element.opacity < 0.9
        });
    }
    let built = it.rt.stats.rebuilds - before;
    assert!(faded, "a turn crossfades");
    assert!(
        (2..=12).contains(&built),
        "{built} builds in 20 s, for one or two turns"
    );
}

#[tokio::test]
async fn the_hero_does_not_crossfade_with_animations_off() {
    let mut it = hero("hero-still", false).await;
    let name = |rt: &Runtime| {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("hero-name"))
            .and_then(|element| element.text)
    };
    let first = name(&it.rt);
    let mut turned = false;
    for _ in 0..60 * 12 {
        it.rt.step_headless(1. / 60.);
        assert!(
            it.rt.find("hero-leaving").is_none()
                && !it
                    .rt
                    .elements()
                    .iter()
                    .any(|element| { element.key.as_deref() == Some("hero-leaving") })
        );
        turned |= name(&it.rt) != first;
    }
    assert!(turned, "it still takes turns");
}

#[tokio::test]
async fn the_bar_fades_as_it_hides() {
    let mut it = app("bar-fade", 1280.).await;
    it.open_library();
    it.settle();
    it.rt.wheel(640., 500., -400.);
    let mut between = 0;
    let mut last = 1.;
    for _ in 0..40 {
        it.rt.step_headless(1. / 60.);
        if let Some(tabs) = it
            .rt
            .elements()
            .iter()
            .find(|element| element.key.as_deref() == Some("tabs"))
        {
            last = tabs.opacity;
            between += usize::from(last > 0.02 && last < 0.98);
        }
    }
    assert!(between >= 4, "it was on its way for {between} frames");
    assert!(last < 0.02, "and it's gone");
}
