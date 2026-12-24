//! The player page over the engine's own session, with no player behind it: what its keys, bars
//! and prompts ask the session for.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jellyfin::RepeatMode;
use jellyfin::models::{BaseItemDto, TrickplayInfo};
use rune::{Key, KeyEvent, Mods};
use serde_json::json;
use tabbyfin_core::markers::SegmentKind;
use tabbyfin_core::playback::Aspect;
use tabbyfin_engine::playback::{NowPlaying, SleepTimer, SubtitleChoice, UiCommand, Version};
use tabbyfin_engine::services::AppEvent;
use tokio::sync::mpsc::UnboundedReceiver;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::*;
use crate::browse::gallery::tests::{Gallery, gallery};

struct Playing {
    on: Gallery,
    sent: UnboundedReceiver<UiCommand>,
}

fn playing(name: &str) -> Playing {
    let mut on = gallery(name);
    let item = json!({ "Id": "film", "Name": "First Movie", "Type": "Movie" });
    let source = json!({ "Id": "film", "MediaStreams": [] });
    let browser = on.rt.state.browser_mut().expect("signed in");
    let sent = browser.services.playback.start_for_test(
        serde_json::from_value(item).expect("an item"),
        serde_json::from_value(source).expect("a source"),
    );
    browser.services.events.push(AppEvent::PlaybackStarted);
    let mut this = Playing { on, sent };
    this.set(|state| {
        state.loading = false;
        state.paused = false;
        state.duration = Some(Duration::from_secs(100));
        state.volume = 90.;
    });
    this
}

impl Playing {
    fn set(&mut self, change: impl FnOnce(&mut NowPlaying)) {
        let browser = self.on.rt.state.browser_mut().expect("signed in");
        change(browser.services.playback.now_playing_mut().expect("playing"));
        self.on.rt.state.redraw();
        self.on.settle();
    }

    fn sent(&mut self) -> Vec<String> {
        std::iter::from_fn(|| self.sent.try_recv().ok())
            .map(|command| format!("{command:?}"))
            .collect()
    }

    fn page_mut(&mut self) -> &mut PlayerPage {
        self.on.rt.state.page_mut::<PlayerPage>().expect("the player").0
    }

    fn page(&self) -> Option<&PlayerPage> {
        self.on.rt.state.page()
    }
}

#[test]
fn a_session_opens_the_player_and_its_end_goes_back_to_the_page_before() {
    let mut it = playing("player-open");
    assert!(it.page().is_some() && it.on.shows("player-controls"));
    assert!(!it.on.shows("tabs"), "the player has the window to itself");
    let browser = it.on.rt.state.browser_mut().expect("signed in");
    browser.services.events.push(AppEvent::PlaybackEnded);
    it.on.settle();
    assert!(it.page().is_none());
    assert!(it.on.shows("brand"), "the page it was opened from");
}

#[test]
fn the_keys_drive_the_session() {
    let mut it = playing("player-keys");
    it.sent();
    it.on.key(Key::Text(" ".into()));
    it.on.key(Key::Right);
    it.on.key(Key::Left);
    it.on.key(Key::Text("m".into()));
    it.on.key(Key::Up);
    assert_eq!(
        it.sent(),
        [
            "TogglePause",
            "SeekBy(10.0)",
            "SeekBy(-10.0)",
            "ToggleMute",
            "SetVolume(95.0)"
        ]
    );
    it.on.key(Key::Text("a".into()));
    let browser = it.on.rt.state.browser().expect("signed in");
    assert_eq!(
        browser.services.playback.now_playing().expect("playing").aspect,
        Aspect::Fit.next()
    );
}

#[test]
fn a_step_up_rests_on_100_before_the_boost() {
    let mut it = playing("player-boost");
    it.page_mut().volume_max = 150.;
    it.set(|state| state.volume = 98.);
    it.sent();
    it.on.rt.key(rune::KeyEvent::from(Key::Up));
    it.on.rt.step_headless(0.01);
    assert_eq!(it.sent(), ["SetVolume(100.0)"]);
    it.set(|state| state.volume = 100.);
    // `set` waited out the pause.
    it.on.key(Key::Up);
    assert_eq!(it.sent(), ["SetVolume(105.0)"]);
}

#[test]
fn the_bars_hide_by_themselves_and_come_back_with_the_pointer() {
    let mut it = playing("player-bars");
    for _ in 0..40 {
        it.on.rt.step_headless(0.1);
    }
    assert!(!it.on.shows("player-controls"), "nothing moved for a while");
    it.on.rt.pointer_move(500., 500.);
    it.on.settle();
    assert!(it.on.shows("player-controls"));

    it.set(|state| state.paused = true);
    for _ in 0..40 {
        it.on.rt.step_headless(0.1);
    }
    assert!(it.on.shows("player-controls"), "they stay while playback is paused");
}

#[test]
fn a_click_on_the_picture_pauses_and_a_double_click_puts_that_back() {
    let mut it = playing("player-click");
    it.sent();
    it.on.press("picture");
    assert_eq!(it.sent(), ["TogglePause"]);
    it.set(|state| state.paused = false);
    let (x, y) = it.on.at("picture");
    for _ in 0..2 {
        it.on.rt.pointer_down(x, y);
        it.on.rt.pointer_up(x, y);
        it.on.rt.step_headless(0.05);
    }
    assert_eq!(it.sent(), ["TogglePause", "SetPause(false)"]);
}

#[test]
fn dragging_the_seek_bar_seeks_once_when_let_go() {
    let mut it = playing("player-seek");
    it.sent();
    let (x, y) = it.on.at("seek");
    it.on.rt.pointer_down(x, y);
    it.on.rt.step_headless(0.01);
    it.on.rt.pointer_move(x + 124.8, y);
    it.on.rt.step_headless(0.01);
    assert_eq!(it.sent(), [""; 0], "playback goes on meanwhile");
    assert!(it.page().expect("the player").scrub.is_some());
    it.on.rt.pointer_up(x + 124.8, y);
    it.on.rt.step_headless(0.01);
    let sent = it.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        sent[0].starts_with("SeekTo(60") || sent[0].starts_with("SeekTo(59.9"),
        "{sent:?}"
    );
}

#[test]
fn an_intro_is_offered_to_skip() {
    let mut it = playing("player-skip");
    it.set(|state| {
        state.segments = vec![markers::Segment {
            kind: SegmentKind::Intro,
            start: Duration::from_secs(5),
            end: Duration::from_secs(20),
        }];
        state.position = Duration::from_secs(6);
        state.position_known = true;
    });
    assert!(it.on.shows("skip"));
    it.sent();
    it.on.press("skip");
    assert_eq!(it.sent(), ["SeekTo(20s)"]);
}

#[test]
fn escape_dismisses_what_plays_next_and_then_stops() {
    let mut it = playing("player-escape");
    it.set(|state| {
        let next = json!({ "Id": "next", "Name": "Pilot", "Type": "Episode", "SeriesName": "Test Show" });
        state.next = Some(serde_json::from_value(next).expect("an item"));
        state.position = Duration::from_secs(95);
        state.position_known = true;
    });
    assert!(it.on.shows("up-next"));
    it.on.key(Key::Escape);
    assert!(!it.on.shows("up-next"));
    assert!(it.page().is_some(), "it plays on");
    it.on.key(Key::Escape);
    let browser = it.on.rt.state.browser_mut().expect("signed in");
    assert!(browser.services.playback.stop_noted_for_test());
}

#[test]
fn p_puts_the_video_in_a_picture_and_escape_brings_the_window_back() {
    let mut it = playing("player-picture");
    it.on.key(Key::Text("p".into()));
    assert!(!it.on.rt.state.window.is_picture(), "sound has no picture");
    it.set(|state| {
        let source = json!({ "Id": "film", "MediaStreams": [{ "Type": "Video", "Index": 0, "AspectRatio": "16:9" }] });
        state.source = serde_json::from_value(source).expect("a source");
    });
    it.on.press("picture-in-picture");
    assert!(it.on.rt.state.window.is_picture());
    it.on.rt.pointer_move(400., 200.);
    it.on.settle();
    assert!(it.on.shows("picture-stop") && !it.on.shows("player-controls"));
    it.sent();
    it.on.key(Key::Text(" ".into()));
    assert_eq!(it.sent(), ["TogglePause"], "the player's keys all work");
    it.on.key(Key::Escape);
    assert!(!it.on.rt.state.window.is_picture());
    assert!(it.page().is_some(), "it plays on");

    it.on.key(Key::Text("p".into()));
    let browser = it.on.rt.state.browser_mut().expect("signed in");
    browser.services.events.push(AppEvent::PlaybackEnded);
    it.on.settle();
    assert!(!it.on.rt.state.window.is_picture(), "nothing left to show in it");
}

#[test]
fn a_scroll_adds_up_to_whole_steps() {
    assert_eq!(scroll_steps(0., 1.), (0., 1));
    let (left, steps) = scroll_steps(0.6, 0.6);
    assert_eq!(steps, 1);
    assert!((left - 0.2).abs() < 1e-5);
    assert_eq!(scroll_steps(0.9, -1.), (0., -1), "a turn the other way starts over");
    assert_eq!(scroll_steps(0., 20.).1, 4, "one scroll is no more than this");
}

fn tap_raw(on: &mut Gallery, key: &str) {
    let (x, y) = on.at(key);
    on.rt.pointer_move(x, y);
    on.rt.step_headless(1. / 60.);
    on.rt.pointer_down(x, y);
    on.rt.pointer_up(x, y);
    on.rt.step_headless(1. / 60.);
}

#[test]
fn the_settings_buttons_open_one_panel_with_audio_subtitles_and_general_tabs() {
    let mut it = playing("player-settings");
    let source = json!({
        "Id": "film",
        "MediaStreams": [
            { "Index": 0, "Type": "Video", "Codec": "h264", "Width": 1920, "Height": 1080 },
            { "Index": 1, "Type": "Audio", "Codec": "aac", "DisplayTitle": "English" },
            { "Index": 2, "Type": "Audio", "Codec": "ac3", "DisplayTitle": "French" },
            { "Index": 3, "Type": "Subtitle", "Codec": "subrip", "DisplayTitle": "English", "IsTextSubtitleStream": true },
            { "Index": 4, "Type": "Subtitle", "Codec": "subrip", "DisplayTitle": "French", "IsTextSubtitleStream": true }
        ]
    });
    it.set(|state| {
        state.source = serde_json::from_value(source).expect("a source");
        state.audio = None;
        state.subtitle = SubtitleChoice::Auto;
        state.versions = vec![
            Version {
                id: "film".into(),
                name: "1080p".into(),
            },
            Version {
                id: "other".into(),
                name: "720p".into(),
            },
        ];
    });
    assert!(it.on.shows("version"));
    assert!(it.on.shows("audio") && it.on.shows("subtitles") && it.on.shows("settings"));
    assert!(!it.on.shows("chapters"), "one chapter has no panel");

    it.on.press("audio");
    assert!(it.on.shows("player-settings-panel"));
    assert!(it.on.shows("audio-delay"));
    assert!(it.on.shows("audio-track-1") && it.on.shows("audio-track-2"));
    it.sent();
    it.on.press("audio-track-2");
    assert_eq!(it.sent(), ["Audio(2)"]);
    it.on.press("audio-delay-up");
    assert_eq!(it.sent(), ["SetAudioDelay(0.1)"]);

    it.on.press("player-settings-tabs-1");
    assert!(it.on.shows("player-settings-panel"));
    assert!(it.on.shows("second-subtitle"));
    assert!(it.on.shows("subtitle-track-off") && it.on.shows("subtitle-track-3"));
    it.sent();
    it.on.press("subtitle-track-4");
    assert_eq!(it.sent(), ["Subtitle(Stream(4))"]);
    it.on.press("second-subtitle");
    assert!(it.on.shows("second-subtitle-option-3"));
    it.sent();
    it.on.press("second-subtitle-option-3");
    assert_eq!(it.sent(), ["SetSecondarySubtitle(Some(3))"]);
    it.sent();
    it.on.press("subtitle-delay-up");
    it.on.press("subtitle-size-up");
    it.on.press("subtitle-position-up");
    assert_eq!(
        it.sent(),
        [
            "SetSubtitleDelay(0.1)",
            "SetSubtitleScale(1.1)",
            "SetSubtitlePosition(95)"
        ]
    );

    it.on.press("player-settings-tabs-2");
    assert!(it.on.shows("settings-speed-select"));
    assert!(it.on.shows("settings-aspect-select"));
    assert!(it.on.shows("settings-deinterlace"));
    assert!(it.on.shows("settings-sleep"));
    assert!(it.on.shows("settings-info"));
}

#[test]
fn the_general_tab_adjusts_speed_aspect_deinterlace_sleep_and_info() {
    let mut it = playing("player-general");
    it.on.press("settings");
    assert!(it.on.shows("player-settings-panel"));
    it.sent();
    it.on.press("settings-speed-select");
    assert!(it.on.shows("speed-option-3"));
    it.on.press("speed-option-3");
    assert_eq!(it.sent(), ["SetSpeed(1.25)"]);
    it.on.press("settings-aspect-select");
    assert!(it.on.shows("aspect-option-1"));
    it.on.press("aspect-option-1");
    assert_eq!(it.sent(), ["SetAspect(Fill)"]);
    it.on.press("settings-deinterlace");
    assert_eq!(it.sent(), ["SetDeinterlace(true)"]);

    it.on.press("settings-sleep-up");
    let sleep = it
        .on
        .rt
        .state
        .browser()
        .expect("signed in")
        .services
        .playback
        .sleep()
        .cloned();
    assert!(matches!(sleep, Some(SleepTimer::In(_))));
    it.on.press("settings-sleep-up");
    assert_eq!(it.page().expect("the player").sleep_minutes, 30);

    it.sent();
    it.on.press("settings-info");
    assert!(it.page().expect("the player").info_shown);
    assert!(it.on.shows("player-info"));
    assert!(it.sent().iter().any(|command| command == "PollInfo"));
    it.on.press("settings-info");
    assert!(!it.page().expect("the player").info_shown);
    assert!(!it.on.shows("player-info"));
}

#[test]
fn the_version_menu_reloads_the_other_version() {
    let mut it = playing("player-versions");
    it.set(|state| {
        state.versions = vec![
            Version {
                id: "film".into(),
                name: "1080p".into(),
            },
            Version {
                id: "alt".into(),
                name: "720p".into(),
            },
        ];
    });
    it.on.press("version");
    assert!(it.on.shows("version-0") && it.on.shows("version-1"));
    tap_raw(&mut it.on, "version-1");
    let (item, options) = it
        .on
        .rt
        .state
        .browser()
        .expect("signed in")
        .services
        .last_started_for_test();
    assert_eq!(item.as_deref(), Some("film"));
    assert_eq!(
        options.and_then(|options| options.media_source_id).as_deref(),
        Some("alt")
    );
}

#[test]
fn the_chapters_panel_seeks_to_the_picked_chapter() {
    let mut it = playing("player-chapters");
    it.set(|state| {
        state.chapters = vec![
            markers::Chapter {
                start: Duration::from_secs(0),
                name: Some("Opening".into()),
                image_tag: None,
                index: 0,
            },
            markers::Chapter {
                start: Duration::from_secs(50),
                name: Some("Second".into()),
                image_tag: None,
                index: 1,
            },
        ];
        state.position = Duration::from_secs(60);
        state.position_known = true;
    });
    assert!(it.on.shows("chapters"));
    it.on.press("chapters");
    assert!(it.on.shows("player-chapters-panel"));
    assert!(it.on.shows("chapter-0") && it.on.shows("chapter-1"));
    it.sent();
    it.on.press("chapter-0");
    let sent = it.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].starts_with("SeekTo("), "{sent:?}");
    assert!(!it.on.shows("player-chapters-panel"));
}

#[test]
fn the_queue_panel_repeats_shuffles_moves_removes_and_plays() {
    let mut it = playing("player-queue");
    {
        let browser = it.on.rt.state.browser_mut().expect("signed in");
        let items: Vec<BaseItemDto> = ["q1", "q2"]
            .into_iter()
            .map(|id| {
                serde_json::from_value(json!({ "Id": id, "Name": format!("Queued {id}"), "Type": "Movie" }))
                    .expect("an item")
            })
            .collect();
        browser.services.enqueue(items, true);
    }
    it.on.rt.state.redraw();
    it.on.settle();
    let queued = |it: &Playing| -> Vec<String> {
        it.on
            .rt
            .state
            .browser()
            .expect("signed in")
            .services
            .playback
            .queued()
            .map(|item| item.id.clone())
            .collect()
    };
    let before = queued(&it);
    assert_eq!(before.len(), 2);
    assert!(it.on.shows("queue"));

    it.on.press("queue");
    assert!(it.on.shows("player-queue-panel"));
    assert!(it.on.shows("queue-item-0") && it.on.shows("queue-item-1"));
    it.on.press("queue-repeat");
    let (repeat, _) = it.on.rt.state.browser().expect("signed in").services.playback.modes();
    assert_ne!(repeat, RepeatMode::RepeatNone);

    it.on.press("queue-item-0-down");
    let moved = queued(&it);
    assert_eq!(moved, [before[1].clone(), before[0].clone()]);
    it.on.press("queue-item-0-remove");
    let left = queued(&it);
    assert_eq!(left, [before[0].clone()]);
    it.on.press("queue-shuffle");
    let (_, shuffled) = it.on.rt.state.browser().expect("signed in").services.playback.modes();
    assert!(shuffled);

    it.on.key(Key::Text("q".into()));
    assert!(!it.on.shows("player-queue-panel"));
    it.on.key(Key::Text("q".into()));
    assert!(it.on.shows("player-queue-panel"));
    assert_eq!(it.on.focused().as_deref(), Some("queue-item-0"));
    it.on.key(Key::Text("q".into()));
    assert!(!it.on.shows("player-queue-panel"));

    it.on.key(Key::Text("q".into()));
    assert!(it.on.shows("player-queue-panel"));
    tap_raw(&mut it.on, "queue-item-0");
    let (started, _) = it
        .on
        .rt
        .state
        .browser()
        .expect("signed in")
        .services
        .last_started_for_test();
    assert_eq!(started.as_deref(), Some(left[0].as_str()));
}

#[test]
fn the_info_key_toggles_the_overlay_and_polls_once_a_second() {
    let mut it = playing("player-info-key");
    it.on.rt.key(KeyEvent::from(Key::Text("i".into())));
    it.on.rt.step_headless(0.01);
    assert!(it.page().expect("the player").info_shown);
    assert!(it.on.shows("player-info"));
    let sent = it.sent();
    assert!(sent.iter().any(|command| command == "PollInfo"), "{sent:?}");
    for _ in 0..25 {
        it.on.rt.step_headless(0.02);
    }
    assert!(
        !it.sent().iter().any(|command| command == "PollInfo"),
        "not again inside a second"
    );
    for _ in 0..45 {
        it.on.rt.step_headless(0.02);
    }
    let sent = it.sent();
    assert!(sent.iter().any(|command| command == "PollInfo"), "{sent:?}");
    it.on.key(Key::Text("i".into()));
    assert!(!it.page().expect("the player").info_shown);
    assert!(!it.on.shows("player-info"));
}

#[test]
fn the_reconnecting_bar_shows_while_waiting_to_reconnect_and_back_cancels_it() {
    let mut it = playing("player-reconnecting");
    {
        let browser = it.on.rt.state.browser_mut().expect("signed in");
        browser.services.lose_for_test();
    }
    it.on.rt.state.redraw();
    it.on.settle();
    assert!(it.on.shows("player-reconnecting"));
    assert!(it.on.shows("player-back"));
    assert!(!it.on.shows("player-controls"));
    it.on.press("player-back");
    assert!(!it.on.shows("player-reconnecting"));
}

async fn playing_on(name: &str, server: &MockServer) -> Playing {
    let mut on = gallery(name);
    let client = jellyfin::Client::new(&server.uri(), tabbyfin_engine::session::client_info("test"))
        .expect("the mock address")
        .with_token("token");
    let item = json!({ "Id": "film", "Name": "First Movie", "Type": "Movie" });
    let source = json!({
        "Id": "film",
        "MediaStreams": [
            { "Index": 0, "Type": "Video", "Codec": "h264" },
            { "Index": 1, "Type": "Audio", "Codec": "aac" },
            {
                "Index": 2,
                "Type": "Subtitle",
                "Codec": "subrip",
                "DisplayTitle": "English",
                "IsExternal": true,
                "IsTextSubtitleStream": true,
                "Path": "/subs/a.srt"
            }
        ]
    });
    let browser = on.rt.state.browser_mut().expect("signed in");
    browser.services.session.client = client;
    browser.services.session.user = serde_json::from_value(json!({
        "Id": "user", "Name": "dev",
        "Policy": { "EnableSubtitleManagement": true }
    }))
    .expect("a user");
    let sent = browser.services.playback.start_for_test(
        serde_json::from_value(item).expect("an item"),
        serde_json::from_value(source).expect("a source"),
    );
    browser.services.events.push(AppEvent::PlaybackStarted);
    browser.services.playback.now_playing_mut().expect("playing").duration = Some(Duration::from_secs(100));
    let mut this = Playing { on, sent };
    this.set(|state| {
        state.loading = false;
        state.paused = false;
        state.volume = 90.;
    });
    this
}

async fn wait_until(it: &mut Playing, what: &str, done: impl Fn(&Playing) -> bool) {
    for _ in 0..800 {
        if done(it) {
            return;
        }
        it.on.rt.step_headless(1. / 60.);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_subtitle_search_dialog_loads_results_and_downloads_the_picked_one() {
    let server = MockServer::start().await;
    let item_gets = Arc::new(AtomicUsize::new(0));
    let count = item_gets.clone();
    Mock::given(any())
        .respond_with(move |request: &Request| {
            let path = request.url.path();
            match (request.method.as_str(), path) {
                ("GET", "/Localization/Cultures") => ResponseTemplate::new(200).set_body_json(json!([])),
                ("GET", "/Items/film/RemoteSearch/Subtitles/eng") => ResponseTemplate::new(200).set_body_json(json!([
                    {
                        "Id": "sub-1",
                        "Name": "English SRT",
                        "ProviderName": "Open Subtitles",
                        "Format": "srt",
                        "IsHashMatch": true
                    },
                    {
                        "Id": "sub-2",
                        "Name": "English ASS",
                        "ProviderName": "Open Subtitles",
                        "Format": "ass",
                        "IsHashMatch": false
                    }
                ])),
                ("POST", "/Items/film/RemoteSearch/Subtitles/sub-2") => ResponseTemplate::new(204),
                ("GET", "/Items/film") => {
                    let seen = count.fetch_add(1, Ordering::SeqCst);
                    let streams = if seen == 0 {
                        json!([{ "Index": 0, "Type": "Video" }])
                    } else {
                        json!([
                            { "Index": 0, "Type": "Video" },
                            {
                                "Index": 5, "Type": "Subtitle", "Codec": "subrip",
                                "DisplayTitle": "English SRT", "IsExternal": true,
                                "IsTextSubtitleStream": true, "Path": "/subs/new.srt"
                            }
                        ])
                    };
                    ResponseTemplate::new(200).set_body_json(json!({
                        "Id": "film", "Name": "First Movie", "Type": "Movie",
                        "MediaSources": [{ "Id": "film", "MediaStreams": streams }]
                    }))
                }
                _ => ResponseTemplate::new(404),
            }
        })
        .mount(&server)
        .await;
    let mut it = playing_on("player-search-dialog", &server).await;
    it.on.press("subtitles");
    assert!(it.on.shows("player-settings-panel"));
    it.on.press("search-subtitles");
    assert!(it.on.shows("dialog"));
    wait_until(&mut it, "the subtitle results", |it| {
        it.on.shows("subtitle-search-result-0")
    })
    .await;
    it.on.key(Key::Down);
    it.on.key(Key::Enter);
    wait_until(&mut it, "the dialog to close after the download", |it| {
        !it.on.shows("dialog")
    })
    .await;
    let browser = it.on.rt.state.browser().expect("signed in");
    let playing = browser.services.playback.now_playing().expect("still playing");
    assert_eq!(playing.subtitle, SubtitleChoice::Stream(5));
    assert!(
        playing
            .source
            .media_streams
            .iter()
            .any(|stream| stream.path.as_deref() == Some("/subs/new.srt"))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_subtitle_sync_dialog_syncs_the_picked_track() {
    let server = MockServer::start().await;
    let synced: Arc<Mutex<Option<serde_json::Value>>> = Arc::new(Mutex::new(None));
    let body = synced.clone();
    Mock::given(any())
        .respond_with(move |request: &Request| {
            let path = request.url.path();
            match (request.method.as_str(), path) {
                ("GET", "/Lapse/Items/film/Subtitles") => ResponseTemplate::new(200).set_body_json(json!([
                    {
                        "Path": "/subs/a.srt",
                        "DisplayName": "English",
                        "Format": "srt",
                        "Supported": true
                    },
                    {
                        "Path": "/subs/b.srt",
                        "DisplayName": "English forced",
                        "Format": "srt",
                        "Supported": true
                    }
                ])),
                ("POST", "/Lapse/Sync") => {
                    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&request.body) {
                        *body.lock().expect("the capture") = Some(value);
                    }
                    ResponseTemplate::new(200).set_body_json(json!({
                        "Success": true,
                        "Verdict": "solid",
                        "OutputPath": "/subs/b.synced.srt"
                    }))
                }
                ("POST", "/Lapse/Items/film/Rescan") => ResponseTemplate::new(204),
                ("GET", "/Items/film") => ResponseTemplate::new(200).set_body_json(json!({
                    "Id": "film", "Name": "First Movie", "Type": "Movie",
                    "MediaSources": [{
                        "Id": "film",
                        "MediaStreams": [
                            { "Index": 0, "Type": "Video" },
                            {
                                "Index": 3, "Type": "Subtitle", "Codec": "subrip",
                                "DisplayTitle": "English forced", "IsExternal": true,
                                "IsTextSubtitleStream": true, "Path": "/subs/b.synced.srt"
                            }
                        ]
                    }]
                })),
                _ => ResponseTemplate::new(404),
            }
        })
        .mount(&server)
        .await;
    let mut it = playing_on("player-sync-dialog", &server).await;
    it.on.press("subtitles");
    assert!(it.on.shows("player-settings-panel"));
    it.on.press("sync-subtitle");
    assert!(it.on.shows("dialog"));
    wait_until(&mut it, "the subtitle list", |it| it.on.shows("subtitle-sync-0")).await;
    it.on.key(Key::Down);
    it.on.key(Key::Enter);
    wait_until(&mut it, "the sync dialog to close", |it| !it.on.shows("dialog")).await;
    let request = synced.lock().expect("the capture").clone().expect("a sync request");
    assert_eq!(request["SubtitlePath"], "/subs/b.srt");
    let browser = it.on.rt.state.browser().expect("signed in");
    let playing = browser.services.playback.now_playing().expect("still playing");
    assert_eq!(playing.subtitle, SubtitleChoice::Stream(3));
}

#[test]
fn the_settings_buttons_open_the_one_panel_on_their_tab() {
    let mut it = playing("player-settings-buttons");
    let source = json!({
        "Id": "film",
        "MediaStreams": [
            { "Index": 0, "Type": "Video", "Codec": "h264" },
            { "Index": 1, "Type": "Audio", "Codec": "aac", "DisplayTitle": "English" },
            { "Index": 2, "Type": "Audio", "Codec": "ac3", "DisplayTitle": "French" },
            {
                "Index": 3, "Type": "Subtitle", "Codec": "subrip",
                "DisplayTitle": "English", "IsTextSubtitleStream": true
            }
        ]
    });
    it.set(|state| {
        state.source = serde_json::from_value(source).expect("a source");
    });
    it.on.press("audio");
    assert!(it.on.shows("player-settings-panel") && it.on.shows("audio-delay"));
    it.on.press("audio");
    assert!(!it.on.shows("player-settings-panel"));
    it.on.press("subtitles");
    assert!(it.on.shows("player-settings-panel") && it.on.shows("subtitle-delay"));
    it.on.key(Key::Escape);
    assert!(!it.on.shows("player-settings-panel"));
    it.on.press("settings");
    assert!(it.on.shows("player-settings-panel") && it.on.shows("settings-speed-select"));
    it.on.press("player-settings-tabs-0");
    assert!(it.on.shows("player-settings-panel") && it.on.shows("audio-delay"));
}

#[test]
fn the_queue_keyboard_walks_moves_and_removes_entries() {
    let mut it = playing("player-queue-keys");
    {
        let browser = it.on.rt.state.browser_mut().expect("signed in");
        let items: Vec<BaseItemDto> = ["q1", "q2"]
            .into_iter()
            .map(|id| {
                serde_json::from_value(json!({ "Id": id, "Name": format!("Queued {id}"), "Type": "Movie" }))
                    .expect("an item")
            })
            .collect();
        browser.services.enqueue(items, true);
    }
    it.on.rt.state.redraw();
    it.on.settle();
    let queued = |it: &Playing| -> Vec<String> {
        it.on
            .rt
            .state
            .browser()
            .expect("signed in")
            .services
            .playback
            .queued()
            .map(|item| item.id.clone())
            .collect()
    };
    let before = queued(&it);
    assert_eq!(before.len(), 2);
    it.on.key(Key::Text("q".into()));
    assert_eq!(it.on.focused().as_deref(), Some("queue-item-0"));
    it.on.key(Key::Down);
    assert_eq!(it.on.focused().as_deref(), Some("queue-item-1"));
    it.on.rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::ALT,
    });
    it.on.settle();
    assert_eq!(queued(&it), [before[1].clone(), before[0].clone()]);
    assert_eq!(it.on.focused().as_deref(), Some("queue-item-0"));
    it.on.key(Key::Delete);
    assert_eq!(queued(&it), [before[0].clone()]);
    assert_eq!(it.on.focused().as_deref(), Some("queue-item-0"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_queue_can_be_saved_as_a_playlist() {
    let server = MockServer::start().await;
    let captured: Arc<Mutex<Option<serde_json::Value>>> = Arc::new(Mutex::new(None));
    let body = captured.clone();
    Mock::given(any())
        .respond_with(move |request: &Request| {
            if request.method.as_str() == "POST" && request.url.path() == "/Playlists" {
                if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&request.body) {
                    *body.lock().expect("the capture") = Some(value);
                }
                ResponseTemplate::new(200).set_body_json(json!({ "Id": "pl-1" }))
            } else {
                ResponseTemplate::new(404)
            }
        })
        .mount(&server)
        .await;
    let mut it = playing_on("player-save-queue", &server).await;
    {
        let browser = it.on.rt.state.browser_mut().expect("signed in");
        let queued: BaseItemDto =
            serde_json::from_value(json!({ "Id": "q1", "Name": "Queued One", "Type": "Movie" })).expect("an item");
        browser.services.enqueue(vec![queued], true);
    }
    it.on.rt.state.redraw();
    it.on.settle();
    it.on.press("queue");
    assert!(it.on.shows("player-queue-panel"));
    it.on.press("queue-save");
    assert!(it.on.shows("dialog"));
    assert!(it.on.shows("save-queue-name"));
    it.on.key(Key::Enter);
    wait_until(&mut it, "the save dialog to close", |it| !it.on.shows("dialog")).await;
    let saved = captured.lock().expect("the capture").clone().expect("a create request");
    assert_eq!(saved["Name"], "First Movie");
    assert_eq!(saved["Ids"], json!(["film", "q1"]));
}

async fn playing_with_mock_playback(name: &str, server: &MockServer) -> Playing {
    let mut on = gallery(name);
    let client = jellyfin::Client::new(&server.uri(), tabbyfin_engine::session::client_info("test"))
        .expect("the mock address")
        .with_token("token");
    on.rt.state.signed_in(tabbyfin_core::session::Session {
        client,
        user: serde_json::from_value(json!({ "Id": "user", "Name": "dev" })).expect("a user"),
        server: serde_json::from_value(json!({ "Id": "mock" })).expect("a server"),
    });
    let browser = on.rt.state.browser_mut().expect("signed in");
    let item = json!({ "Id": "film", "Name": "First Movie", "Type": "Movie" });
    let source = json!({ "Id": "film", "MediaStreams": [{ "Index": 0, "Type": "Video", "Codec": "h264" }] });
    let sent = browser.services.playback.start_for_test(
        serde_json::from_value(item).expect("an item"),
        serde_json::from_value(source).expect("a source"),
    );
    browser.services.events.push(AppEvent::PlaybackStarted);
    browser.services.playback.now_playing_mut().expect("playing").duration = Some(Duration::from_secs(100));
    let mut this = Playing { on, sent };
    this.set(|state| {
        state.loading = false;
        state.paused = false;
        state.volume = 90.;
    });
    this
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_trickplay_sheet_shows_the_picture_over_the_seek_bar() {
    const JPEG: &[u8] = include_bytes!("../../../../../docs/screenshots/player.jpg");
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(move |request: &Request| {
            if request.method.as_str() == "GET" && request.url.path() == "/Videos/film/Trickplay/1728/0.jpg" {
                ResponseTemplate::new(200).set_body_bytes(JPEG.to_vec())
            } else {
                ResponseTemplate::new(404)
            }
        })
        .mount(&server)
        .await;
    let mut it = playing_with_mock_playback("player-trickplay", &server).await;
    it.set(|state| {
        let mut sets = std::collections::HashMap::new();
        sets.insert(
            "0".to_owned(),
            TrickplayInfo {
                width: 1728,
                height: 1080,
                tile_width: 1,
                tile_height: 1,
                thumbnail_count: 1,
                interval: 1000,
            },
        );
        state.trickplay.insert("film".to_owned(), sets);
    });
    it.page_mut().controls_until = Some(f64::INFINITY);
    let (x, y) = it.on.at("seek");
    it.on.rt.pointer_move(x, y);
    it.on.rt.step_headless(1. / 60.);
    let page = it.page().expect("the player");
    assert!(page.hover.is_some(), "the pointer is over the seek bar");
    assert!(page.trickplay.is_some(), "the sheet loader was made");
    wait_until(&mut it, "the trickplay preview", |it| {
        it.on.shows("seek-preview-picture")
    })
    .await;
}

/// How strong `key` is drawn, and whether it's on its way out.
fn drawn(it: &Playing, key: &str) -> Option<(f32, bool)> {
    let elements = it.on.rt.elements().into_iter();
    elements
        .filter(|element| element.key.as_deref() == Some(key))
        .map(|element| (element.opacity, element.exiting))
        .next()
}

fn partly((opacity, _): (f32, bool)) -> bool {
    opacity > 0. && opacity < 1.
}

#[test]
fn the_bars_fade_out_by_themselves_and_in_with_the_pointer() {
    let mut it = playing("player-bars-fade");
    let mut out = 0;
    for _ in 0..300 {
        it.on.rt.step_headless(1. / 60.);
        out += usize::from(drawn(&it, "player-controls").is_some_and(|bars| bars.1 && partly(bars)));
    }
    assert!((8..=13).contains(&out), "200 ms: {out} frames");
    assert_eq!(drawn(&it, "player-controls"), None);
    it.on.rt.pointer_move(500., 500.);
    it.on.rt.step_headless(1. / 60.);
    it.on.rt.step_headless(1. / 60.);
    assert!(drawn(&it, "player-controls").is_some_and(partly), "they fade in");
    for _ in 0..10 {
        it.on.rt.step_headless(1. / 60.);
    }
    assert_eq!(drawn(&it, "player-controls"), Some((1., false)), "whole within 200 ms");
}

#[test]
fn a_prompt_fades_in_and_out_as_playback_reaches_and_passes_it() {
    let mut it = playing("player-prompt-fade");
    let at = |it: &mut Playing, seconds: u64| {
        let browser = it.on.rt.state.browser_mut().expect("signed in");
        let state = browser.services.playback.now_playing_mut().expect("playing");
        state.segments = vec![markers::Segment {
            kind: SegmentKind::Intro,
            start: Duration::from_secs(5),
            end: Duration::from_secs(20),
        }];
        state.position = Duration::from_secs(seconds);
        state.position_known = true;
        it.on.rt.state.redraw();
        it.on.rt.step_headless(1. / 60.);
        it.on.rt.step_headless(1. / 60.);
    };
    at(&mut it, 6);
    assert!(drawn(&it, "corner-skip").is_some_and(partly), "it comes");
    it.on.settle();
    assert_eq!(drawn(&it, "corner-skip"), Some((1., false)));
    at(&mut it, 30);
    assert!(
        drawn(&it, "corner-skip").is_some_and(|prompt| prompt.1 && partly(prompt)),
        "it goes"
    );
    it.on.settle();
    assert_eq!(drawn(&it, "corner-skip"), None);
}

#[test]
fn a_toast_as_the_player_closes_does_not_hold_the_player_up() {
    let mut it = playing("player-toast-close");
    let browser = it.on.rt.state.browser_mut().expect("signed in");
    browser
        .services
        .toast(tabbyfin_engine::toast::Toast::error("Playback failed"));
    browser.services.events.push(AppEvent::PlaybackEnded);
    it.on.rt.state.redraw();
    it.on.rt.step_headless(1. / 60.);
    assert!(it.on.shows("toast-0"));
    assert_eq!(drawn(&it, "player"), None);
}
