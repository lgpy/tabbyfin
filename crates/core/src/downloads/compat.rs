//! Legacy user-data compatibility evidence for the port: the bytes a previous shell left on
//! disk, pinned as checked-in fixtures, and proof that core's real readers and writers round-
//! trip them with no migration.
//!
//! The fixtures live in `crates/core/tests/fixtures/`:
//!
//! ```text
//! legacy-downloads/<account>/           an account's download folder as versions left it
//!   index.json                          the queue snapshot
//!   session.json                        the offline sign-in
//!   pending.json                        stop reports the server hasn't heard
//!   <item>/item.json                    three shapes: old (pre-series, pre-verified_size),
//!   <item>/media.mkv                      current finished, and current interrupted
//!   <item>/media.mkv.part                the shell's resume files, which core never reads
//!   <item>/media.mkv.part.validator
//! legacy-rewritten/<account>/           the exact bytes core's current writers produce where
//!                                       they legitimately normalize a legacy file
//! legacy-tokens/<account>               credential-fallback token files (pinned in
//!                                       `credentials::fallback`'s tests)
//! ```
//!
//! Each test documents the app test or code path its fixture's bytes were captured from, pins
//! the construction against the checked-in bytes, materializes the tree into a temp downloads
//! directory, loads it through the real readers, and re-saves through the real writers. Where
//! the current writer normalizes a legacy file, the exact output bytes are a second checked-in
//! fixture and the difference is asserted and explained — never hidden.
//!
//! Boundaries: `flush_pending` needs a `Client` and is not exercised here (its file write-back
//! is the same `write_json`/`remove_file` this module pins through `add_pending`); the `.part`
//! resume loop stays the shell's, so core's evidence for it is that the store ignores those
//! files. No network, no OS keychain: fixture bytes and temp dirs only.

use jellyfin::Ticks;
use jellyfin::models::{AuthenticationResult, BaseItemDto, PublicSystemInfo};
use serde_json::{Value, json};

use super::test_support::DownloadsDir;
use super::{
    INDEX_FILE, ITEM_FILE, Index, IndexEntry, IndexWrites, LocalItem, PENDING_FILE, PendingReport, SESSION_FILE,
    SavedState, account_dir, add_pending, find_local, has_downloads, item_dir, read_json, save_session, saved_session,
    scan_finished, write_index, write_json,
};
use crate::session::SavedSession;

/// The account key the app's downloads tests use (`server id/user id`, as
/// `config::account_key` builds it); its folder is `safe_name`'s `server_user`.
const ACCOUNT: &str = "server/user";
/// The item id the app's downloads tests use.
const ITEM: &str = "0123456789abcdef0123456789abcdef";
/// `OTHERS[0]` in the app's tests: the finished current-shape download (an episode).
const EPISODE: &str = "11111111111111111111111111111111";
/// `OTHERS[1]` in the app's tests: the interrupted download, with only its `.part` on disk.
const INTERRUPTED: &str = "22222222222222222222222222222222";

const LEGACY_INDEX: &[u8] = include_bytes!("../../tests/fixtures/legacy-downloads/server_user/index.json");
const LEGACY_SESSION: &[u8] = include_bytes!("../../tests/fixtures/legacy-downloads/server_user/session.json");
const LEGACY_PENDING: &[u8] = include_bytes!("../../tests/fixtures/legacy-downloads/server_user/pending.json");
const LEGACY_OLD_ITEM: &[u8] =
    include_bytes!("../../tests/fixtures/legacy-downloads/server_user/0123456789abcdef0123456789abcdef/item.json");
const LEGACY_OLD_MEDIA: &[u8] =
    include_bytes!("../../tests/fixtures/legacy-downloads/server_user/0123456789abcdef0123456789abcdef/media.mkv");
const LEGACY_CURRENT_ITEM: &[u8] =
    include_bytes!("../../tests/fixtures/legacy-downloads/server_user/11111111111111111111111111111111/item.json");
const LEGACY_CURRENT_MEDIA: &[u8] =
    include_bytes!("../../tests/fixtures/legacy-downloads/server_user/11111111111111111111111111111111/media.mkv");
const LEGACY_INTERRUPTED_ITEM: &[u8] =
    include_bytes!("../../tests/fixtures/legacy-downloads/server_user/22222222222222222222222222222222/item.json");
const LEGACY_PART: &[u8] =
    include_bytes!("../../tests/fixtures/legacy-downloads/server_user/22222222222222222222222222222222/media.mkv.part");
const LEGACY_VALIDATOR: &[u8] = include_bytes!(
    "../../tests/fixtures/legacy-downloads/server_user/22222222222222222222222222222222/media.mkv.part.validator"
);
const REWRITTEN_PENDING: &[u8] = include_bytes!("../../tests/fixtures/legacy-rewritten/server_user/pending.json");
const REWRITTEN_OLD_ITEM: &[u8] =
    include_bytes!("../../tests/fixtures/legacy-rewritten/server_user/0123456789abcdef0123456789abcdef/item.json");

/// Writes the checked-in legacy tree into the test's downloads directory, as an older
/// version's shell left it on disk.
fn materialize_legacy_tree() {
    let account = account_dir(ACCOUNT);
    std::fs::create_dir_all(&account).expect("the account folder");
    std::fs::write(account.join(INDEX_FILE), LEGACY_INDEX).expect("index.json");
    std::fs::write(account.join(SESSION_FILE), LEGACY_SESSION).expect("session.json");
    std::fs::write(account.join(PENDING_FILE), LEGACY_PENDING).expect("pending.json");

    let old = item_dir(ACCOUNT, ITEM);
    std::fs::create_dir_all(&old).expect("the old download's folder");
    std::fs::write(old.join(ITEM_FILE), LEGACY_OLD_ITEM).expect("the old item.json");
    std::fs::write(old.join("media.mkv"), LEGACY_OLD_MEDIA).expect("the old media file");

    let current = item_dir(ACCOUNT, EPISODE);
    std::fs::create_dir_all(&current).expect("the current download's folder");
    std::fs::write(current.join(ITEM_FILE), LEGACY_CURRENT_ITEM).expect("the current item.json");
    std::fs::write(current.join("media.mkv"), LEGACY_CURRENT_MEDIA).expect("the current media file");

    let interrupted = item_dir(ACCOUNT, INTERRUPTED);
    std::fs::create_dir_all(&interrupted).expect("the interrupted download's folder");
    std::fs::write(interrupted.join(ITEM_FILE), LEGACY_INTERRUPTED_ITEM).expect("the interrupted item.json");
    std::fs::write(interrupted.join("media.mkv.part"), LEGACY_PART).expect("the .part file");
    std::fs::write(interrupted.join("media.mkv.part.validator"), LEGACY_VALIDATOR).expect("the validator");
}

/// Pins a construction against a checked-in fixture: the real writer's bytes on the value must
/// be exactly the fixture's bytes. The construction is the capture — each test's comment says
/// which app test or code path it copies.
fn pin_capture<T: serde::Serialize>(name: &str, value: &T, fixture: &[u8]) {
    let scratch = crate::config::downloads_dir().join(format!("capture-{name}.json"));
    write_json(&scratch, value).expect("the capture write");
    let bytes = std::fs::read(&scratch).expect("the capture bytes");
    std::fs::remove_file(&scratch).expect("the scratch file");
    assert_eq!(bytes, fixture, "the construction must reproduce the checked-in fixture");
}

/// The item JSON the app's downloads tests use inline (`item_json` in
/// the egui app's `downloads.rs`), with the chapters and images a download keeps.
fn item_json(id: &str) -> Value {
    json!({
        "Id": id,
        "Name": "Downloaded",
        "Type": "Movie",
        "CanDownload": true,
        "ImageTags": {"Primary": "poster"},
        "MediaSources": [{
            "Id": "source",
            "Container": "mkv",
            "Size": 5,
            "MediaStreams": [{"Index": 0, "Type": "Video", "Codec": "h264"}],
        }],
        "Chapters": [{"StartPositionTicks": 0, "Name": "Intro"}],
    })
}

fn item(id: &str) -> BaseItemDto {
    serde_json::from_value(item_json(id)).expect("the item parses")
}

/// The queue snapshot's construction: `Downloads::index_snapshot` (the egui app's `downloads.rs`)
/// maps each entry's state and keeps the ask-order; `queue_source` sets `media_source_id`.
fn legacy_index() -> Index {
    Index {
        entries: vec![
            IndexEntry {
                item: item(ITEM),
                state: SavedState::Queued,
                media_source_id: None,
            },
            IndexEntry {
                item: item(EPISODE),
                state: SavedState::Paused,
                media_source_id: Some("source".into()),
            },
        ],
    }
}

/// The offline sign-in's construction: the same jellyfin 12.2 fixtures the existing session
/// round-trip test uses (`the_session_snapshot_round_trips` in `downloads/persist.rs`).
fn legacy_session() -> SavedSession {
    let auth: AuthenticationResult =
        serde_json::from_str(include_str!("../../../jellyfin/tests/fixtures/12.2/authenticate.json"))
            .expect("authenticate.json");
    let info: PublicSystemInfo =
        serde_json::from_str(include_str!("../../../jellyfin/tests/fixtures/12.2/public_info.json"))
            .expect("public_info.json");
    SavedSession {
        user: auth.user,
        server: info,
    }
}

fn report(item_id: &str, position: i64, played_at: &str) -> PendingReport {
    PendingReport {
        item_id: item_id.into(),
        media_source_id: "source".into(),
        position_ticks: Ticks(position),
        played_at: played_at.into(),
    }
}

/// The pending reports' construction: the shape `only_an_items_last_pending_report_goes_out`
/// (in `downloads/persist.rs`) writes for "a file written before that, holding both" of an
/// item's stops — two reports for one item, which `latest_reports` later collapses.
fn legacy_pending() -> Vec<PendingReport> {
    vec![
        report(ITEM, 200_000_000, "2026-10-14T19:00:00.000000Z"),
        report(ITEM, 300_000_000, "2026-10-14T19:05:00.000000Z"),
    ]
}

/// The old `item.json`'s construction, copied verbatim from the app test
/// `a_download_from_before_the_length_was_recorded_is_taken_as_it_is`
/// (the egui app's `downloads.rs`), which writes it with `old.to_string()`: compact JSON from
/// before episodes kept their `series` and before the finished length was recorded as
/// `verified_size`. The `size` is deliberately not the file's length, as that test sets it.
fn old_item_json() -> Value {
    json!({
        "item": item_json(ITEM),
        "source": {"Id": "source", "Container": "mkv", "MediaStreams": []},
        "subtitles": [],
        "segments": [],
        "file": "media.mkv",
        "size": 9,
    })
}

/// The finished current-shape `item.json`'s construction: the episode, series and source inline
/// JSON of the app test `a_downloaded_episode_keeps_its_series_for_offline_classification`,
/// with the poster name and recorded length `a_download_writes_the_file_and_what_plays_it`
/// asserts, written the way `start_transfer`/`save_item` write it (the egui app's `downloads.rs`).
/// The item id differs from the app test's only to keep the fixture folders distinct.
fn current_finished_item() -> LocalItem {
    let source = json!({
        "Id": "source", "Container": "mkv", "Size": 5,
        "MediaStreams": [{"Index": 0, "Type": "Video", "Codec": "h264"}],
    });
    let episode = json!({
        "Id": EPISODE, "Name": "Episode", "Type": "Episode",
        "SeriesId": "series", "CanDownload": true,
        "ImageTags": {"Primary": "poster"},
        "MediaSources": [source.clone()],
    });
    let series = json!({
        "Id": "series", "Name": "Show", "Type": "Series",
        "Genres": ["Animation"], "Tags": ["Anime"], "OriginalLanguage": "ja-JP",
    });
    LocalItem {
        item: serde_json::from_value(episode).expect("the episode parses"),
        series: Some(serde_json::from_value(series).expect("the series parses")),
        source: serde_json::from_value(source).expect("the source parses"),
        subtitles: Vec::new(),
        segments: Vec::new(),
        primary_image: Some("primary.png".into()),
        backdrop_image: None,
        file: "media.mkv".into(),
        size: 5,
        verified_size: Some(5),
    }
}

/// The interrupted download's `item.json`: what `start_transfer` writes before the media
/// starts — the current shape with `verified_size` still absent (`skip_serializing_if` drops
/// it), as the app tests `an_unfinished_download_resumes_from_its_part` and
/// `a_resume_sends_the_validator_it_kept` leave on disk beside the `.part` and its validator.
fn interrupted_item() -> LocalItem {
    LocalItem {
        item: item(INTERRUPTED),
        series: None,
        source: serde_json::from_value(json!({
            "Id": "source", "Container": "mkv", "Size": 5,
            "MediaStreams": [{"Index": 0, "Type": "Video", "Codec": "h264"}],
        }))
        .expect("the source parses"),
        subtitles: Vec::new(),
        segments: Vec::new(),
        primary_image: None,
        backdrop_image: None,
        file: "media.mkv".into(),
        size: 5,
        verified_size: None,
    }
}

#[test]
fn legacy_queue_index_round_trips_byte_identically() {
    let _dir = DownloadsDir::new("legacy-index");
    // Captured from `Downloads::index_snapshot` and `queue_source` (the egui app's `downloads.rs`)
    // as the app tests read them back: entry order is the ask-order (`the_last_queue_change_is_
    // written_when_the_session_ends`, and `an_older_queue_snapshot_never_replaces_a_newer_one`
    // in downloads/persist.rs), the Queued shape is what `a_paused_download_is_queued_for_the_
    // next_sign_in` asserts on disk, and the Paused shape and `media_source_id` are
    // `index_snapshot`'s mapping. Entries whose folders finished anyway are the stale-queue
    // state `a_finished_download_still_in_the_index_keeps_its_resume_point` supports.
    pin_capture("index", &legacy_index(), LEGACY_INDEX);

    materialize_legacy_tree();
    let path = account_dir(ACCOUNT).join(INDEX_FILE);
    let loaded: Index = read_json(&path).expect("the legacy index decodes");
    assert_eq!(loaded.entries.len(), 2, "both entries, in ask-order");
    assert_eq!(loaded.entries[0].item.id, ITEM);
    assert!(matches!(loaded.entries[0].state, SavedState::Queued));
    assert_eq!(loaded.entries[0].media_source_id, None);
    assert_eq!(loaded.entries[1].item.id, EPISODE);
    assert!(matches!(loaded.entries[1].state, SavedState::Paused));
    assert_eq!(loaded.entries[1].media_source_id.as_deref(), Some("source"));

    let writes = IndexWrites::default();
    write_index(&writes, 1, &path, &loaded);
    assert_eq!(
        std::fs::read(&path).expect("the re-saved index"),
        LEGACY_INDEX,
        "the real writer reproduces the legacy bytes"
    );
}

#[test]
fn legacy_session_snapshot_round_trips_byte_identically() {
    let _dir = DownloadsDir::new("legacy-session");
    // Captured from the sign-in save path — the app's `save_session` wrapper (the egui app's
    // downloads.rs) delegates to core's — as `the_session_snapshot_round_trips` (downloads/
    // persist.rs) exercises it with these same jellyfin 12.2 fixtures.
    pin_capture("session", &legacy_session(), LEGACY_SESSION);

    materialize_legacy_tree();
    let saved = saved_session(ACCOUNT).expect("the legacy session decodes");
    assert_eq!(saved, legacy_session(), "the decode is the construction");
    assert_eq!(saved.user.name, "dev");

    save_session(ACCOUNT, &saved);
    assert_eq!(
        std::fs::read(account_dir(ACCOUNT).join(SESSION_FILE)).expect("the re-saved session"),
        LEGACY_SESSION,
        "the real writer reproduces the legacy bytes"
    );
}

#[test]
fn legacy_pending_reports_round_trip_byte_identically() {
    let _dir = DownloadsDir::new("legacy-pending");
    // Captured from the pending-report shape `pending_reports_keep_their_persisted_shape`
    // (downloads.rs) pins and `only_an_items_last_pending_report_goes_out` (downloads/
    // persist.rs) writes for a file from before reports were deduplicated on write.
    pin_capture("pending", &legacy_pending(), LEGACY_PENDING);

    materialize_legacy_tree();
    let path = account_dir(ACCOUNT).join(PENDING_FILE);
    let loaded: Vec<PendingReport> = read_json(&path).expect("the legacy pending reports decode");
    assert_eq!(loaded, legacy_pending(), "both reports, duplicates included");

    // A verbatim re-save through the real writer reproduces the legacy bytes.
    write_json(&path, &loaded).expect("the re-save");
    assert_eq!(
        std::fs::read(&path).expect("the re-saved pending reports"),
        LEGACY_PENDING,
        "the real writer reproduces the legacy bytes"
    );

    // The real pending writer reads the legacy file and keeps only the item's latest report —
    // `add_pending`'s documented dedup, not a format change. The exact output bytes are pinned
    // as a second fixture.
    pin_capture("pending-rewritten", &[loaded[1].clone()], REWRITTEN_PENDING);
    add_pending(ACCOUNT, loaded[1].clone());
    assert_eq!(
        std::fs::read(&path).expect("the pending reports after add_pending"),
        REWRITTEN_PENDING,
        "only the item's latest report remains"
    );
}

#[test]
fn legacy_old_shape_item_loads_and_resaves_with_pinned_normalization() {
    let _dir = DownloadsDir::new("legacy-old-item");
    // Captured from the app test `a_download_from_before_the_length_was_recorded_is_taken_as_
    // it_is` (the egui app's `downloads.rs`): it writes `old.to_string()` — compact JSON — for
    // an `item.json` from before `series` and `verified_size` existed. The construction above
    // is that test's inline JSON verbatim, so this assert is the capture.
    assert_eq!(
        old_item_json().to_string().as_bytes(),
        LEGACY_OLD_ITEM,
        "the construction must reproduce the checked-in fixture"
    );

    materialize_legacy_tree();
    let path = item_dir(ACCOUNT, ITEM).join(ITEM_FILE);
    let local: LocalItem = read_json(&path).expect("the old item.json decodes");
    assert!(local.series.is_none(), "pre-series: defaulted");
    assert!(local.verified_size.is_none(), "pre-verified_size: defaulted");
    assert!(local.subtitles.is_empty() && local.segments.is_empty());
    assert_eq!(local.size, 9);
    assert_eq!(local.file, "media.mkv");

    // It still plays: with no `verified_size` on record any non-empty file is accepted,
    // whatever `size` says — the app test's point (size 9, a 5-byte file).
    let found = find_local(ACCOUNT, ITEM).expect("the old download still plays");
    assert_eq!(found.item.name, "Downloaded");
    assert!(found.series.is_none());
    assert!(has_downloads(ACCOUNT));

    // Re-saving through the real writer normalizes the file: compact becomes pretty, the
    // fields the old shape predates materialize (`series`, `primary_image`, `backdrop_image`
    // as null; `subtitles`, `segments` as []), and the item DTO re-serializes in struct field
    // order with its absent options as null. `verified_size` stays absent
    // (`skip_serializing_if`). The exact output bytes are a second checked-in fixture — the
    // normalization is asserted, not hidden.
    write_json(&path, &local).expect("the re-save");
    let resaved = std::fs::read(&path).expect("the re-saved item.json");
    assert_ne!(resaved, LEGACY_OLD_ITEM, "the writer normalizes the old shape");
    assert_eq!(resaved, REWRITTEN_OLD_ITEM, "the exact normalized bytes are pinned");
}

#[test]
fn legacy_current_shape_item_round_trips_byte_identically() {
    let _dir = DownloadsDir::new("legacy-current-item");
    // Captured from the app's download writer (`start_transfer`/`save_item`, the egui app's
    // downloads.rs) as its tests exercise it: `a_downloaded_episode_keeps_its_series_for_
    // offline_classification` (the episode, series and source JSON) and `a_download_writes_
    // the_file_and_what_plays_it` (the poster named in item.json, `verified_size` recorded
    // once the file landed).
    pin_capture("current-item", &current_finished_item(), LEGACY_CURRENT_ITEM);

    materialize_legacy_tree();
    let path = item_dir(ACCOUNT, EPISODE).join(ITEM_FILE);
    let local: LocalItem = read_json(&path).expect("the current item.json decodes");
    assert_eq!(local.verified_size, Some(5));
    assert_eq!(local.primary_image.as_deref(), Some("primary.png"));
    let series = local.series.as_ref().expect("the series came with the episode");
    assert_eq!(series.original_language.as_deref(), Some("ja-JP"));

    let found = find_local(ACCOUNT, EPISODE).expect("the finished download");
    assert_eq!(found.series.as_ref().map(|series| series.name.as_str()), Some("Show"));

    // The store finds the two finished downloads by item name and skips the interrupted one.
    let scanned = scan_finished(&account_dir(ACCOUNT));
    let names: Vec<&str> = scanned.iter().map(|(item, _)| item.name.as_str()).collect();
    assert_eq!(names, ["Downloaded", "Episode"]);

    write_json(&path, &local).expect("the re-save");
    assert_eq!(
        std::fs::read(&path).expect("the re-saved item.json"),
        LEGACY_CURRENT_ITEM,
        "the real writer reproduces the legacy bytes"
    );
}

#[test]
fn legacy_interrupted_download_keeps_its_part_out_of_the_store() {
    let _dir = DownloadsDir::new("legacy-interrupted");
    // Captured from the app tests `an_unfinished_download_resumes_from_its_part` and
    // `a_resume_sends_the_validator_it_kept` (the egui app's `downloads.rs`): an interrupted
    // transfer leaves the `item.json` `start_transfer` wrote before the media started (no
    // `verified_size` yet), the `.part` with its first bytes (`b"hel"`), and the first
    // response's validator beside it (`"\"v1\""`, the raw header value). The resume loop
    // itself stays the shell's; core's evidence is that the store ignores these files.
    pin_capture("interrupted-item", &interrupted_item(), LEGACY_INTERRUPTED_ITEM);
    assert_eq!(LEGACY_PART, b"hel".as_slice(), "the .part bytes the app test writes");
    assert_eq!(
        LEGACY_VALIDATOR,
        b"\"v1\"".as_slice(),
        "the validator bytes the app test writes"
    );

    materialize_legacy_tree();
    let dir = item_dir(ACCOUNT, INTERRUPTED);
    assert!(find_local(ACCOUNT, INTERRUPTED).is_none(), "a .part is not a download");

    let path = dir.join(ITEM_FILE);
    let local: LocalItem = read_json(&path).expect("the interrupted item.json decodes");
    assert!(
        local.verified_size.is_none(),
        "the length is recorded only once the file lands"
    );
    write_json(&path, &local).expect("the re-save");
    assert_eq!(
        std::fs::read(&path).expect("the re-saved item.json"),
        LEGACY_INTERRUPTED_ITEM,
        "the real writer reproduces the legacy bytes"
    );

    // Core's writes leave the shell's resume files byte-untouched.
    assert_eq!(
        std::fs::read(dir.join("media.mkv.part")).expect("the .part"),
        LEGACY_PART
    );
    assert_eq!(
        std::fs::read(dir.join("media.mkv.part.validator")).expect("the validator"),
        LEGACY_VALIDATOR
    );

    // Once the shell's resume loop puts the finished file in place, the store sees it: with no
    // `verified_size` on record, any non-empty file counts.
    std::fs::write(dir.join("media.mkv"), b"hello").expect("the finished file");
    assert!(find_local(ACCOUNT, INTERRUPTED).is_some());
}
