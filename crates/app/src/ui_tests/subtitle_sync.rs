//! LAPSE through the shared dialog and its two entry points.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable};
use jellyfin::models::{MediaSourceInfo, MediaStream, MediaStreamType};
use jellyfin::{PlayMethod, Ticks};
use serde_json::{Value, json};

use crate::config::Config;
use crate::nav::Route;
use crate::playback::{SubtitleChoice, UiCommand};
use crate::ui_tests::touch::PlayerRun;
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, build_harness, fixture_json, session, step_until};
use crate::views::subtitle_sync::{Finished, SubtitleSync};
use crate::views::{Page, PageCx};

const LIST: &str = "/Lapse/Items/m1/Subtitles";
const SYNC: &str = "/Lapse/Sync";
const RESCAN: &str = "/Lapse/Items/m1/Rescan";
const ITEM: &str = "/Items/m1";
const FIRST: &str = "/private/media/movie.eng.srt";
const CURRENT: &str = "/private/media/movie.por.srt";
const OUTPUT: &str = "/private/media/movie.por.shifted.srt";
const MOVIE: &str = "d265861eae31cee1d44b13adac305eac";
const MOVIE_LIST: &str = "/Lapse/Items/d265861eae31cee1d44b13adac305eac/Subtitles";
const MOVIE_RESCAN: &str = "/Lapse/Items/d265861eae31cee1d44b13adac305eac/Rescan";
const MOVIE_ITEM: &str = "/Items/d265861eae31cee1d44b13adac305eac";
const MOVIE_PLAY: &str = "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo";
const EPISODE: &str = "e51152973c703b1f990b1a3e339280c8";
const EPISODE_LIST: &str = "/Lapse/Items/e51152973c703b1f990b1a3e339280c8/Subtitles";
const EPISODE_RESCAN: &str = "/Lapse/Items/e51152973c703b1f990b1a3e339280c8/Rescan";
const EPISODE_ITEM: &str = "/Items/e51152973c703b1f990b1a3e339280c8";
const EPISODE_PLAY: &str = "/Items/e51152973c703b1f990b1a3e339280c8/PlaybackInfo";

struct Host {
    dialog: Option<SubtitleSync>,
    finished: Rc<RefCell<Option<Finished>>>,
}

impl Page for Host {
    fn title(&self) -> String {
        "Subtitle sync test".to_owned()
    }

    fn show(&mut self, _ui: &mut egui::Ui, cx: &mut PageCx) {
        if let Some(dialog) = &mut self.dialog {
            let done = dialog.show(cx);
            if !matches!(done, Finished::Open) {
                *self.finished.borrow_mut() = Some(done);
                self.dialog = None;
            }
        }
    }
}

fn dialog(server: &FixtureServer, preferred: Option<&'static str>) -> (PageHarness, Rc<RefCell<Option<Finished>>>) {
    let finished = Rc::new(RefCell::new(None));
    let seen = finished.clone();
    let page = PageHarness::new(session(server), move |cx| {
        let item = serde_json::from_value(item(&[])).unwrap();
        Box::new(Host {
            dialog: Some(SubtitleSync::new(cx, &item, preferred.map(str::to_owned))),
            finished: seen,
        })
    });
    (page, finished)
}

fn list() -> Value {
    json!([
        { "Path": FIRST, "DisplayName": "English", "Supported": true, "Format": "srt" },
        { "Path": CURRENT, "DisplayName": "Portuguese", "Supported": true },
        { "Path": "/private/media/picture.sub", "DisplayName": "/private/media/picture.sub", "Supported": false }
    ])
}

fn stream(index: i32, path: &str) -> Value {
    json!({ "Index": index, "Type": "Subtitle", "IsExternal": true, "Path": path, "Codec": "subrip" })
}

fn item(streams: &[Value]) -> Value {
    json!({
        "Id": "m1", "Name": "Big Buck Bunny", "Type": "Movie",
        "MediaSources": [{ "Id": "s1", "MediaStreams": streams }]
    })
}

fn submit(ui: &mut PageHarness) {
    ui.step_until("the subtitle list", |ui| ui.query_by_label("Portuguese").is_some());
    ui.harness_mut().key_press(egui::Key::Enter);
    ui.step();
}

#[test]
fn solid_sync_uses_the_preselected_path_and_waits_for_the_correct_sidecar() {
    let _config = ConfigDir::new("subtitle-sync-solid");
    let server = FixtureServer::start();
    server.json_value("GET", LIST, &list());
    server.json_value(
        "POST",
        SYNC,
        &json!({ "Success": true, "Verdict": "solid", "OutputPath": OUTPUT }),
    );
    server.status("POST", RESCAN, 204);
    server.json_once("GET", ITEM, &item(&[stream(2, CURRENT), stream(3, FIRST)]));
    server.json_value("GET", ITEM, &item(&[stream(3, CURRENT), stream(8, OUTPUT)]));
    let (mut ui, finished) = dialog(&server, Some(CURRENT));
    ui.step_until("the subtitle list", |ui| ui.query_by_label("Portuguese").is_some());
    assert!(ui.harness().query_by_label("English").is_some());
    assert!(ui.harness().query_by_label_contains("/private/media").is_none());
    submit(&mut ui);
    ui.step_until("the refreshed streams", |_| finished.borrow().is_some());

    let sent = server.bodies("POST", SYNC);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["SubtitlePath"], CURRENT);
    assert_eq!(server.requests("POST", RESCAN), 1);
    let queries = server.queries("GET", ITEM);
    assert_eq!(queries.len(), 2);
    assert!(queries.iter().all(|query| query.contains("MediaSources")));
    let finished = finished.borrow();
    let Some(Finished::Synced { sources, output_path }) = finished.as_ref() else {
        panic!("expected new sidecar");
    };
    assert_eq!(output_path, OUTPUT);
    assert_eq!(sources[0].media_streams[1].index, 8);
}

#[test]
fn list_errors_and_empty_results_are_explained() {
    let _config = ConfigDir::new("subtitle-sync-list");
    for (status, message) in [
        (404, "Tabbyfin supports subtitle sync"),
        (403, "Your account isn't allowed"),
    ] {
        let server = FixtureServer::start();
        server.status("GET", LIST, status);
        let (mut ui, _) = dialog(&server, None);
        ui.step_until("the list error", |ui| ui.query_by_label_contains(message).is_some());
        assert!(ui.harness().query_by_label("Sync").is_none());
        assert_eq!(
            ui.harness().query_by_label("LAPSE installation guide").is_some(),
            status == 404,
            "only a missing plugin offers the setup guide"
        );
    }

    let server = FixtureServer::start();
    server.json_value("GET", LIST, &json!([]));
    let (mut ui, _) = dialog(&server, None);
    ui.step_until("the empty message", |ui| {
        ui.query_by_label_contains("has no subtitles").is_some()
    });
    assert!(ui.harness().query_by_label("Sync").is_none());
}

#[test]
fn review_and_failures_stay_open_without_rescanning() {
    let _config = ConfigDir::new("subtitle-sync-review");
    for (result, message) in [
        (
            json!({ "Success": true, "Verdict": "unsure", "OutputPath": OUTPUT }),
            "wrote a candidate file",
        ),
        (
            json!({ "Success": true, "Verdict": "solid", "LowConfidence": true, "OutputPath": OUTPUT }),
            "wrote a candidate file",
        ),
        (
            json!({ "Success": true, "Verdict": "solid", "Forced": true, "OutputPath": OUTPUT }),
            "wrote a candidate file",
        ),
        (
            json!({ "Success": true, "Skipped": true }),
            "left this subtitle unchanged",
        ),
        (
            json!({ "Success": false, "Verdict": "nothing" }),
            "couldn't sync this subtitle",
        ),
        (json!({ "Success": true }), "didn't report how confident"),
        (
            json!({ "Success": true, "Verdict": "solid" }),
            "couldn't sync this subtitle",
        ),
        (
            json!({ "Success": false, "Error": "/private/media/failed.srt" }),
            "couldn't sync this subtitle",
        ),
        (
            json!({ "Success": false, "Error": "LAPSE is not installed. Install it from the LAPSE dashboard first." }),
            "LAPSE engine is missing",
        ),
    ] {
        let server = FixtureServer::start();
        server.json_value("GET", LIST, &list());
        server.json_value("POST", SYNC, &result);
        let (mut ui, finished) = dialog(&server, None);
        submit(&mut ui);
        ui.step_until("the sync message", |ui| ui.query_by_label_contains(message).is_some());
        assert!(finished.borrow().is_none());
        assert!(ui.harness().query_by_label_contains("/private/media").is_none());
        assert_eq!(server.requests("POST", RESCAN), 0);
        assert_eq!(server.requests("GET", ITEM), 0);
    }
}

#[test]
fn an_in_place_sync_matches_the_path_it_started_from() {
    let _config = ConfigDir::new("subtitle-sync-in-place");
    let server = FixtureServer::start();
    server.json_value("GET", LIST, &list());
    // An extracted or in-place track: the plugin backs up the file and writes the corrected one
    // at the same path.
    server.json_value(
        "POST",
        SYNC,
        &json!({
            "Success": true, "Verdict": "solid", "InputPath": CURRENT, "OutputPath": CURRENT
        }),
    );
    server.status("POST", RESCAN, 204);
    server.json_value("GET", ITEM, &item(&[stream(2, CURRENT), stream(3, FIRST)]));
    let (mut ui, finished) = dialog(&server, None);
    submit(&mut ui);
    ui.step_until("the refreshed streams", |_| finished.borrow().is_some());
    assert_eq!(server.requests("POST", RESCAN), 1);
    let finished = finished.borrow();
    let Some(Finished::Synced { output_path, .. }) = finished.as_ref() else {
        panic!("expected the same path");
    };
    assert_eq!(output_path, CURRENT);
}

#[test]
fn already_aligned_leaves_the_subtitle_unchanged() {
    let _config = ConfigDir::new("subtitle-sync-unchanged");
    let server = FixtureServer::start();
    server.json_value("GET", LIST, &list());
    server.json_value(
        "POST",
        SYNC,
        &json!({ "Success": true, "Skipped": true, "AlreadyInSync": true }),
    );
    let (mut ui, finished) = dialog(&server, None);
    submit(&mut ui);
    ui.step_until("the unchanged result", |_| finished.borrow().is_some());
    assert!(matches!(*finished.borrow(), Some(Finished::Unchanged)));
    assert_eq!(server.requests("POST", RESCAN), 0);
}

#[test]
fn escape_while_syncing_keeps_the_dialog_and_the_result() {
    let _config = ConfigDir::new("subtitle-sync-cancel");
    let server = FixtureServer::start();
    server.json_value("GET", LIST, &list());
    let delay = Duration::from_millis(500);
    server.json_delayed(
        "POST",
        SYNC,
        &json!({ "Success": false, "Error": "/private/media/failed.srt" }),
        delay,
    );
    let (mut ui, finished) = dialog(&server, None);
    submit(&mut ui);
    ui.step_until("the sync in progress", |ui| {
        server.requests("POST", SYNC) == 1 && ui.query_by_label_contains("Syncing subtitle").is_some()
    });
    // Esc doesn't close it while the run is out: the plugin doesn't stop its engine when the
    // request goes away, so dropping the task would leave nobody to report how it went.
    ui.harness_mut().key_press(egui::Key::Escape);
    ui.step();
    assert!(finished.borrow().is_none());
    // The answer still arrives and is shown, and nothing rescans.
    ui.step_until("the failure message", |ui| {
        ui.query_by_label_contains("couldn't sync this subtitle").is_some()
    });
    assert!(finished.borrow().is_none());
    assert_eq!(server.requests("POST", RESCAN), 0);
    // With nothing running, Esc closes it normally.
    ui.harness_mut().key_press(egui::Key::Escape);
    ui.step_until("the dialog to close", |_| finished.borrow().is_some());
    assert!(matches!(*finished.borrow(), Some(Finished::Closed)));
    assert_eq!(server.requests("POST", SYNC), 1);
}

#[test]
fn a_missing_track_asks_the_plugin_for_its_list_again() {
    let _config = ConfigDir::new("subtitle-sync-missing-track");
    let server = FixtureServer::start();
    server.json_once("GET", LIST, &list());
    let mut refreshed = list();
    refreshed
        .as_array_mut()
        .unwrap()
        .push(json!({ "Path": OUTPUT, "DisplayName": "Shifted", "Supported": true, "Format": "srt" }));
    server.json_value("GET", LIST, &refreshed);
    server.json_value(
        "POST",
        SYNC,
        &json!({ "Success": true, "Verdict": "solid", "OutputPath": OUTPUT }),
    );
    server.status("POST", RESCAN, 204);
    // Jellyfin never lists the corrected track.
    server.json_value("GET", ITEM, &item(&[stream(2, CURRENT), stream(3, FIRST)]));
    let (mut ui, finished) = dialog(&server, None);
    submit(&mut ui);
    ui.step_until("the missing track message", |ui| {
        ui.query_by_label_contains("hasn't listed").is_some()
    });
    assert!(finished.borrow().is_none());
    assert_eq!(server.requests("POST", RESCAN), 1);
    // The plugin's list is fetched again, so the dialog doesn't show what it had before.
    ui.step_until("the refreshed list", |ui| ui.query_by_label("Shifted").is_some());
    assert_eq!(server.requests("GET", LIST), 2);
}

#[test]
fn the_player_syncs_its_current_external_track_and_selects_the_new_sidecar() {
    let _config = ConfigDir::new("subtitle-sync-player");
    let server = FixtureServer::start();
    let mut player = build_harness(egui::vec2(1280., 720.), PlayerRun::new(&server), |ui, run| run.show(ui));
    let mut source = {
        let state = player.state_mut().services().playback.now_playing_mut().unwrap();
        // The test session has no player. Give it one file already loaded in player order.
        state.source.media_streams.retain(|stream| !stream.is_external);
        state
            .source
            .media_streams
            .push(serde_json::from_value::<MediaStream>(stream(50, CURRENT)).unwrap());
        state.subtitle = SubtitleChoice::Stream(50);
        state.stream.subtitle_files = vec![50];
        assert_eq!(state.item.id, EPISODE);
        state.source.clone()
    };
    source
        .media_streams
        .push(serde_json::from_value(stream(51, OUTPUT)).unwrap());
    server.json_value("GET", EPISODE_LIST, &list());
    server.json_value(
        "POST",
        SYNC,
        &json!({ "Success": true, "Verdict": "solid", "OutputPath": OUTPUT }),
    );
    server.status("POST", EPISODE_RESCAN, 204);
    server.json_value("GET", EPISODE_ITEM, &json!({ "Id": EPISODE, "MediaSources": [source] }));
    player.state_mut().commands();
    player.get_by_label("Subtitles").click();
    step_until(&mut player, "the Subtitles tab", |ui| {
        ui.query_by_label("Sync subtitle…").is_some()
    });
    player.get_by_label("Sync subtitle…").click();
    step_until(&mut player, "the LAPSE dialog", |ui| {
        ui.query_by_label("Portuguese").is_some()
    });
    player.get_by_label("Sync").click();
    step_until(&mut player, "the corrected track", |ui| {
        ui.state()
            .now_playing()
            .is_some_and(|state| state.subtitle == SubtitleChoice::Stream(51))
    });
    assert_eq!(server.bodies("POST", SYNC)[0]["SubtitlePath"], CURRENT);
    assert_eq!(server.requests("POST", EPISODE_RESCAN), 1);
    assert!(
        player
            .state_mut()
            .commands()
            .iter()
            .any(|command| matches!(command, UiCommand::AddSubtitle(added) if added.index == 51))
    );
}

#[test]
fn the_player_reloads_at_its_position_when_multiple_sidecars_appear() {
    let _config = ConfigDir::new("subtitle-sync-player-reload");
    let server = FixtureServer::start();
    let mut player = build_harness(egui::vec2(1280., 720.), PlayerRun::new(&server), |ui, run| run.show(ui));
    let (mut source, position) = {
        let state = player.state().now_playing().unwrap();
        assert_eq!(state.item.id, EPISODE);
        (state.source.clone(), state.position)
    };
    source
        .media_streams
        .push(serde_json::from_value(stream(50, FIRST)).unwrap());
    source
        .media_streams
        .push(serde_json::from_value(stream(51, OUTPUT)).unwrap());
    server.json_value("GET", EPISODE_LIST, &list());
    server.json_value(
        "POST",
        SYNC,
        &json!({ "Success": true, "Verdict": "solid", "OutputPath": OUTPUT }),
    );
    server.status("POST", EPISODE_RESCAN, 204);
    server.json_value("GET", EPISODE_ITEM, &json!({ "Id": EPISODE, "MediaSources": [source] }));
    server.status("POST", EPISODE_PLAY, 404);
    player.state_mut().commands();

    player.get_by_label("Subtitles").click();
    step_until(&mut player, "the Subtitles tab", |ui| {
        ui.query_by_label("Sync subtitle…").is_some()
    });
    player.get_by_label("Sync subtitle…").click();
    step_until(&mut player, "the LAPSE dialog", |ui| {
        ui.query_by_label("Portuguese").is_some()
    });
    player.get_by_label("Sync").click();
    step_until(&mut player, "the reload request", |_| {
        server.requests("POST", EPISODE_PLAY) == 1
    });

    let requests = server.bodies("POST", EPISODE_PLAY);
    assert_eq!(requests[0]["SubtitleStreamIndex"], 51);
    assert_eq!(requests[0]["StartTimeTicks"], json!(Ticks::from(position)));
    assert!(
        !player
            .state_mut()
            .commands()
            .iter()
            .any(|command| matches!(command, UiCommand::AddSubtitle(_)))
    );
}

#[test]
fn applying_a_synced_track_clears_the_manual_subtitle_delay() {
    let _config = ConfigDir::new("subtitle-sync-delay");
    let server = FixtureServer::start();
    let mut player = build_harness(egui::vec2(1280., 720.), PlayerRun::new(&server), |ui, run| run.show(ui));
    let (item_id, sources) = {
        let state = player.state_mut().services().playback.now_playing_mut().unwrap();
        state.source.media_streams.retain(|stream| !stream.is_external_file());
        state
            .source
            .media_streams
            .push(serde_json::from_value::<MediaStream>(stream(50, CURRENT)).unwrap());
        state.subtitle = SubtitleChoice::Stream(50);
        state.stream.subtitle_files = vec![50];
        // A manual delay made up for the old file's timing.
        state.adjustments.subtitle_delay = 0.4;
        state.adjustments.audio_delay = 0.3;
        let mut source = state.source.clone();
        source
            .media_streams
            .push(serde_json::from_value(stream(51, OUTPUT)).unwrap());
        (state.item.id.clone(), vec![source])
    };
    player.state_mut().commands();
    assert!(
        player
            .state_mut()
            .services()
            .apply_synced_subtitle(&item_id, &sources, OUTPUT)
    );

    let commands = player.state_mut().commands();
    let delay = commands
        .iter()
        .position(|command| matches!(command, UiCommand::SetSubtitleDelay(delay) if *delay == 0.))
        .expect("the delay cleared");
    let added = commands
        .iter()
        .position(|command| matches!(command, UiCommand::AddSubtitle(_)))
        .expect("the track added");
    assert!(delay < added, "the delay clears before the file is added");
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, UiCommand::SetAudioDelay(_)))
    );
    let state = player.state().now_playing().unwrap();
    assert_eq!(state.adjustments.subtitle_delay, 0.);
    assert_eq!(state.adjustments.audio_delay, 0.3);
}

/// With automatic selection off, a successful sync changes nothing about the playing session:
/// no file is added, no track is chosen and nothing reloads.
#[test]
fn auto_select_off_leaves_the_playing_track_alone() {
    let _config = ConfigDir::new("subtitle-sync-auto-off");
    let mut config = Config::load();
    config.subtitle_sync_auto_select = Some(false);
    config.save().unwrap();
    let server = FixtureServer::start();
    let mut player = build_harness(egui::vec2(1280., 720.), PlayerRun::new(&server), |ui, run| run.show(ui));
    let (item_id, sources) = {
        let state = player.state_mut().services().playback.now_playing_mut().unwrap();
        state.source.media_streams.retain(|stream| !stream.is_external_file());
        state
            .source
            .media_streams
            .push(serde_json::from_value::<MediaStream>(stream(50, CURRENT)).unwrap());
        state.subtitle = SubtitleChoice::Stream(50);
        state.stream.subtitle_files = vec![50];
        let mut source = state.source.clone();
        source
            .media_streams
            .push(serde_json::from_value::<MediaStream>(stream(51, OUTPUT)).unwrap());
        (state.item.id.clone(), vec![source])
    };
    player.state_mut().commands();
    assert!(
        player
            .state_mut()
            .services()
            .apply_synced_subtitle(&item_id, &sources, OUTPUT),
        "the sync still succeeds"
    );
    assert!(player.state_mut().commands().is_empty(), "nothing sent");
    assert_eq!(server.requests("POST", EPISODE_PLAY), 0, "no reload");
    assert_eq!(
        player.state().now_playing().unwrap().subtitle,
        SubtitleChoice::Stream(50),
        "the old track stays"
    );
}

/// With the reset off, the corrected track is selected but the manual subtitle delay stays;
/// the audio delay was never touched either way.
#[test]
fn reset_delay_off_keeps_the_manual_subtitle_delay() {
    let _config = ConfigDir::new("subtitle-sync-keep-delay");
    let mut config = Config::load();
    config.subtitle_sync_reset_delay = Some(false);
    config.save().unwrap();
    let server = FixtureServer::start();
    let mut player = build_harness(egui::vec2(1280., 720.), PlayerRun::new(&server), |ui, run| run.show(ui));
    let (item_id, sources) = {
        let state = player.state_mut().services().playback.now_playing_mut().unwrap();
        state.source.media_streams.retain(|stream| !stream.is_external_file());
        state
            .source
            .media_streams
            .push(serde_json::from_value::<MediaStream>(stream(50, CURRENT)).unwrap());
        state.subtitle = SubtitleChoice::Stream(50);
        state.stream.subtitle_files = vec![50];
        state.adjustments.subtitle_delay = 0.4;
        state.adjustments.audio_delay = 0.3;
        let mut source = state.source.clone();
        source
            .media_streams
            .push(serde_json::from_value::<MediaStream>(stream(51, OUTPUT)).unwrap());
        (state.item.id.clone(), vec![source])
    };
    player.state_mut().commands();
    assert!(
        player
            .state_mut()
            .services()
            .apply_synced_subtitle(&item_id, &sources, OUTPUT)
    );

    let commands = player.state_mut().commands();
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, UiCommand::AddSubtitle(added) if added.index == 51)),
        "the corrected track is selected"
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, UiCommand::SetSubtitleDelay(_) | UiCommand::SetAudioDelay(_))),
        "neither delay changes"
    );
    let state = player.state().now_playing().unwrap();
    assert_eq!(state.subtitle, SubtitleChoice::Stream(51));
    assert_eq!(state.adjustments.subtitle_delay, 0.4);
    assert_eq!(state.adjustments.audio_delay, 0.3);
}

#[test]
fn a_renumbered_track_keeps_the_second_subtitle() {
    let _config = ConfigDir::new("subtitle-sync-secondary");
    let server = FixtureServer::start();
    let mut player = build_harness(egui::vec2(1280., 720.), PlayerRun::new(&server), |ui, run| run.show(ui));
    let (item_id, sources) = {
        let state = player.state_mut().services().playback.now_playing_mut().unwrap();
        state.source.media_streams.retain(|stream| !stream.is_external_file());
        for (index, path) in [(50, FIRST), (51, "m.de.srt")] {
            state
                .source
                .media_streams
                .push(serde_json::from_value::<MediaStream>(stream(index, path)).unwrap());
        }
        state.subtitle = SubtitleChoice::Stream(50);
        state.stream.subtitle_files = vec![50, 51];
        state.secondary_subtitle = Some(51);
        let mut source = state.source.clone();
        source
            .media_streams
            .retain(|stream| stream.index != 50 && stream.index != 51);
        for (index, path) in [(7, OUTPUT), (8, FIRST), (9, "m.de.srt")] {
            source
                .media_streams
                .push(serde_json::from_value::<MediaStream>(stream(index, path)).unwrap());
        }
        (state.item.id.clone(), vec![source])
    };
    player.state_mut().commands();
    assert!(
        player
            .state_mut()
            .services()
            .apply_synced_subtitle(&item_id, &sources, OUTPUT)
    );

    let commands = player.state_mut().commands();
    assert!(matches!(commands[0], UiCommand::AddSubtitle(ref added) if added.index == 7));
    // The German file moved from 51 to 9 with the others around it.
    assert!(matches!(commands[1], UiCommand::SetSecondarySubtitle(Some(9))));
    assert_eq!(player.state().now_playing().unwrap().secondary_subtitle, Some(9));
}

#[test]
fn a_reload_also_keeps_the_second_subtitle_on_its_file() {
    let _config = ConfigDir::new("subtitle-sync-secondary-reload");
    let server = FixtureServer::start();
    server.status("POST", EPISODE_PLAY, 404);
    let mut player = build_harness(egui::vec2(1280., 720.), PlayerRun::new(&server), |ui, run| run.show(ui));
    let (item_id, sources) = {
        let state = player.state_mut().services().playback.now_playing_mut().unwrap();
        state.stream.method = PlayMethod::Transcode;
        state.source.media_streams.retain(|stream| !stream.is_external_file());
        for (index, path) in [(50, FIRST), (51, "m.de.srt")] {
            state
                .source
                .media_streams
                .push(serde_json::from_value::<MediaStream>(stream(index, path)).unwrap());
        }
        state.subtitle = SubtitleChoice::Stream(50);
        state.stream.subtitle_files = vec![50, 51];
        state.secondary_subtitle = Some(51);
        let mut source = state.source.clone();
        source
            .media_streams
            .retain(|stream| stream.index != 50 && stream.index != 51);
        for (index, path) in [(7, OUTPUT), (8, FIRST), (9, "m.de.srt")] {
            source
                .media_streams
                .push(serde_json::from_value(stream(index, path)).unwrap());
        }
        (state.item.id.clone(), vec![source])
    };
    assert!(
        player
            .state_mut()
            .services()
            .apply_synced_subtitle(&item_id, &sources, OUTPUT)
    );
    assert_eq!(player.state().now_playing().unwrap().secondary_subtitle, Some(9));
    step_until(&mut player, "the reload request", |_| {
        server.requests("POST", EPISODE_PLAY) == 1
    });
}

#[test]
fn a_second_subtitle_the_refresh_lost_is_cleared() {
    let _config = ConfigDir::new("subtitle-sync-secondary-cleared");
    let server = FixtureServer::start();
    let mut player = build_harness(egui::vec2(1280., 720.), PlayerRun::new(&server), |ui, run| run.show(ui));
    let (item_id, sources) = {
        let state = player.state_mut().services().playback.now_playing_mut().unwrap();
        state.source.media_streams.retain(|stream| !stream.is_external_file());
        let embedded = state
            .source
            .media_streams
            .iter()
            .find(|stream| stream.kind == MediaStreamType::Subtitle)
            .expect("an embedded subtitle")
            .index;
        state.secondary_subtitle = Some(embedded);
        let mut source = state.source.clone();
        source
            .media_streams
            .retain(|stream| stream.index != embedded || stream.kind != MediaStreamType::Subtitle);
        source
            .media_streams
            .push(serde_json::from_value(stream(7, OUTPUT)).unwrap());
        (state.item.id.clone(), vec![source])
    };
    player.state_mut().commands();
    assert!(
        player
            .state_mut()
            .services()
            .apply_synced_subtitle(&item_id, &sources, OUTPUT)
    );

    let commands = player.state_mut().commands();
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, UiCommand::SetSecondarySubtitle(None)))
    );
    assert_eq!(player.state().now_playing().unwrap().secondary_subtitle, None);
}

#[test]
fn the_player_hides_sync_for_downloads_and_syncplay() {
    let _config = ConfigDir::new("subtitle-sync-player-visibility");
    for local in [true, false] {
        let server = FixtureServer::start();
        let mut player = build_harness(egui::vec2(1280., 720.), PlayerRun::new(&server), |ui, run| run.show(ui));
        let state = player.state_mut().services().playback.now_playing_mut().unwrap();
        state.stream.from_disk = local;
        state.group_item = (!local).then(|| "group-entry".to_owned());
        player.get_by_label("Subtitles").click();
        step_until(&mut player, "the Subtitles tab", |ui| {
            ui.query_by_label("Off").is_some()
        });
        assert!(player.query_by_label("Sync subtitle…").is_none());
    }
}

#[test]
fn the_item_more_menu_opens_sync() {
    let _config = ConfigDir::new("subtitle-sync-item");
    let server = FixtureServer::start();
    let movie: Value = fixture_json("item_movie");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    server.status("GET", "/Lapse/Items/d265861eae31cee1d44b13adac305eac/Subtitles", 404);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name: "Big Buck Bunny".to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the movie's actions", |ui| ui.query_by_label("More").is_some());
    let more = ui.harness().get_by_role_and_label(Role::Button, "More").rect().center();
    ui.click_at(more);
    ui.step_until("the More menu", |ui| ui.query_by_label("Sync subtitle…").is_some());
    let entry = ui.harness().get_by_label("Sync subtitle…").rect().center();
    ui.click_at(entry);
    ui.step_until("the LAPSE dialog", |ui| {
        ui.query_by_label_contains("Tabbyfin supports subtitle sync").is_some()
    });
}

#[test]
fn the_output_path_matches_a_file_subtitle_without_the_external_flag() {
    // Jellyfin and LAPSE can list a `Subs` folder's file with `IsExternal` false; the path is
    // what makes it a file beside the media.
    let source: MediaSourceInfo = serde_json::from_value(json!({
        "Id": "source", "MediaStreams": [
            { "Index": 1, "Path": "/private/media/movie.mkv", "Type": "Video" },
            { "Index": 2, "Path": OUTPUT, "Type": "Subtitle", "IsExternal": false },
            stream(3, FIRST)
        ]
    }))
    .unwrap();
    assert_eq!(crate::tracks::external_subtitle(&source, OUTPUT).unwrap().index, 2);
    assert!(crate::tracks::external_subtitle(&source, "movie.por.shifted.srt").is_none());
}

#[test]
fn the_item_page_announces_the_corrected_version_and_plays_it_when_chosen() {
    let _config = ConfigDir::new("subtitle-sync-item-versions");
    let server = FixtureServer::start();
    let mut movie: Value = fixture_json("item_movie");
    movie["UserData"]["Played"] = json!(false);
    movie["UserData"]["PlaybackPositionTicks"] = json!(0);
    // The corrected file belongs to the second version only.
    movie["MediaSources"] = json!([
        {
            "Id": "version-1080", "Name": "1080p",
            "MediaStreams": [
                { "Index": 0, "Type": "Video" },
                { "Index": 1, "Type": "Audio" },
                { "Index": 2, "Type": "Subtitle", "IsExternal": false }
            ]
        },
        {
            "Id": "version-720", "Name": "720p",
            "MediaStreams": [
                { "Index": 0, "Type": "Video" },
                { "Index": 1, "Type": "Audio" },
                stream(7, OUTPUT)
            ]
        }
    ]);
    server.json_value("GET", MOVIE_ITEM, &movie);
    server.json_value("GET", MOVIE_LIST, &list());
    server.json_value(
        "POST",
        SYNC,
        &json!({ "Success": true, "Verdict": "solid", "OutputPath": OUTPUT }),
    );
    server.status("POST", MOVIE_RESCAN, 204);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name: "Big Buck Bunny".to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the movie's actions", |ui| ui.query_by_label("More").is_some());
    let more = ui.harness().get_by_role_and_label(Role::Button, "More").rect().center();
    ui.click_at(more);
    ui.step_until("the More menu", |ui| ui.query_by_label("Sync subtitle…").is_some());
    let entry = ui.harness().get_by_label("Sync subtitle…").rect().center();
    ui.click_at(entry);
    ui.step_until("the LAPSE dialog", |ui| ui.query_by_label("Portuguese").is_some());
    // Enter is the dialog's other way to start the run (the button is beside the list).
    ui.harness_mut().key_press(egui::Key::Enter);
    ui.step_until("the other-version notice", |ui| {
        ui.state()
            .toasts()
            .iter()
            .any(|toast| toast.contains("another version"))
    });
    let toasts = ui.state().toasts();
    assert!(
        !toasts.iter().any(|toast| toast.contains("\"Synced subtitle added\"")),
        "the selected version has no corrected track: {toasts:?}"
    );

    // Choosing the version that holds it plays with the synced track selected.
    let picker = ui
        .harness()
        .get_by_role_and_label(Role::ComboBox, "Version")
        .rect()
        .center();
    ui.click_at(picker);
    ui.step_until("the versions", |ui| ui.query_by_label("720p").is_some());
    let entry = ui.harness().get_by_label("720p").rect().center();
    ui.click_at(entry);
    ui.step_until("the 720p version", |ui| {
        ui.get_by_role_and_label(Role::ComboBox, "Version")
            .accesskit_node()
            .value()
            .is_some_and(|value| value == "720p")
    });
    let play = ui
        .harness()
        .query_by_label_contains("Play")
        .expect("the Play action")
        .rect()
        .center();
    ui.click_at(play);
    ui.step_until("the playback request", |_| server.requests("POST", MOVIE_PLAY) == 1);
    let body = server.bodies("POST", MOVIE_PLAY)[0].clone();
    assert_eq!(body["MediaSourceId"], "version-720");
    assert_eq!(body["SubtitleStreamIndex"], 7);
}

/// With automatic selection off, the item page refreshes its list but doesn't remember the
/// corrected path, so Play leaves the track to the server and the viewer picks it themselves.
#[test]
fn the_item_page_leaves_the_synced_track_for_manual_selection_when_auto_select_is_off() {
    let _config = ConfigDir::new("subtitle-sync-item-manual");
    let mut config = Config::load();
    config.subtitle_sync_auto_select = Some(false);
    config.save().unwrap();
    let server = FixtureServer::start();
    let mut movie: Value = fixture_json("item_movie");
    movie["UserData"]["Played"] = json!(false);
    movie["UserData"]["PlaybackPositionTicks"] = json!(0);
    movie["MediaSources"] = json!([
        {
            "Id": "version-1080", "Name": "1080p",
            "MediaStreams": [
                { "Index": 0, "Type": "Video" },
                { "Index": 1, "Type": "Audio" },
                { "Index": 2, "Type": "Subtitle", "IsExternal": false }
            ]
        },
        {
            "Id": "version-720", "Name": "720p",
            "MediaStreams": [
                { "Index": 0, "Type": "Video" },
                { "Index": 1, "Type": "Audio" },
                stream(7, OUTPUT)
            ]
        }
    ]);
    server.json_value("GET", MOVIE_ITEM, &movie);
    server.json_value("GET", MOVIE_LIST, &list());
    server.json_value(
        "POST",
        SYNC,
        &json!({ "Success": true, "Verdict": "solid", "OutputPath": OUTPUT }),
    );
    server.status("POST", MOVIE_RESCAN, 204);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name: "Big Buck Bunny".to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the movie's actions", |ui| ui.query_by_label("More").is_some());
    let more = ui.harness().get_by_role_and_label(Role::Button, "More").rect().center();
    ui.click_at(more);
    ui.step_until("the More menu", |ui| ui.query_by_label("Sync subtitle…").is_some());
    let entry = ui.harness().get_by_label("Sync subtitle…").rect().center();
    ui.click_at(entry);
    ui.step_until("the LAPSE dialog", |ui| ui.query_by_label("Portuguese").is_some());
    ui.harness_mut().key_press(egui::Key::Enter);
    ui.step_until("the synced result", |ui| {
        ui.state()
            .toasts()
            .iter()
            .any(|toast| toast.contains("another version") || toast.contains("Synced subtitle added"))
    });
    // The corrected track is in the 720p version's rows, ready to be picked by hand.
    let picker = ui
        .harness()
        .get_by_role_and_label(Role::ComboBox, "Version")
        .rect()
        .center();
    ui.click_at(picker);
    ui.step_until("the versions", |ui| ui.query_by_label("720p").is_some());
    let entry = ui.harness().get_by_label("720p").rect().center();
    ui.click_at(entry);
    ui.step_until("the 720p version", |ui| {
        ui.get_by_role_and_label(Role::ComboBox, "Version")
            .accesskit_node()
            .value()
            .is_some_and(|value| value == "720p")
    });
    let play = ui
        .harness()
        .query_by_label_contains("Play")
        .expect("the Play action")
        .rect()
        .center();
    ui.click_at(play);
    ui.step_until("the playback request", |_| server.requests("POST", MOVIE_PLAY) == 1);
    let body = server.bodies("POST", MOVIE_PLAY)[0].clone();
    assert_eq!(body["MediaSourceId"], "version-720");
    assert!(
        body["SubtitleStreamIndex"].is_null(),
        "the corrected track isn't chosen automatically: {body}"
    );
}
