//! LAPSE subtitle sync through the item page's dialog: the plugin's list and its errors,
//! which runs are applied (a solid verdict whose corrected track the server then lists)
//! and which are only reported, cancelling a run in flight, and a corrected track the
//! server never lists.
//!
//! Ported from the egui suite's subtitle_sync.rs. The dialog is driven through the item
//! page now (More's sync entry), which passes no preselected track, so a test that syncs
//! a specific track clicks its row first; outcomes the egui harness read as
//! Finished::Synced/Unchanged are asserted at the item page's equivalents (the dialog
//! closing, its toasts, and the requests it made). The player-side apply state machine
//! (apply_synced_subtitle) is covered by the player's own tests' idioms and is left to
//! that file; the item-page version-picker/play flow is likewise not re-driven here.

use std::time::Duration;

use serde_json::{Value, json};

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

const MOVIE: &str = "d265861eae31cee1d44b13adac305eac";
const ITEM: &str = "/Items/d265861eae31cee1d44b13adac305eac";
const LIST: &str = "/Lapse/Items/d265861eae31cee1d44b13adac305eac/Subtitles";
const SYNC: &str = "/Lapse/Sync";
const RESCAN: &str = "/Lapse/Items/d265861eae31cee1d44b13adac305eac/Rescan";
const FIRST: &str = "/private/media/movie.eng.srt";
const CURRENT: &str = "/private/media/movie.por.srt";
const OUTPUT: &str = "/private/media/movie.por.shifted.srt";

/// The fixture movie served at ITEM, its versions replaced by one source carrying
/// streams: the item the dialog's refreshed reads answer with (and the page loads with,
/// unless a test mounts one-answers first).
fn item_with_streams(streams: &[Value]) -> Value {
    let mut movie: Value = fixture_json("item_movie");
    // A video stream first, so the page still renders the item as served.
    let mut all = vec![json!({ "Index": 0, "Type": "Video", "Codec": "h264" })];
    all.extend(streams.iter().cloned());
    movie["MediaSources"] = json!([{ "Id": "s1", "MediaStreams": all }]);
    movie
}

fn stream(index: i32, path: &str) -> Value {
    json!({ "Index": index, "Type": "Subtitle", "IsExternal": true, "Path": path, "Codec": "subrip" })
}

fn list() -> Value {
    json!([
        { "Path": FIRST, "DisplayName": "English", "Supported": true, "Format": "srt" },
        { "Path": CURRENT, "DisplayName": "Portuguese", "Supported": true },
        { "Path": "/private/media/picture.sub", "DisplayName": "/private/media/picture.sub", "Supported": false }
    ])
}

/// The movie's page, ready for its More menu. The caller mocks the item and plugin first.
fn movie_page(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Item {
        id: MOVIE.into(),
        name: "Test Movie (2024)".into(),
    });
    h.wait_for_role_label("button", "More");
    h
}

/// More's sync entry picked: the dialog up over the page.
fn open_sync(h: &mut AppHarness) {
    h.click_role_label("button", "More");
    h.wait_for_role_label("menu-item", "Sync subtitle\u{2026}");
    h.click_role_label("menu-item", "Sync subtitle\u{2026}");
}

/// A solid sync of the clicked track posts that track's path, rescans, and waits until the
/// refreshed item lists the corrected sidecar; the page then closes the dialog and
/// announces the corrected subtitle on the selected version.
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
    // The page load and the first refreshed read still lack the sidecar; the next lists it.
    let stale = item_with_streams(&[stream(2, CURRENT), stream(3, FIRST)]);
    server.json_once("GET", ITEM, &stale);
    server.json_once("GET", ITEM, &stale);
    server.json_value(
        "GET",
        ITEM,
        &item_with_streams(&[stream(3, CURRENT), stream(8, OUTPUT)]),
    );
    let mut h = movie_page(&server);
    open_sync(&mut h);
    h.wait_for_label("Portuguese");
    assert!(h.has_label("English"));
    assert!(!h.has_label_contains("/private/media"), "no server path is shown");
    // The item page preselects nothing, so the Portuguese row is clicked to preselect it.
    h.click_role_label("button", "Portuguese");
    h.frames(2);
    h.click_role_label("button", "Sync");

    h.step_until("the corrected track announced", |h| {
        h.has_label_contains("Synced subtitle added") && !h.has_label("Portuguese")
    });
    assert!(
        !h.has_label_contains("another version"),
        "the corrected track is on the selected version, not another one"
    );
    let sent = server.bodies("POST", SYNC);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["SubtitlePath"], CURRENT);
    assert_eq!(server.requests("POST", RESCAN), 1);
    assert!(
        server.requests("GET", ITEM) >= 3,
        "the refreshed streams were polled ({} item reads)",
        server.requests("GET", ITEM)
    );
}

/// The plugin missing, a refusal, and an empty list each get their explanation; only a
/// missing plugin offers the setup guide, and none offers a Sync button. (Reaching the
/// dialog at all also covers the egui original's item-menu entry test.)
#[test]
fn list_errors_and_empty_results_are_explained() {
    let _config = ConfigDir::new("subtitle-sync-list");
    for (status, message, guide) in [
        (404, "Tabbyfin supports subtitle sync", true),
        (403, "Your account isn't allowed to sync subtitles.", false),
    ] {
        let server = FixtureServer::start();
        let movie: Value = fixture_json("item_movie");
        server.json_value("GET", ITEM, &movie);
        server.status("GET", LIST, status);
        let mut h = movie_page(&server);
        open_sync(&mut h);
        h.step_until("the list error", |h| h.has_label_contains(message));
        assert!(!h.has_role_label("button", "Sync"), "labels: {:?}", h.all_names());
        assert_eq!(
            h.has_label("LAPSE installation guide"),
            guide,
            "only a missing plugin offers the setup guide"
        );
    }

    let server = FixtureServer::start();
    let movie: Value = fixture_json("item_movie");
    server.json_value("GET", ITEM, &movie);
    server.json_value("GET", LIST, &json!([]));
    let mut h = movie_page(&server);
    open_sync(&mut h);
    h.step_until("the empty message", |h| h.has_label_contains("has no subtitles"));
    assert!(!h.has_role_label("button", "Sync"));
}

/// A run LAPSE won't stand behind (or one that failed) is reported in the dialog, which
/// stays open: nothing rescans and the item is not re-read.
#[test]
fn review_and_failures_stay_open_without_rescanning() {
    let _config = ConfigDir::new("subtitle-sync-review");
    for (result, message) in [
        (
            json!({ "Success": true, "Verdict": "unsure", "OutputPath": OUTPUT }),
            "wrote a candidate file",
        ),
        (
            json!({ "Success": true, "Skipped": true }),
            "left this subtitle unchanged",
        ),
        (json!({ "Success": true }), "didn't report how confident"),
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
        let movie: Value = fixture_json("item_movie");
        server.json_value("GET", ITEM, &movie);
        server.json_value("GET", LIST, &list());
        server.json_value("POST", SYNC, &result);
        let mut h = movie_page(&server);
        open_sync(&mut h);
        h.wait_for_label("Portuguese");
        let item_reads = server.requests("GET", ITEM);
        h.click_role_label("button", "Sync");
        h.step_until("the sync message", |h| h.has_label_contains(message));
        assert!(h.has_label("Portuguese"), "the dialog stays open");
        assert!(!h.has_label_contains("/private/media"), "no server path is shown");
        assert_eq!(server.requests("POST", RESCAN), 0);
        assert_eq!(server.requests("GET", ITEM), item_reads, "the item wasn't re-read");
    }
}

/// Already aligned: the dialog closes with the unchanged notice and nothing rescans.
#[test]
fn already_aligned_leaves_the_subtitle_unchanged() {
    let _config = ConfigDir::new("subtitle-sync-unchanged");
    let server = FixtureServer::start();
    let movie: Value = fixture_json("item_movie");
    server.json_value("GET", ITEM, &movie);
    server.json_value("GET", LIST, &list());
    server.json_value(
        "POST",
        SYNC,
        &json!({ "Success": true, "Skipped": true, "AlreadyInSync": true }),
    );
    let mut h = movie_page(&server);
    open_sync(&mut h);
    h.wait_for_label("Portuguese");
    h.click_role_label("button", "Sync");
    h.step_until("the unchanged result", |h| {
        h.has_label_contains("Subtitle is already in sync") && !h.has_label("Portuguese")
    });
    assert_eq!(server.requests("POST", RESCAN), 0);
}

/// Esc doesn't close the dialog while a run is out: the plugin doesn't stop its engine
/// when the request goes away, so the answer still arrives and is shown; with nothing
/// running, Esc closes it normally.
#[test]
fn escape_while_syncing_keeps_the_dialog_and_the_result() {
    let _config = ConfigDir::new("subtitle-sync-cancel");
    let server = FixtureServer::start();
    let movie: Value = fixture_json("item_movie");
    server.json_value("GET", ITEM, &movie);
    server.json_value("GET", LIST, &list());
    server.json_delayed(
        "POST",
        SYNC,
        &json!({ "Success": false, "Error": "/private/media/failed.srt" }),
        Duration::from_millis(600),
    );
    let mut h = movie_page(&server);
    open_sync(&mut h);
    h.wait_for_label("Portuguese");
    h.click_role_label("button", "Sync");
    h.step_until("the sync in progress", |h| {
        server.requests("POST", SYNC) == 1 && h.has_label_contains("Syncing subtitle")
    });
    h.escape();
    h.frames(3);
    assert!(h.has_label("Portuguese"), "Esc didn't close it while syncing");
    h.step_until("the failure message", |h| {
        h.has_label_contains("couldn't sync this subtitle")
    });
    assert!(h.has_label("Portuguese"), "the result is still shown in the dialog");
    assert_eq!(server.requests("POST", RESCAN), 0);
    h.escape();
    h.step_until("the dialog to close", |h| !h.has_label("Portuguese"));
    assert_eq!(server.requests("POST", SYNC), 1);
}

/// A corrected track Jellyfin never lists: the dialog says so and asks the plugin for its
/// list again, rather than leaving the old list up to invite another run.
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
    server.json_value("GET", ITEM, &item_with_streams(&[stream(2, CURRENT), stream(3, FIRST)]));
    let mut h = movie_page(&server);
    open_sync(&mut h);
    h.wait_for_label("Portuguese");
    h.click_role_label("button", "Sync");
    h.step_until("the missing track message", |h| h.has_label_contains("hasn't listed"));
    assert_eq!(server.requests("POST", RESCAN), 1);
    h.step_until("the refreshed list", |h| h.has_label("Shifted"));
    assert_eq!(server.requests("GET", LIST), 2);
}
