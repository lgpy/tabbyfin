//! The cast button, panel, now-casting bar and player controller over the fake Chromecast: TVs
//! found, connecting, what plays with its controls, the TV's volume, stopping and leaving it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cast::Device;
use cast::fake::FakeDevice;
use jellyfin::models::BaseItemDto;
use rune::{Env, Key, KeyEvent, WheelEvent};
use serde_json::{Value, json};
use tabbyfin_core::config::Config;
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::session::Session;
use tabbyfin_engine::playback::PlayOptions;
use tabbyfin_engine::services::Services;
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
}

fn answer(request: &Request, state: &Server) -> ResponseTemplate {
    let path = request.url.path();
    if path == "/SyncPlay/List" {
        return ResponseTemplate::new(200).set_body_json(state.groups.lock().expect("groups").clone());
    }
    if path.starts_with("/SyncPlay/") && request.method == "POST" {
        return ResponseTemplate::new(204);
    }
    let empty = || json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 });
    let body = match path {
        "/UserViews" => fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/user_views.json")),
        "/UserItems/Resume" => fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/resume.json")),
        "/Shows/NextUp" => empty(),
        "/Items" => empty(),
        "/Items/d265861eae31cee1d44b13adac305eac" => {
            fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/item_movie.json"))
        }
        _ => return ResponseTemplate::new(404),
    };
    ResponseTemplate::new(200).set_body_json(body)
}

struct CastApp {
    rt: Runtime,
    server: MockServer,
    device: FakeDevice,
    dir: std::path::PathBuf,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl Drop for CastApp {
    fn drop(&mut self) {
        Config::flush_stores();
        // SAFETY: the guard is still held, see `casting_app`.
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn casting_app(name: &str) -> CastApp {
    let server = MockServer::start().await;
    let state = Arc::new(Server {
        groups: Mutex::new(vec![json!({
            "GroupId": "g1",
            "GroupName": "Movie night",
            "State": "Idle",
            "Participants": []
        })]),
    });
    Mock::given(any())
        .respond_with(move |request: &Request| answer(request, &state))
        .mount(&server)
        .await;
    let device = FakeDevice::start().await.expect("the fake device starts");
    let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
    let dir = std::env::temp_dir().join(format!("tabbyfin-rune-cast-{}-{name}", std::process::id()));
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
    let addr = device.addr();
    rt.state
        .browser_mut()
        .expect("signed in")
        .services
        .cast
        .add_device(Device {
            id: "fake-tv".into(),
            name: "Living room TV".into(),
            model: "Chromecast".into(),
            address: addr.ip(),
            port: addr.port(),
            running_app: None,
        });
    rt.state.redraw();
    let mut app = CastApp {
        rt,
        server,
        device,
        dir,
        _serial: serial,
    };
    app.until("the cast button", |app| app.rt.find("cast").is_some());
    app
}

impl CastApp {
    fn services(&self) -> &Services {
        &self.rt.state.browser().expect("signed in").services
    }

    fn until(&mut self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let started = Instant::now();
        while !done(self) {
            assert!(
                started.elapsed() < Duration::from_secs(15),
                "timed out waiting for {what}"
            );
            self.rt.step_headless(0.016);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..30 {
            self.rt.step_headless(1. / 60.);
        }
    }

    fn at(&self, key: &str) -> (f32, f32) {
        self.rt.find(key).unwrap_or_else(|| panic!("the {key} element"))
    }

    fn press(&mut self, key: &str) {
        self.settle();
        let (x, y) = self.at(key);
        self.click(x, y);
    }

    /// Presses the element at a fraction of its width, for sliders.
    fn press_at(&mut self, key: &str, across: f32) {
        self.settle();
        let rect = self
            .rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .map(|element| element.rect)
            .unwrap_or_else(|| panic!("the {key} element"));
        self.click(rect[0] + rect[2] * across, rect[1] + rect[3] / 2.);
    }

    fn click(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.step_headless(1. / 60.);
        self.rt.pointer_down(x, y);
        self.rt.step_headless(1. / 60.);
        self.rt.pointer_up(x, y);
        self.rt.step_headless(1. / 60.);
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent::from(key));
        self.settle();
    }

    fn text(&self, key: &str) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.text)
    }

    fn commands(&self) -> Vec<String> {
        self.device
            .envelopes()
            .iter()
            .filter_map(|envelope| envelope["command"].as_str().map(str::to_owned))
            .collect()
    }

    fn count(&self, command: &str) -> usize {
        self.commands().iter().filter(|sent| *sent == command).count()
    }

    fn volumes(&self) -> Vec<f64> {
        self.device
            .messages()
            .iter()
            .filter(|message| message.payload["type"] == "SET_VOLUME")
            .filter_map(|message| message.payload["volume"]["level"].as_f64())
            .collect()
    }

    fn cast_to_tv(&mut self) {
        self.press("cast");
        self.until("the cast panel", |app| app.rt.find("cast-device-fake-tv").is_some());
        self.press("cast-device-fake-tv");
        self.until("the receiver to connect", |app| {
            app.services()
                .cast
                .session
                .as_ref()
                .is_some_and(|session| session.connected)
        });
        self.until("Identify", |app| app.commands().iter().any(|sent| sent == "Identify"));
    }

    fn play_movie(&mut self) -> BaseItemDto {
        let movie: BaseItemDto = serde_json::from_value(fixture(include_str!(
            "../../../../jellyfin/tests/fixtures/12.2/item_movie.json"
        )))
        .expect("the movie");
        self.rt
            .state
            .browser_mut()
            .expect("signed in")
            .services
            .play(&movie, PlayOptions::default());
        self.until("the casting player", |app| app.rt.find("controller-back").is_some());
        self.until("the TV playing", |app| {
            app.services().cast.casting().is_some_and(|casting| casting.playing)
        });
        movie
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
                started.elapsed() < Duration::from_secs(15),
                "timed out waiting for {path}"
            );
            self.rt.step_headless(0.016);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_panel_finds_the_tv_casts_to_it_and_stops_it() {
    let mut app = casting_app("panel").await;
    app.press("cast");
    app.until("the cast panel", |app| app.rt.find("cast-device-fake-tv").is_some());
    assert_eq!(app.text("cast-panel-title").as_deref(), Some("Cast to a TV"));
    assert!(app.rt.find("cast-now-playing").is_none(), "nothing plays yet");
    app.press("cast-device-fake-tv");
    app.until("the receiver to connect", |app| {
        app.services()
            .cast
            .session
            .as_ref()
            .is_some_and(|session| session.connected)
    });
    app.until("Identify", |app| app.commands().iter().any(|sent| sent == "Identify"));
    assert!(app.rt.find("cast-panel").is_none(), "picking a TV closes the panel");
    app.press("cast");
    app.until("the casting panel", |app| app.rt.find("cast-stop").is_some());
    assert!(app.rt.find("cast-disconnect").is_some());
    app.press("cast-device-fake-tv");
    app.settle();
    assert!(
        app.rt.find("cast-panel").is_some(),
        "the TV in use keeps the panel open"
    );
    app.press("cast-stop");
    app.until("the cast to stop", |app| !app.services().is_casting());
    assert!(app.rt.find("cast-panel").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn leaving_the_tv_playing_disconnects_without_stopping_it() {
    let mut app = casting_app("disconnect").await;
    app.cast_to_tv();
    app.press("cast");
    app.until("the disconnect link", |app| app.rt.find("cast-disconnect").is_some());
    app.press("cast-disconnect");
    app.until("the cast to disconnect", |app| !app.services().is_casting());
    assert!(app.device.is_running(), "the TV goes on playing");
    assert!(!app.commands().iter().any(|sent| sent == "STOP"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_controller_drives_the_tv_and_back_leaves_the_now_casting_bar() {
    let mut app = casting_app("controller").await;
    app.cast_to_tv();
    app.play_movie();
    assert_eq!(app.text("controller-title").as_deref(), Some("Test Movie (2024)"));
    for key in [
        "controller-audio",
        "controller-subtitles",
        "controller-chapters",
        "controller-version",
    ] {
        assert!(app.rt.find(key).is_some(), "the {key} chip");
    }
    let pauses = app.count("PlayPause");
    app.press("controller-play");
    app.until("the pause to reach the TV", |app| app.count("PlayPause") > pauses);

    let seeks = app.count("Seek");
    app.press("controller-back-10");
    app.until("the back seek", |app| app.count("Seek") > seeks);
    app.press("controller-forward-10");
    app.until("the forward seek", |app| app.count("Seek") > seeks + 1);

    app.press_at("controller-volume", 0.25);
    app.until("the TV volume", |app| {
        app.volumes().iter().any(|level| (level - 0.25).abs() < 0.05)
    });
    assert!(
        !app.commands().iter().any(|sent| sent.contains("Volume")),
        "the volume is the TV's, not a receiver command"
    );

    app.press("controller-back");
    app.until("the now-casting bar", |app| app.rt.find("now-casting").is_some());
    assert!(app.rt.find("controller-back").is_none());
    let pauses = app.count("PlayPause");
    app.press("now-casting-pause");
    app.until("the bar's pause", |app| app.count("PlayPause") > pauses);
    app.press("now-casting");
    app.until("the player again", |app| app.rt.find("controller-back").is_some());
    assert!(app.rt.find("now-casting").is_none());

    app.press("controller-stop");
    app.until("the cast to stop", |app| !app.services().is_casting());
    app.until("the player to close", |app| app.rt.find("controller-back").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_cast_panels_card_controls_the_tv_and_opens_the_player() {
    let mut app = casting_app("card").await;
    app.cast_to_tv();
    app.play_movie();
    app.press("controller-back");
    app.until("the now-casting bar", |app| app.rt.find("now-casting").is_some());
    app.press("cast");
    app.until("the cast card", |app| app.rt.find("cast-now-playing").is_some());
    assert_eq!(app.text("cast-card-title").as_deref(), Some("Test Movie (2024)"));
    let pauses = app.count("PlayPause");
    app.press("cast-card-play");
    app.until("the card's pause", |app| app.count("PlayPause") > pauses);
    let seeks = app.count("Seek");
    app.press("cast-card-forward");
    app.until("the card's seek", |app| app.count("Seek") > seeks);
    app.press_at("cast-card-volume", 0.25);
    app.until("the card's TV volume", |app| {
        app.volumes().iter().any(|level| (level - 0.25).abs() < 0.05)
    });
    app.press("cast-now-playing");
    app.until("the player again", |app| app.rt.find("controller-back").is_some());
    assert!(app.rt.find("cast-panel").is_none(), "the card closes the panel");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_controllers_track_menus_choose_what_plays_on_the_tv() {
    let mut app = casting_app("tracks").await;
    app.cast_to_tv();
    app.play_movie();
    app.press("controller-audio");
    app.until("the audio choices", |app| app.rt.find("controller-audio-2").is_some());
    app.press("controller-audio-2");
    app.until("the item played again with the other track", |app| {
        app.device
            .envelopes()
            .iter()
            .any(|envelope| envelope["command"] == "PlayNow" && envelope["options"]["audioStreamIndex"] == 2)
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_controllers_keys_drive_the_tv() {
    let mut app = casting_app("controller-keys").await;
    app.cast_to_tv();
    app.play_movie();
    let pauses = app.count("PlayPause");
    app.key(Key::Text(" ".into()));
    app.until("the pause", |app| app.count("PlayPause") > pauses);
    let seeks = app.count("Seek");
    app.key(Key::Right);
    app.until("the forward seek", |app| app.count("Seek") > seeks);
    app.key(Key::Left);
    app.until("the back seek", |app| app.count("Seek") > seeks + 1);
    let volume = app.services().cast.casting().expect("casting").volume;
    app.key(Key::Up);
    app.until("the volume up", |app| {
        app.services()
            .cast
            .casting()
            .is_some_and(|casting| (casting.volume - (volume + 5.).min(100.)).abs() < 0.5)
    });
    app.key(Key::Down);
    app.until("the volume down", |app| {
        app.services()
            .cast
            .casting()
            .is_some_and(|casting| (casting.volume - volume).abs() < 0.5)
    });
    app.key(Key::Text("m".into()));
    app.until("the mute", |app| {
        app.services().cast.casting().is_some_and(|casting| casting.muted)
    });
    app.key(Key::Text("N".into()));
    app.until("the next", |app| app.commands().iter().any(|sent| sent == "NextTrack"));
    app.key(Key::Text("P".into()));
    app.until("the previous", |app| {
        app.commands().iter().any(|sent| sent == "PreviousTrack")
    });
    let seeks = app.count("Seek");
    app.key(Key::PageDown);
    app.until("the next chapter", |app| app.count("Seek") > seeks);
    app.key(Key::PageUp);
    app.until("the previous chapter", |app| app.count("Seek") > seeks + 1);
    let before = app.services().cast.casting().expect("casting").volume;
    app.rt.wheel_event(WheelEvent::new(0.0, 90.0).at(640., 400.));
    app.rt.step_headless(1. / 60.);
    app.settle();
    app.until("the wheel volume", |app| {
        app.services()
            .cast
            .casting()
            .is_some_and(|casting| (casting.volume - before).abs() > 0.5)
    });
    app.key(Key::Escape);
    app.until("the now-casting bar", |app| app.rt.find("now-casting").is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_cast_panels_keys_walk_and_operate_it() {
    let mut app = casting_app("panel-keys").await;
    app.press("cast");
    app.until("the cast panel", |app| app.rt.find("cast-device-fake-tv").is_some());
    app.rt.update(|_, tx| tx.focus("cast-device-fake-tv", true));
    app.settle();
    app.key(Key::Enter);
    app.until("the receiver to connect", |app| {
        app.services()
            .cast
            .session
            .as_ref()
            .is_some_and(|session| session.connected)
    });
    assert!(app.rt.find("cast-panel").is_none(), "Enter picks the TV");
    app.press("cast");
    app.until("the casting panel", |app| app.rt.find("cast-stop").is_some());
    app.rt.update(|_, tx| tx.focus("cast-stop", true));
    app.settle();
    app.key(Key::Backspace);
    assert!(app.rt.find("cast-panel").is_none(), "Backspace closes the panel");
    app.press("cast");
    app.until("the casting panel again", |app| app.rt.find("cast-stop").is_some());
    app.rt.update(|_, tx| tx.focus("cast-stop", true));
    app.settle();
    app.key(Key::Enter);
    app.until("the cast to stop", |app| !app.services().is_casting());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enter_confirms_stopping_the_cast_first() {
    let mut app = casting_app("stop-first-enter").await;
    app.cast_to_tv();
    app.press("syncplay");
    app.until("the group to join", |app| app.rt.find("syncplay-join-g1").is_some());
    app.press("syncplay-join-g1");
    app.until("the stop casting dialog", |app| app.rt.find("dialog-main").is_some());
    app.key(Key::Enter);
    app.until("the cast to stop", |app| !app.services().is_casting());
    let body = app.posted("/SyncPlay/Join").await;
    assert_eq!(body["GroupId"], "g1");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn joining_a_group_while_casting_asks_and_stops_the_cast_first() {
    let mut app = casting_app("stop-first").await;
    app.cast_to_tv();
    app.press("syncplay");
    app.until("the group to join", |app| app.rt.find("syncplay-join-g1").is_some());
    app.press("syncplay-join-g1");
    app.until("the stop casting dialog", |app| app.rt.find("dialog-main").is_some());
    assert_eq!(app.text("dialog-title").as_deref(), Some("Stop casting to join?"));
    app.press("dialog-main");
    app.until("the cast to stop", |app| !app.services().is_casting());
    let body = app.posted("/SyncPlay/Join").await;
    assert_eq!(body["GroupId"], "g1");
}
