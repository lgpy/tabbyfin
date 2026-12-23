//! The player page over the engine's own session, with no player behind it: what its keys, bars
//! and prompts ask the session for.

use std::time::Duration;

use rune::Key;
use serde_json::json;
use tabbyfin_core::markers::SegmentKind;
use tabbyfin_core::playback::Aspect;
use tabbyfin_engine::playback::{NowPlaying, UiCommand};
use tabbyfin_engine::services::AppEvent;
use tokio::sync::mpsc::UnboundedReceiver;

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
