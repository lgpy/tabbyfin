//! The SyncPlay button and panel over a fixture server: groups, joining, the group's queue,
//! errors with Retry, and the panel's keyboard.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jellyfin::{GroupInfo, GroupState, PlayQueue, QueueItem, RepeatMode, ShuffleMode};
use rune::{Env, Key, KeyEvent, Mods};
use serde_json::{Value, json};
use tabbyfin_core::config::Config;
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::session::Session;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::credentials::{FileOnlyStore, KeyringFileStore};
use crate::screens::{State, spec};

type Runtime = rune::Runtime<State>;

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("the fixture is JSON")
}

struct Server {
    groups: Mutex<Vec<Value>>,
    fail: AtomicBool,
}

fn answer(request: &Request, state: &Server) -> ResponseTemplate {
    let path = request.url.path();
    if path == "/SyncPlay/List" {
        if state.fail.load(Ordering::Relaxed) {
            return ResponseTemplate::new(500).set_body_json(json!({ "Message": "boom" }));
        }
        return ResponseTemplate::new(200).set_body_json(state.groups.lock().expect("groups").clone());
    }
    if path.starts_with("/SyncPlay/") {
        return ResponseTemplate::new(204);
    }
    let empty = || json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 });
    let body = match path {
        "/UserViews" => fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/user_views.json")),
        "/UserItems/Resume" => fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/resume.json")),
        "/Shows/NextUp" => empty(),
        "/Items" => empty(),
        _ => return ResponseTemplate::new(404),
    };
    ResponseTemplate::new(200).set_body_json(body)
}

fn group(id: &str, name: &str, state: GroupState, participants: &[&str]) -> GroupInfo {
    GroupInfo {
        group_id: id.into(),
        group_name: name.into(),
        state,
        participants: participants.iter().map(|name| (*name).to_owned()).collect(),
    }
}

fn queue(items: &[&str], playing: i32) -> PlayQueue {
    PlayQueue {
        reason: "NewPlaylist".into(),
        playlist: items
            .iter()
            .map(|id| QueueItem {
                item_id: (*id).into(),
                playlist_item_id: (*id).into(),
            })
            .collect(),
        playing_item_index: playing,
        start_position_ticks: Default::default(),
        is_playing: true,
        shuffle_mode: ShuffleMode::Sorted,
        repeat_mode: RepeatMode::RepeatNone,
    }
}

struct Browsing {
    rt: Runtime,
    server: MockServer,
    state: Arc<Server>,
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

async fn browsing(name: &str, groups: Vec<Value>) -> Browsing {
    let server = MockServer::start().await;
    let server_state = Arc::new(Server {
        groups: Mutex::new(groups),
        fail: AtomicBool::new(false),
    });
    let mock_state = server_state.clone();
    Mock::given(any())
        .respond_with(move |request: &Request| answer(request, &mock_state))
        .mount(&server)
        .await;
    let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
    let dir = std::env::temp_dir().join(format!("tabbyfin-rune-syncplay-{}-{name}", std::process::id()));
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
        state: server_state,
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

    fn settle(&mut self) {
        for _ in 0..30 {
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

    fn key(&mut self, event: KeyEvent) {
        self.rt.key(event);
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

    fn set_up_group(&mut self) {
        let services = &mut self.rt.state.browser_mut().expect("signed in").services;
        services.syncplay.group = Some(group("g", "Movie night", GroupState::Playing, &["dev", "ana"]));
        services.syncplay.queue = Some(queue(&["a", "b", "c"], 1));
        services.syncplay.names.insert("a".into(), "First Movie".into());
        services.syncplay.names.insert("b".into(), "Second Movie".into());
        services.syncplay.names.insert("c".into(), "Third Movie".into());
        self.rt.state.redraw();
        self.settle();
    }

    async fn posted(&mut self, path: &str) -> Value {
        let started = Instant::now();
        loop {
            let body = {
                let requests = self.server.received_requests().await.unwrap_or_default();
                requests
                    .iter()
                    .find(|request| request.method == "POST" && request.url.path() == path)
                    .map(|request| serde_json::from_slice(&request.body).expect("the request body"))
            };
            if let Some(body) = body {
                return body;
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "timed out waiting for {path}"
            );
            self.rt.step_headless(0.016);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[tokio::test]
async fn the_panel_lists_the_groups_and_joins_one() {
    let listed = vec![json!({
        "GroupId": "g1",
        "GroupName": "Movie night",
        "State": "Playing",
        "Participants": ["ana", "bo"]
    })];
    let mut app = browsing("join", listed).await;
    app.wait_for("syncplay");
    app.press("syncplay");
    app.wait_for("syncplay-join-g1");
    assert_eq!(app.text("syncplay-title").as_deref(), Some("Watch together"));
    app.press("syncplay-join-g1");
    let body = app.posted("/SyncPlay/Join").await;
    assert_eq!(body["GroupId"], "g1");
    assert!(app.rt.find("syncplay-panel").is_none(), "joining closes the panel");
}

#[tokio::test]
async fn a_failed_listing_says_so_and_retries() {
    let listed = vec![json!({
        "GroupId": "g1",
        "GroupName": "Movie night",
        "State": "Idle",
        "Participants": []
    })];
    let mut app = browsing("retry", listed).await;
    app.state.fail.store(true, Ordering::Relaxed);
    app.wait_for("syncplay");
    app.press("syncplay");
    app.wait_for("syncplay-groups-error");
    app.state.fail.store(false, Ordering::Relaxed);
    app.press("syncplay-retry");
    app.wait_for("syncplay-join-g1");
    assert!(app.rt.find("syncplay-groups-error").is_none());
}

#[tokio::test]
async fn new_group_names_it_after_the_user() {
    let mut app = browsing("new-group", Vec::new()).await;
    app.wait_for("syncplay");
    app.press("syncplay");
    app.wait_for("syncplay-new-group");
    app.press("syncplay-new-group");
    let body = app.posted("/SyncPlay/New").await;
    assert_eq!(body["GroupName"], "dev's group");
    assert!(app.rt.find("syncplay-panel").is_none());
}

#[tokio::test]
async fn the_groups_panel_shows_its_state_members_and_queue() {
    let mut app = browsing("group", Vec::new()).await;
    app.wait_for("syncplay");
    app.set_up_group();
    app.press("syncplay");
    app.wait_for("syncplay-panel");
    app.settle();
    assert_eq!(app.text("syncplay-title").as_deref(), Some("Movie night"));
    assert_eq!(app.text("syncplay-status").as_deref(), Some("Playing"));
    assert_eq!(app.text("syncplay-watching").as_deref(), Some("Watching · 2"));
    app.wait_for("syncplay-member-dev");
    app.wait_for("syncplay-queue-a");
    app.wait_for("syncplay-queue-b");
    app.wait_for("syncplay-queue-c");

    app.press("syncplay-queue-c");
    let body = app.posted("/SyncPlay/SetPlaylistItem").await;
    assert_eq!(body["PlaylistItemId"], "c");
    assert!(
        app.rt.find("syncplay-panel").is_none(),
        "playing an entry closes the panel"
    );

    app.press("syncplay");
    app.wait_for("syncplay-panel");
    app.press("syncplay-queue-a-down");
    let body = app.posted("/SyncPlay/MovePlaylistItem").await;
    assert_eq!(body["PlaylistItemId"], "a");
    assert_eq!(body["NewIndex"], 1);

    app.press("syncplay-queue-c-remove");
    let body = app.posted("/SyncPlay/RemoveFromPlaylist").await;
    assert_eq!(body["PlaylistItemIds"], json!(["c"]));

    app.press("syncplay-shuffle");
    let body = app.posted("/SyncPlay/SetShuffleMode").await;
    assert_eq!(body["Mode"], "Shuffle");
    assert!(app.rt.find("syncplay-panel").is_some(), "shuffle leaves the panel open");

    app.press("syncplay-repeat");
    let body = app.posted("/SyncPlay/SetRepeatMode").await;
    assert!(body["Mode"].is_string());
    assert!(app.rt.find("syncplay-panel").is_some(), "repeat leaves the panel open");

    app.press("syncplay-leave");
    app.posted("/SyncPlay/Leave").await;
    assert!(app.rt.find("syncplay-panel").is_none());
}

#[tokio::test]
async fn the_panel_keys_move_remove_and_play_queue_entries() {
    let mut app = browsing("keys", Vec::new()).await;
    app.wait_for("syncplay");
    app.set_up_group();
    app.press("syncplay");
    app.wait_for("syncplay-queue-b");
    app.rt.update(|_, tx| tx.focus("syncplay-queue-b", true));
    app.settle();
    assert_eq!(app.focused().as_deref(), Some("syncplay-queue-b"));

    app.key(KeyEvent {
        key: Key::Up,
        mods: Mods::ALT,
    });
    let body = app.posted("/SyncPlay/MovePlaylistItem").await;
    assert_eq!(body["PlaylistItemId"], "b");
    assert_eq!(body["NewIndex"], 0);

    app.rt.update(|_, tx| tx.focus("syncplay-queue-b", true));
    app.settle();
    app.key(KeyEvent::from(Key::Delete));
    let body = app.posted("/SyncPlay/RemoveFromPlaylist").await;
    assert_eq!(body["PlaylistItemIds"], json!(["b"]));

    app.rt.update(|_, tx| tx.focus("syncplay-queue-a", true));
    app.settle();
    app.key(KeyEvent::from(Key::Enter));
    let body = app.posted("/SyncPlay/SetPlaylistItem").await;
    assert_eq!(body["PlaylistItemId"], "a");
    assert!(app.rt.find("syncplay-panel").is_none());

    app.press("syncplay");
    app.wait_for("syncplay-panel");
    app.key(KeyEvent::from(Key::Backspace));
    assert!(app.rt.find("syncplay-panel").is_none(), "Backspace closes the panel");
}
