//! The downloads page and the offline launch, driven headlessly: what each row shows and does,
//! the keyboard walking its rows, the offline tag, and reconnecting when the server answers.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::{Env, Key};
use serde_json::{Value, json};
use tabbyfin_core::config::{Config, SavedServer};
use tabbyfin_core::credentials::{Credentials, fallback_path_in, write_private};
use tabbyfin_core::downloads::{ITEM_FILE, LocalItem, item_dir, save_session, write_json};
use tabbyfin_core::session::SavedSession;
use tabbyfin_engine::downloads::DownloadState;
use tabbyfin_i18n::tr;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::browse::gallery::tests::{Gallery, gallery};
use crate::credentials::{FileOnlyStore, KeyringFileStore};
use crate::screens::{Screen, spec};

const AUTH: &str = include_str!("../../../../jellyfin/tests/fixtures/12.2/authenticate.json");
const PUBLIC_INFO: &str = include_str!("../../../../jellyfin/tests/fixtures/12.2/public_info.json");
const SERVER_ID: &str = "a93d3c61bce64f4d8e8456ddf14de713";
const USER_ID: &str = "404bcc4911024851afa0bb88dc53cdf8";

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("the fixture is JSON")
}

fn movie(id: &str, name: &str) -> BaseItemDto {
    BaseItemDto {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: BaseItemKind::Movie,
        ..Default::default()
    }
}

/// The gallery's runtime with the Downloads page over it, seeded with `entries`.
fn page(name: &str, entries: Vec<(BaseItemDto, DownloadState)>) -> Gallery {
    let mut on = gallery(name);
    on.rt.update(move |state: &mut State, tx: &mut rune::Tx| {
        if let Some(browser) = state.browser_mut() {
            for (item, state) in entries {
                browser.services.downloads.seed(item, state);
            }
            browser.open_downloads(tx);
        }
    });
    on.settle();
    on
}

fn download_state(on: &Gallery, id: &str) -> Option<DownloadState> {
    on.rt.state.browser().expect("signed in").services.downloads.state(id)
}

fn text(on: &Gallery, key: &str) -> Option<String> {
    on.rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .and_then(|element| element.text)
}

fn has_label(rt: &rune::Runtime<State>, label: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| !element.exiting && element.label.as_deref() == Some(label))
}

fn has_text(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| !element.exiting && element.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// A press without the long settle, so what a press queued is seen as it was asked for.
fn click(on: &mut Gallery, key: &str) {
    let (x, y) = on.at(key);
    on.rt.pointer_move(x, y);
    on.rt.step_headless(1. / 60.);
    on.rt.pointer_down(x, y);
    on.rt.pointer_up(x, y);
    on.rt.step_headless(1. / 60.);
}

#[test]
fn a_finished_download_has_delete_and_a_running_one_has_pause() {
    let on = page(
        "downloads-rows",
        vec![
            (movie("done-1", "Heat"), DownloadState::Done { size: 3_100_000_000 }),
            (
                movie("going-1", "Frankenstein"),
                DownloadState::Downloading {
                    done: 1_250_000_000,
                    total: Some(2_500_000_000),
                },
            ),
        ],
    );
    assert_eq!(text(&on, "downloads-title").as_deref(), Some("Downloads"));
    let summary = text(&on, "downloads-summary").expect("the summary");
    assert!(
        summary.starts_with("2 items · 4.3 GB on this device"),
        "the summary counts what's taken: {summary}"
    );
    assert!(has_label(&on.rt, "Heat") && has_label(&on.rt, "Frankenstein"));
    assert!(on.shows("download-play-done-1"));
    assert!(on.shows("download-delete-done-1"));
    assert!(on.shows("download-pause-going-1"));
    assert!(on.shows("download-cancel-going-1"));
    assert!(!on.shows("download-resume-going-1"));
    assert_eq!(text(&on, "download-progress-going-1").as_deref(), Some("50%"));
    assert_eq!(text(&on, "download-detail-done-1").as_deref(), Some("3.1 GB"));
    assert_eq!(text(&on, "download-detail-going-1").as_deref(), Some("2.5 GB"));
}

#[test]
fn pause_resume_and_delete_do_what_they_say() {
    let mut on = page(
        "downloads-actions",
        vec![
            (movie("done-1", "Heat"), DownloadState::Done { size: 100 }),
            (
                movie("going-1", "Frankenstein"),
                DownloadState::Downloading {
                    done: 50,
                    total: Some(100),
                },
            ),
        ],
    );
    click(&mut on, "download-pause-going-1");
    assert_eq!(download_state(&on, "going-1"), Some(DownloadState::Paused));
    on.settle();
    assert!(on.shows("download-resume-going-1"));
    assert!(!on.shows("download-pause-going-1"));

    click(&mut on, "download-resume-going-1");
    assert_eq!(download_state(&on, "going-1"), Some(DownloadState::Queued));

    click(&mut on, "download-delete-done-1");
    assert_eq!(download_state(&on, "done-1"), None, "Heat is gone");
    on.settle();
    assert!(!has_label(&on.rt, "Heat"));
}

#[test]
fn a_failed_download_keeps_retry_and_remove() {
    let mut on = page(
        "downloads-failed",
        vec![(movie("bad-1", "Broken"), DownloadState::Failed("No room.".to_owned()))],
    );
    assert_eq!(text(&on, "download-detail-bad-1").as_deref(), Some("Failed: No room."));
    assert!(on.shows("download-retry-bad-1") && on.shows("download-remove-bad-1"));
    click(&mut on, "download-retry-bad-1");
    assert_eq!(download_state(&on, "bad-1"), Some(DownloadState::Queued));
}

#[test]
fn removing_a_failed_download_takes_it_off_the_page() {
    let mut on = page(
        "downloads-remove-failed",
        vec![(movie("bad-2", "Broken"), DownloadState::Failed("No room.".to_owned()))],
    );
    click(&mut on, "download-remove-bad-2");
    assert_eq!(download_state(&on, "bad-2"), None);
}

#[test]
fn a_paused_download_offers_resume_and_cancel() {
    let on = page(
        "downloads-paused",
        vec![(movie("paused-1", "Heat"), DownloadState::Paused)],
    );
    assert!(on.shows("download-resume-paused-1"));
    assert!(on.shows("download-cancel-paused-1"));
    assert!(!on.shows("download-pause-paused-1"));
    assert_eq!(text(&on, "download-state-paused-1").as_deref(), Some("Paused"));
    assert!(has_label(&on.rt, "Resume"));
}

#[test]
fn play_starts_playback() {
    let mut on = page(
        "downloads-play",
        vec![(movie("done-1", "Heat"), DownloadState::Done { size: 100 })],
    );
    click(&mut on, "download-play-done-1");
    assert!(
        on.rt.state.browser().expect("signed in").services.playback.is_active(),
        "Play asked the engine to play the download"
    );
    on.rt.state.browser_mut().expect("signed in").services.end();
}

#[test]
fn a_row_opens_the_item() {
    let mut on = page(
        "downloads-open",
        vec![(movie("done-1", "Heat"), DownloadState::Done { size: 100 })],
    );
    click(&mut on, "at-0-0");
    on.settle();
    assert!(
        on.rt.state.page::<DownloadsPage>().is_none(),
        "the row opened the item's page over Downloads"
    );
}

#[test]
fn the_arrows_walk_the_rows_and_enter_opens_the_focused_one() {
    let mut on = page(
        "downloads-keys",
        vec![
            (movie("one", "First"), DownloadState::Paused),
            (movie("two", "Second"), DownloadState::Paused),
        ],
    );
    on.key(Key::Down);
    assert_eq!(on.focused().as_deref(), Some("at-0-0"));
    on.key(Key::Right);
    assert_eq!(on.focused().as_deref(), Some("at-0-1"));
    on.key(Key::Enter);
    on.settle();
    assert!(on.rt.state.page::<DownloadsPage>().is_none(), "Enter opened the item");
}

#[test]
fn an_empty_page_says_nothing_is_downloaded() {
    let on = page("downloads-empty", Vec::new());
    assert_eq!(text(&on, "downloads-title").as_deref(), Some("Downloads"));
    assert!(!on.shows("downloads-summary"));
    assert!(has_text(&on.rt, "Nothing downloaded yet"));
    assert!(!on.shows("downloads-space"));
}

#[test]
fn a_transfer_shows_how_far_along_it_is() {
    let (line, bar) = status(
        &DownloadState::Downloading {
            done: 500_000_000,
            total: Some(2_000_000_000),
        },
        false,
    );
    assert_eq!(line, "500.0 MB of 2.0 GB · 25%");
    assert_eq!(bar, Some(0.25));
}

#[test]
fn a_queued_download_says_when_it_waits_for_wifi() {
    assert_eq!(status(&DownloadState::Queued, false).0, "Waiting to download");
    assert_eq!(status(&DownloadState::Queued, true).0, "Waiting for Wi-Fi");
    assert_eq!(space_summary(2, 1_000_000_000, None), "2 items · 1.0 GB on this device");
    assert_eq!(
        space_summary(1, 1_000_000_000, Some(2_000_000_000)),
        "1 item · 1.0 GB on this device · 2.0 GB free"
    );
    assert_eq!(left_text(Duration::from_secs(45)), "45 s", "seconds under a minute");
    assert_eq!(left_text(Duration::from_secs(61)), "2 min", "minutes rounded up");
}

/// A temporary config and downloads directory, serialized with every other test that sets the
/// process-wide variable.
struct ConfigDir {
    _serial: MutexGuard<'static, ()>,
    dir: PathBuf,
}

impl ConfigDir {
    fn new(name: &str) -> Self {
        let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
        let dir = std::env::temp_dir().join(format!("tabbyfin-rune-downloads-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temporary config directory");
        // SAFETY: every test that touches the config or downloads holds the crate-wide guard
        // while the variable is set.
        unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
        Self { _serial: serial, dir }
    }
}

impl Drop for ConfigDir {
    fn drop(&mut self) {
        Config::flush_stores();
        // SAFETY: the guard is still held, see `new`.
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A runtime launched as the app launches: the current account saved with its token, and, when
/// `downloads` is set, one finished download on disk so an unreachable server opens its downloads
/// offline.
fn launching(name: &str, url: String, downloads: bool) -> (ConfigDir, rune::Runtime<State>) {
    let dir = ConfigDir::new(name);
    let saved = SavedServer {
        url,
        server_id: SERVER_ID.into(),
        user_id: USER_ID.into(),
        username: "dev".into(),
        server_name: Some("tabbyfin dev".into()),
    };
    Config::update_and_store_sign_ins(|config| config.use_account(saved.clone()));
    write_private(&fallback_path_in(&dir.dir, &saved.credential_account()), "saved-token").expect("the token file");
    let auth = fixture(AUTH);
    let info = fixture(PUBLIC_INFO);
    let account = saved.credential_account();
    if downloads {
        let item = movie("done-1", "Heat");
        let local: LocalItem = serde_json::from_value(json!({
            "item": item,
            "source": { "Id": "source", "Container": "mkv", "MediaStreams": [] },
            "file": "media.mkv",
            "size": 5,
            "verified_size": 5,
        }))
        .expect("a local item");
        let folder = item_dir(&account, &item.id);
        write_json(&folder.join(ITEM_FILE), &local).expect("item.json");
        std::fs::write(folder.join("media.mkv"), b"hello").expect("the media file");
    }
    let user: jellyfin::models::UserDto = serde_json::from_value(auth["User"].clone()).expect("the fixture user");
    let server: jellyfin::models::PublicSystemInfo = serde_json::from_value(info).expect("the fixture server");
    save_session(&account, &SavedSession { user, server });
    Config::flush_stores();

    let store = KeyringFileStore::with_platform(Arc::new(FileOnlyStore), dir.dir.clone());
    let state = State::new(Config::load(), Credentials::new(Arc::new(store)));
    let mut rt = spec()
        .with_state(state)
        .headless_runtime((1280., 860.), Env::new(true, 1.));
    rt.step_headless(0.);
    (dir, rt)
}

fn wait(rt: &mut rune::Runtime<State>, what: &str, done: impl Fn(&rune::Runtime<State>) -> bool) {
    let started = Instant::now();
    while !done(rt) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn click_at(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("the {key} element"));
    rt.pointer_move(x, y);
    rt.step_headless(1. / 60.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.step_headless(1. / 60.);
}

fn element_text(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .and_then(|element| element.text)
}

#[tokio::test]
async fn an_unreachable_launch_opens_the_downloads_offline_and_reconnects() {
    let server = MockServer::start().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(move |_: &wiremock::Request| {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(503)
            } else {
                ResponseTemplate::new(200).set_body_string(PUBLIC_INFO)
            }
        })
        .mount(&server)
        .await;
    let auth = fixture(AUTH);
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .mount(&server)
        .await;

    let (_dir, mut rt) = launching("offline-reconnect", server.uri(), true);
    wait(&mut rt, "the offline screen", |rt| rt.state.screen == Screen::SignedIn);
    for _ in 0..30 {
        rt.step_headless(1. / 60.);
    }
    let browser = rt.state.browser().expect("signed in");
    assert!(!browser.services.online, "opened offline");
    assert_eq!(element_text(&rt, "downloads-title").as_deref(), Some("Downloads"));
    assert!(has_label(&rt, "Heat"), "the finished download is listed");
    assert!(rt.find("offline-tag").is_some(), "the bar says the account is offline");
    assert!(rt.find("tab-home").is_none(), "no tabs offline");
    assert!(rt.find("search").is_none(), "no search offline");
    assert!(rt.find("back").is_none(), "Downloads is the offline root");
    assert!(rt.find("at-0-0").is_some(), "the download row");

    // A press on a row opens nothing offline.
    let (x, y) = rt.find("at-0-0").expect("the row");
    rt.pointer_move(x, y);
    rt.step_headless(1. / 60.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.step_headless(1. / 60.);
    assert!(rt.state.page::<DownloadsPage>().is_some(), "still on Downloads");
    assert!(rt.find("downloads-title").is_some());

    // The reconnect is due after core's first wait: advance the clock past it.
    wait(&mut rt, "the server to answer", |rt| {
        rt.state.browser().is_some_and(|browser| browser.services.online)
    });
    for _ in 0..10 {
        rt.step_headless(1. / 60.);
    }
    assert!(calls.load(Ordering::SeqCst) >= 2, "the reconnect asked again");
    assert!(rt.find("offline-tag").is_none(), "the tag is gone online");
    assert!(rt.find("tab-home").is_some(), "the tabs are back");
    assert!(
        rt.elements()
            .into_iter()
            .any(|element| element.text.as_deref().is_some_and(|text| text.contains("back online"))),
        "the back-online toast"
    );
}

#[tokio::test]
async fn an_expired_reconnect_goes_back_to_sign_in() {
    let server = MockServer::start().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(move |_: &wiremock::Request| {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(503)
            } else {
                ResponseTemplate::new(401)
            }
        })
        .mount(&server)
        .await;

    let (_dir, mut rt) = launching("offline-expired", server.uri(), true);
    wait(&mut rt, "the offline screen", |rt| rt.state.screen == Screen::SignedIn);
    for _ in 0..30 {
        rt.step_headless(1. / 60.);
    }
    wait(&mut rt, "the reconnect's refusal", |rt| {
        rt.state.screen != Screen::SignedIn
    });
    assert_eq!(rt.state.screen, Screen::Address);
    assert_eq!(
        rt.state.error.as_ref().map(|error| error.message_id.as_str()),
        Some("shell-error-expired")
    );
    assert!(rt.state.browser().is_none());
    assert!(calls.load(Ordering::SeqCst) >= 2);
}

#[test]
fn time_left_comes_from_the_pace_once_a_transfer_has_run_a_while() {
    let mut page = DownloadsPage {
        seen: HashMap::new(),
        free: None,
        now: 0.,
        count: 0,
    };
    let state = DownloadState::Downloading {
        done: 400,
        total: Some(1_100),
    };
    page.seen.insert("item".into(), (0., 100));
    page.now = 2.;
    assert_eq!(
        page.time_left("item", &state),
        None,
        "not enough time to measure a pace"
    );
    page.seen.insert("item".into(), (0., 400));
    page.now = 10.;
    assert_eq!(page.time_left("item", &state), None, "nothing moved");
    page.seen.insert("item".into(), (0., 100));
    page.now = 3.;
    assert_eq!(
        page.time_left("item", &state),
        Some(Duration::from_secs(7)),
        "300 bytes in 3 s: the 700 left takes 7 s"
    );
    let unknown = DownloadState::Downloading { done: 400, total: None };
    assert_eq!(page.time_left("item", &unknown), None);
}

#[tokio::test]
async fn an_unreachable_launch_without_downloads_signs_in_when_the_server_answers() {
    let server = MockServer::start().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(move |_: &wiremock::Request| {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(503)
            } else {
                ResponseTemplate::new(200).set_body_string(PUBLIC_INFO)
            }
        })
        .mount(&server)
        .await;
    let auth = fixture(AUTH);
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .mount(&server)
        .await;

    let (_dir, mut rt) = launching("address-reconnect", server.uri(), false);
    wait(&mut rt, "the unreachable launch", |rt| {
        rt.state.screen == Screen::Address && rt.state.error.is_some()
    });
    for _ in 0..4 {
        rt.step_headless(1. / 60.);
    }
    assert_eq!(
        element_text(&rt, "reconnect-status").as_deref(),
        Some(tr!("login-reconnect").as_str())
    );
    assert!(rt.find("retry").is_none(), "a launch retries on its own");
    assert!(rt.state.browser().is_none(), "not signed in until the server answers");

    wait(&mut rt, "the automatic sign-in", |rt| {
        rt.state.screen == Screen::SignedIn
    });
    assert!(
        rt.state.browser().is_some_and(|browser| browser.services.online),
        "back online"
    );
    assert!(calls.load(Ordering::SeqCst) >= 2, "the launch asked again");
}

#[tokio::test]
async fn a_reconnect_waits_for_playback_to_end() {
    let server = MockServer::start().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(move |_: &wiremock::Request| {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(503)
            } else {
                ResponseTemplate::new(200).set_body_string(PUBLIC_INFO)
            }
        })
        .mount(&server)
        .await;
    let auth = fixture(AUTH);
    let me = Arc::new(AtomicUsize::new(0));
    let seen = me.clone();
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(move |_: &wiremock::Request| {
            seen.fetch_add(1, Ordering::SeqCst);
            ResponseTemplate::new(200).set_body_json(auth["User"].clone())
        })
        .mount(&server)
        .await;

    let (_dir, mut rt) = launching("offline-playing", server.uri(), true);
    wait(&mut rt, "the offline screen", |rt| rt.state.screen == Screen::SignedIn);
    let browser = rt.state.browser_mut().expect("signed in");
    browser
        .services
        .playback
        .start_loading_for_test(movie("done-1", "Heat"));
    assert!(browser.services.playback.is_active());

    // The server answers again while the download plays: the online session waits.
    wait(&mut rt, "the server to answer while playing", |_| {
        me.load(Ordering::SeqCst) > 0
    });
    for _ in 0..20 {
        rt.step_headless(1. / 60.);
    }
    let browser = rt.state.browser().expect("signed in");
    assert!(browser.services.playback.is_active());
    assert!(!browser.services.online, "still offline while playing");

    rt.state
        .browser_mut()
        .expect("signed in")
        .services
        .end_loading_for_test();
    wait(&mut rt, "the online session after playback", |rt| {
        rt.state.browser().is_some_and(|browser| browser.services.online)
    });
    assert!(!rt.state.browser().expect("signed in").services.playback.is_active());
}

#[tokio::test]
async fn connect_while_waiting_for_the_server_signs_the_saved_account_in() {
    let server = MockServer::start().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(move |_: &wiremock::Request| {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(503)
            } else {
                ResponseTemplate::new(200).set_body_string(PUBLIC_INFO)
            }
        })
        .mount(&server)
        .await;
    let auth = fixture(AUTH);
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
        .mount(&server)
        .await;

    let (_dir, mut rt) = launching("address-connect-retry", server.uri(), false);
    wait(&mut rt, "the unreachable launch", |rt| {
        rt.state.screen == Screen::Address && rt.state.error.is_some()
    });
    for _ in 0..3 {
        rt.step_headless(1. / 60.);
    }
    assert!(rt.find("reconnect-status").is_some());
    click_at(&mut rt, "connect");
    wait(&mut rt, "the saved account's sign-in", |rt| {
        rt.state.screen == Screen::SignedIn
    });
    assert!(
        rt.state.browser().is_some_and(|browser| browser.services.online),
        "the saved session was restored, not the credential form opened"
    );
    assert!(calls.load(Ordering::SeqCst) >= 2);
}
