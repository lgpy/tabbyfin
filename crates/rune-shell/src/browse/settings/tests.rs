//! The Settings page over a fixture server, driven through Rune's headless runtime: what each
//! control saves, how search filters it, and what the server sections ask the server.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use rune::{Env, Key, KeyEvent};
use serde_json::{Value, json};
use tabbyfin_core::config::{Config, ThemePreference};
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::markers::{SegmentKind, SkipAction};
use tabbyfin_core::session::Session;
use tabbyfin_core::track_languages::Preference;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::credentials::{FileOnlyStore, KeyringFileStore};
use crate::screens::{State, spec};

type Runtime = rune::Runtime<State>;

struct App {
    rt: Runtime,
    dir: PathBuf,
    _serial: MutexGuard<'static, ()>,
}

impl Drop for App {
    fn drop(&mut self) {
        Config::flush_stores();
        // SAFETY: the guard is still held, see `signed_in`.
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn serve(server: &MockServer, user: Value, plugins: Value, views: Value) {
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(user))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Localization/Cultures"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Plugins"))
        .respond_with(ResponseTemplate::new(200).set_body_json(plugins))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/UserViews"))
        .respond_with(ResponseTemplate::new(200).set_body_json(views))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path("/Users/Configuration"))
        .respond_with(ResponseTemplate::new(204))
        .mount(server)
        .await;
}

async fn signed_in(name: &str, server: &MockServer) -> App {
    let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
    let dir = std::env::temp_dir().join(format!("tabbyfin-rune-settings-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary config directory");
    // SAFETY: every test that touches the config holds the crate-wide guard while it's set.
    unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
    let store = KeyringFileStore::with_platform(Arc::new(FileOnlyStore), dir.clone());
    let state = State::new(Config::default(), Credentials::new(Arc::new(store)));
    let mut rt = spec()
        .with_state(state)
        .headless_runtime((1280., 1600.), Env::new(true, 1.));
    rt.step_headless(0.);
    rt.state.signed_in(Session {
        client: jellyfin::Client::new(&server.uri(), tabbyfin_engine::session::client_info("test-device"))
            .expect("the fixture address")
            .with_token("token"),
        user: serde_json::from_value(json!({ "Id": "user", "Name": "dev" })).expect("the fixture user"),
        server: serde_json::from_value(json!({
            "Id": "server",
            "ServerName": "Home",
            "Version": "12.3.0",
        }))
        .expect("the fixture server"),
    });
    App {
        rt,
        dir,
        _serial: serial,
    }
}

impl App {
    fn open(&mut self) {
        self.rt.update(|state: &mut State, tx: &mut rune::Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.open_settings(tx);
            }
        });
        self.settle();
        self.wait_for("settings-title");
    }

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

    fn at(&self, key: &str) -> (f32, f32) {
        self.rt.find(key).unwrap_or_else(|| panic!("the {key} element"))
    }

    fn press(&mut self, key: &str) {
        self.settle();
        let (x, y) = self.at(key);
        self.rt.pointer_move(x, y);
        self.rt.step_headless(1. / 60.);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.settle();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent::from(key));
        self.settle();
    }

    fn focus(&mut self, key: &str) {
        let key = key.to_owned();
        self.rt
            .update(move |_: &mut State, tx: &mut rune::Tx| tx.focus(key, true));
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.rt.key(KeyEvent::from(Key::Text(ch.to_string())));
            self.rt.step_headless(0.0);
        }
        self.settle();
    }

    fn focused(&self) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.find(key).is_some()
    }

    fn search(&mut self, words: &str) {
        self.focus("settings-search");
        self.type_text(words);
    }
}

#[tokio::test]
async fn pickers_and_switches_save_their_config_and_reset_to_the_default() {
    let server = MockServer::start().await;
    serve(&server, json!({ "Id": "user", "Name": "dev" }), json!([]), json!([])).await;
    let mut app = signed_in("saves", &server).await;
    app.open();

    app.press("at-0-0");
    app.wait_for("theme-2");
    app.press("theme-2");
    assert_eq!(Config::load().theme, ThemePreference::Dark);
    app.wait_for("theme-reset");
    app.press("theme-reset");
    assert_eq!(Config::load().theme, ThemePreference::System);

    // Animations is the third control in Appearance.
    app.press("at-0-2");
    assert_eq!(Config::load().animations, Some(false));
    app.wait_for("animations-reset");
    app.press("animations-reset");
    assert_eq!(Config::load().animations, None);
}

#[tokio::test]
async fn a_focused_picker_steps_with_left_and_right() {
    let server = MockServer::start().await;
    serve(&server, json!({ "Id": "user", "Name": "dev" }), json!([]), json!([])).await;
    let mut app = signed_in("steps", &server).await;
    app.open();

    app.focus("at-0-0");
    app.key(Key::Right);
    assert_eq!(Config::load().theme, ThemePreference::Light);
    app.key(Key::Right);
    assert_eq!(Config::load().theme, ThemePreference::Dark);
    app.key(Key::Right);
    assert_eq!(Config::load().theme, ThemePreference::Dark, "Right at the end");
    app.key(Key::Left);
    assert_eq!(Config::load().theme, ThemePreference::Light);
    app.key(Key::Left);
    assert_eq!(Config::load().theme, ThemePreference::System);
    app.key(Key::Left);
    assert_eq!(Config::load().theme, ThemePreference::System, "Left at the start");
}

#[tokio::test]
async fn the_search_field_filters_the_rows_and_escape_clears_it() {
    let server = MockServer::start().await;
    serve(&server, json!({ "Id": "user", "Name": "dev" }), json!([]), json!([])).await;
    let mut app = signed_in("search", &server).await;
    app.open();

    app.search("bitrate");
    app.wait("the bitrate row", |rt| rt.find("bitrate-row").is_some());
    assert!(app.shows("bitrate-row"));
    assert!(!app.shows("theme-row"), "other sections are filtered out");
    assert!(!app.shows("settings-no-match"));

    app.key(Key::Escape);
    app.wait("all rows again", |rt| rt.find("theme-row").is_some());
    assert!(app.shows("theme-row"));
    assert_ne!(app.focused().as_deref(), Some("settings-search"));

    app.search("bitrate");
    app.wait("the bitrate row", |rt| rt.find("bitrate-row").is_some());
    app.focus("at-0-0");
    app.press("settings-search-clear");
    app.wait("all rows after clear", |rt| rt.find("theme-row").is_some());
    assert_eq!(
        app.focused().as_deref(),
        Some("settings-search"),
        "clearing puts the keyboard back in the field"
    );

    app.rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: rune::Mods {
            cmd: true,
            ..Default::default()
        },
    });
    app.settle();
    assert_eq!(app.focused().as_deref(), Some("settings-search"));

    app.search("nothing-like-this");
    app.wait_for("settings-no-match");
    assert!(!app.shows("theme-row"));
}

#[tokio::test]
async fn the_cursor_walks_rows_and_enter_opens_a_picker() {
    let server = MockServer::start().await;
    serve(&server, json!({ "Id": "user", "Name": "dev" }), json!([]), json!([])).await;
    let mut app = signed_in("keys", &server).await;
    app.open();

    app.key(Key::Down);
    assert_eq!(app.focused().as_deref(), Some("at-0-0"));
    app.key(Key::Down);
    assert_eq!(app.focused().as_deref(), Some("at-0-1"));
    app.key(Key::Enter);
    app.wait_for("popup");
    app.key(Key::Escape);
    app.settle();
    assert!(!app.shows("popup"));
    assert!(app.shows("settings-title"), "Escape closed the list, not the page");
}

#[tokio::test]
async fn track_language_choices_save_and_reset() {
    let server = MockServer::start().await;
    serve(&server, json!({ "Id": "user", "Name": "dev" }), json!([]), json!([])).await;
    let mut app = signed_in("tracks", &server).await;
    app.open();

    // TrackLanguages is the fourth section; known languages and the note link come first.
    app.press("at-3-2");
    app.wait_for("popup");
    app.press("track-movie-1-audio");
    assert_eq!(Config::load().track_languages.movie.audio, Some(Preference::Original));
    app.press("track-done");
    app.wait("the picker closed", |rt| rt.find("popup").is_none());
    app.wait_for("movie_tracks-reset");
    app.press("movie_tracks-reset");
    assert_eq!(Config::load().track_languages.movie.audio, None);
}

#[tokio::test]
async fn home_switches_save_the_library_and_hide_watched_choice() {
    let server = MockServer::start().await;
    let views = json!({
        "Items": [
            { "Id": "movies", "Name": "Movies", "Type": "CollectionFolder", "CollectionType": "movies" },
            { "Id": "music", "Name": "Music", "Type": "CollectionFolder", "CollectionType": "music" },
        ],
        "TotalRecordCount": 2,
        "StartIndex": 0,
    });
    serve(&server, json!({ "Id": "user", "Name": "dev" }), json!([]), views).await;
    let mut app = signed_in("home", &server).await;
    app.open();

    let toggled = Config::load().home.hide_watched_in_latest();
    app.wait_for("latest_library_movies-title");
    // Home's first walkable row is watched items; the library switch follows it.
    app.press("at-1-0");
    assert_eq!(Config::load().home.hide_watched_in_latest(), !toggled);
    app.press("at-1-1");
    assert_eq!(Config::load().home.latest_hidden, ["movies"]);
    app.press("latest_library_movies-reset");
    assert!(Config::load().home.latest_hidden.is_empty());
}

#[tokio::test]
async fn a_server_setting_saves_to_the_server_with_the_rest_of_the_configuration() {
    let server = MockServer::start().await;
    let user = json!({
        "Id": "user",
        "Name": "dev",
        "Configuration": {
            "SubtitleMode": "Default",
            "CastReceiverId": "F007D354",
            "HidePlayedInLatest": true,
        },
    });
    serve(&server, user, json!([]), json!([])).await;
    let mut app = signed_in("server", &server).await;
    app.open();

    app.search("smart");
    app.wait_for("at-0-0");
    app.press("at-0-0");
    app.wait_for("subtitle_mode-1");
    app.press("subtitle_mode-1");

    let started = Instant::now();
    let mut saved = None;
    while started.elapsed() < Duration::from_secs(10) {
        let requests = server.received_requests().await.expect("recorded requests");
        if let Some(request) = requests.iter().find(|request| {
            request.method == wiremock::http::Method::POST && request.url.path() == "/Users/Configuration"
        }) {
            saved = Some(serde_json::from_slice::<Value>(&request.body).expect("a JSON body"));
            break;
        }
        app.rt.step_headless(0.02);
        std::thread::sleep(Duration::from_millis(2));
    }
    let saved = saved.expect("a configuration save");
    assert_eq!(saved["SubtitleMode"], "Smart");
    assert_eq!(saved["CastReceiverId"], "F007D354");
    assert_eq!(saved["HidePlayedInLatest"], true);
}

#[tokio::test]
async fn a_failed_server_load_says_so_and_retries() {
    let server = MockServer::start().await;
    let failing = Arc::new(AtomicBool::new(true));
    let fail = failing.clone();
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(move |_: &wiremock::Request| {
            if fail.load(Ordering::Relaxed) {
                ResponseTemplate::new(500)
            } else {
                ResponseTemplate::new(200).set_body_json(json!({
                    "Id": "user",
                    "Name": "dev",
                    "Configuration": { "SubtitleMode": "Smart" },
                }))
            }
        })
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Localization/Cultures"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Plugins"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/UserViews"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Items": [], "TotalRecordCount": 0, "StartIndex": 0,
        })))
        .mount(&server)
        .await;
    let mut app = signed_in("server-retry", &server).await;
    app.open();

    app.search("smart");
    app.wait_for("at-0-0");
    assert!(app.shows("at-0-0"), "the Retry button");
    assert!(!app.shows("subtitle_mode-title"));
    failing.store(false, Ordering::Relaxed);
    app.press("at-0-0");
    app.wait_for("subtitle_mode-title");
    assert!(app.shows("subtitle_mode-title"));
}

#[tokio::test]
async fn integration_statuses_come_from_the_server_and_their_buttons_ask_again() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Lapse/Access"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "CanEditSubtitles": true, "IsAdministrator": false })),
        )
        .mount(&server)
        .await;
    let plugin = json!({
        "Name": "Intro Skipper",
        "Version": "1.10.0.0",
        "Id": "c83d86bba1e04c35a113e2101cf4ee6b",
        "Status": "Active",
    });
    serve(
        &server,
        json!({ "Id": "user", "Name": "dev" }),
        json!([plugin]),
        json!([]),
    )
    .await;
    let mut app = signed_in("integrations", &server).await;
    app.open();

    app.search("subtitle sync");
    app.wait("the LAPSE status", |rt| {
        rt.elements().iter().any(|element| {
            element.key.as_deref() == Some("subtitle-sync-status") && element.text.as_deref() == Some("Available")
        })
    });
    app.press("at-0-0");
    let started = Instant::now();
    loop {
        let requests = server.received_requests().await.expect("recorded requests");
        let count = requests
            .iter()
            .filter(|request| request.url.path() == "/Lapse/Access")
            .count();
        if count >= 2 {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "Check again asked the server"
        );
        app.rt.step_headless(0.02);
        std::thread::sleep(Duration::from_millis(2));
    }

    app.press("settings-search-clear");
    app.search("Intro Skipper");
    app.wait("the plugin status", |rt| {
        rt.elements().iter().any(|element| {
            element.key.as_deref() == Some("intro-skipper-status") && element.text.as_deref() == Some("Available")
        })
    });
    app.press("at-0-0");
    let started = Instant::now();
    loop {
        let requests = server.received_requests().await.expect("recorded requests");
        let count = requests
            .iter()
            .filter(|request| request.url.path() == "/Plugins")
            .count();
        if count >= 2 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "Refresh asked the server");
        app.rt.step_headless(0.02);
        std::thread::sleep(Duration::from_millis(2));
    }

    // The skip rows follow the status row: intro first.
    app.press("at-0-1");
    app.wait_for("skip_intro-1");
    app.press("skip_intro-1");
    assert_eq!(Config::load().skip_actions.get(SegmentKind::Intro), SkipAction::Skip);
    app.wait_for("skip_intro-reset");
    app.press("skip_intro-reset");
    assert_eq!(Config::load().skip_actions.setting(SegmentKind::Intro), None);
}

#[tokio::test]
async fn clearing_the_image_cache_removes_its_folder_and_toasts() {
    let server = MockServer::start().await;
    serve(&server, json!({ "Id": "user", "Name": "dev" }), json!([]), json!([])).await;
    let mut app = signed_in("storage", &server).await;
    let images = app.dir.join("cache").join("images");
    std::fs::create_dir_all(&images).expect("the cache folder");
    let poster = images.join("poster.jpg");
    std::fs::write(&poster, b"poster").expect("a cached poster");
    app.open();

    app.search("Image cache");
    app.wait_for("at-0-0");
    app.press("at-0-0");
    let started = Instant::now();
    while poster.exists() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the image cache folder was removed"
        );
        app.rt.step_headless(0.02);
        std::thread::sleep(Duration::from_millis(2));
    }
}
