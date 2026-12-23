//! Equivalence evidence for the explicit-directory (`_in`) download persistence variants.
//!
//! Each test materializes the checked-in legacy fixture tree twice — once through the
//! env-based helpers (`account_dir`/`item_dir`) under the existing `DownloadsDir` override and
//! its mutex, once through the `_in` variants at an explicit temp path that sets no environment
//! variable — then runs the same operation through both and asserts identical bytes and
//! identical decoded values. The env-based side is the control: it is exactly what the existing
//! functions did before they became delegates.

use std::path::{Path, PathBuf};

use jellyfin::Ticks;
use jellyfin::models::{AuthenticationResult, PublicSystemInfo};

use super::test_support::DownloadsDir;
use super::{
    INDEX_FILE, ITEM_FILE, Index, IndexWrites, LocalItem, PENDING_FILE, PendingReport, SESSION_FILE, account_dir,
    account_dir_in, add_pending, add_pending_in, find_local, find_local_in, has_downloads, has_downloads_in, item_dir,
    item_dir_in, read_json, record_progress, record_progress_in, save_session, save_session_in, saved_session,
    saved_session_in, scan_finished, write_index,
};
use crate::config;
use crate::session::SavedSession;

/// The account key the legacy fixtures use; its folder is `safe_name`'s `server_user`.
const ACCOUNT: &str = "server/user";
/// The old-shape download (pre-series, pre-verified_size).
const ITEM: &str = "0123456789abcdef0123456789abcdef";
/// The finished current-shape download (an episode).
const EPISODE: &str = "11111111111111111111111111111111";
/// The interrupted download, with only its `.part` on disk.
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

/// An explicit downloads base in a temp dir, removed on drop. No environment variable is set:
/// the `_in` variants take the path directly, which is the point under test. The name differs
/// from `DownloadsDir`'s dirs so the two never collide.
struct TempBase(PathBuf);

impl TempBase {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tabbyfin-core-{}-explicit-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temporary downloads base");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempBase {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes the checked-in legacy tree into `account`, with each item's folder resolved by
/// `item_dir` — the env-based helper on the control side, the `_in` variant on the explicit
/// side, so each tree is materialized through the very resolution under test.
fn materialize_legacy_tree(account: &Path, item_dir: &dyn Fn(&str) -> PathBuf) {
    std::fs::create_dir_all(account).expect("the account folder");
    std::fs::write(account.join(INDEX_FILE), LEGACY_INDEX).expect("index.json");
    std::fs::write(account.join(SESSION_FILE), LEGACY_SESSION).expect("session.json");
    std::fs::write(account.join(PENDING_FILE), LEGACY_PENDING).expect("pending.json");

    let old = item_dir(ITEM);
    std::fs::create_dir_all(&old).expect("the old download's folder");
    std::fs::write(old.join(ITEM_FILE), LEGACY_OLD_ITEM).expect("the old item.json");
    std::fs::write(old.join("media.mkv"), LEGACY_OLD_MEDIA).expect("the old media file");

    let current = item_dir(EPISODE);
    std::fs::create_dir_all(&current).expect("the current download's folder");
    std::fs::write(current.join(ITEM_FILE), LEGACY_CURRENT_ITEM).expect("the current item.json");
    std::fs::write(current.join("media.mkv"), LEGACY_CURRENT_MEDIA).expect("the current media file");

    let interrupted = item_dir(INTERRUPTED);
    std::fs::create_dir_all(&interrupted).expect("the interrupted download's folder");
    std::fs::write(interrupted.join(ITEM_FILE), LEGACY_INTERRUPTED_ITEM).expect("the interrupted item.json");
    std::fs::write(interrupted.join("media.mkv.part"), LEGACY_PART).expect("the .part file");
    std::fs::write(interrupted.join("media.mkv.part.validator"), LEGACY_VALIDATOR).expect("the validator");
}

/// The legacy tree as the env-based helpers resolve it, under the `DownloadsDir` override.
fn materialize_env_tree() {
    materialize_legacy_tree(&account_dir(ACCOUNT), &|item| item_dir(ACCOUNT, item));
}

/// The same tree at an explicit base, resolved by the `_in` variants.
fn materialize_explicit_tree(base: &Path) {
    materialize_legacy_tree(&account_dir_in(base, ACCOUNT), &|item| item_dir_in(base, ACCOUNT, item));
}

/// The offline sign-in's construction: the same jellyfin 12.2 fixtures the existing session
/// round-trip tests use.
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

#[test]
fn explicit_dirs_resolve_the_same_folders_as_the_env_ones() {
    let _dir = DownloadsDir::new("explicit-dirs");
    let resolved = config::downloads_dir();
    assert_eq!(account_dir_in(&resolved, ACCOUNT), account_dir(ACCOUNT));
    assert_eq!(item_dir_in(&resolved, ACCOUNT, ITEM), item_dir(ACCOUNT, ITEM));

    // At any other base the shape is the same joining: <base>/<safe account>/<safe item>.
    let explicit = TempBase::new("dirs");
    assert_eq!(
        account_dir_in(explicit.path(), ACCOUNT),
        explicit.path().join("server_user")
    );
    assert_eq!(
        item_dir_in(explicit.path(), ACCOUNT, ITEM),
        explicit.path().join("server_user").join(ITEM)
    );
}

#[test]
fn explicit_session_matches_the_env_one_byte_for_byte() {
    let _dir = DownloadsDir::new("explicit-session");
    let explicit = TempBase::new("session");
    materialize_env_tree();
    materialize_explicit_tree(explicit.path());

    let env_saved = saved_session(ACCOUNT).expect("the env session decodes");
    let explicit_saved = saved_session_in(explicit.path(), ACCOUNT).expect("the explicit session decodes");
    assert_eq!(env_saved, explicit_saved, "the same decoded session");
    assert_eq!(env_saved, legacy_session(), "the control decodes as before");

    let session = legacy_session();
    save_session(ACCOUNT, &session);
    save_session_in(explicit.path(), ACCOUNT, &session);
    let env_bytes = std::fs::read(account_dir(ACCOUNT).join(SESSION_FILE)).expect("the env session bytes");
    let explicit_bytes =
        std::fs::read(account_dir_in(explicit.path(), ACCOUNT).join(SESSION_FILE)).expect("the explicit session bytes");
    assert_eq!(env_bytes, explicit_bytes, "identical bytes through both writers");
    assert_eq!(
        env_bytes, LEGACY_SESSION,
        "and the legacy bytes, as the env writer always wrote"
    );
}

#[test]
fn explicit_record_progress_matches_the_env_one_byte_for_byte() {
    let _dir = DownloadsDir::new("explicit-progress");
    let explicit = TempBase::new("progress");
    materialize_env_tree();
    materialize_explicit_tree(explicit.path());

    // A fixed `now`, and both shapes of the watch-state write: a mid-item stop, then a finished
    // one (played, position cleared, stamped with `now`).
    let now = jellyfin::time::parse_utc("2026-10-14T19:00:00.000000Z").expect("a played-at time");
    record_progress(ACCOUNT, EPISODE, Ticks(123), false, now);
    record_progress_in(explicit.path(), ACCOUNT, EPISODE, Ticks(123), false, now);
    record_progress(ACCOUNT, EPISODE, Ticks(1), true, now);
    record_progress_in(explicit.path(), ACCOUNT, EPISODE, Ticks(1), true, now);

    let env_path = item_dir(ACCOUNT, EPISODE).join(ITEM_FILE);
    let explicit_path = item_dir_in(explicit.path(), ACCOUNT, EPISODE).join(ITEM_FILE);
    let env_bytes = std::fs::read(&env_path).expect("the env item.json");
    let explicit_bytes = std::fs::read(&explicit_path).expect("the explicit item.json");
    assert_eq!(env_bytes, explicit_bytes, "identical bytes through both writers");

    let env_local: LocalItem = read_json(&env_path).expect("the env item.json decodes");
    let explicit_local: LocalItem = read_json(&explicit_path).expect("the explicit item.json decodes");
    assert_eq!(
        serde_json::to_value(&env_local).expect("the env value"),
        serde_json::to_value(&explicit_local).expect("the explicit value"),
        "the same decoded watch state"
    );
    let data = env_local.item.user_data.expect("the watch state");
    assert!(data.played);
    assert_eq!(data.playback_position_ticks, Ticks::ZERO);
    assert_eq!(data.last_played_date.as_deref(), Some("2026-10-14T19:00:00.000000Z"));
}

#[test]
fn explicit_add_pending_matches_the_env_one_byte_for_byte() {
    let _dir = DownloadsDir::new("explicit-pending");
    let explicit = TempBase::new("pending");
    materialize_env_tree();
    materialize_explicit_tree(explicit.path());

    // The legacy file holds two reports for one item; adding the later one dedups to it, as
    // `legacy_pending_reports_round_trip_byte_identically` pins for the env-based writer.
    let later = report(ITEM, 300_000_000, "2026-10-14T19:05:00.000000Z");
    add_pending(ACCOUNT, later.clone());
    add_pending_in(explicit.path(), ACCOUNT, later.clone());

    let env_path = account_dir(ACCOUNT).join(PENDING_FILE);
    let explicit_path = account_dir_in(explicit.path(), ACCOUNT).join(PENDING_FILE);
    let env_bytes = std::fs::read(&env_path).expect("the env pending.json");
    let explicit_bytes = std::fs::read(&explicit_path).expect("the explicit pending.json");
    assert_eq!(env_bytes, explicit_bytes, "identical bytes through both writers");
    assert_eq!(env_bytes, REWRITTEN_PENDING, "and the pinned rewritten bytes");

    let env_pending: Vec<PendingReport> = read_json(&env_path).expect("the env reports decode");
    let explicit_pending: Vec<PendingReport> = read_json(&explicit_path).expect("the explicit reports decode");
    assert_eq!(env_pending, explicit_pending, "the same decoded reports");
    assert_eq!(env_pending, vec![later], "only the item's latest report remains");
}

#[test]
fn explicit_index_write_matches_the_env_one_byte_for_byte() {
    let _dir = DownloadsDir::new("explicit-index");
    let explicit = TempBase::new("index");
    materialize_env_tree();
    materialize_explicit_tree(explicit.path());

    // `write_index` already takes its file path explicitly; what the `_in` variants add is the
    // directory resolution, so the same snapshot goes to both resolved paths.
    let env_path = account_dir(ACCOUNT).join(INDEX_FILE);
    let explicit_path = account_dir_in(explicit.path(), ACCOUNT).join(INDEX_FILE);
    let env_index: Index = read_json(&env_path).expect("the env index decodes");
    let explicit_index: Index = read_json(&explicit_path).expect("the explicit index decodes");
    assert_eq!(env_index.entries.len(), 2);
    assert_eq!(explicit_index.entries.len(), 2);

    write_index(&IndexWrites::default(), 1, &env_path, &env_index);
    write_index(&IndexWrites::default(), 1, &explicit_path, &explicit_index);

    let env_bytes = std::fs::read(&env_path).expect("the env index bytes");
    let explicit_bytes = std::fs::read(&explicit_path).expect("the explicit index bytes");
    assert_eq!(env_bytes, explicit_bytes, "identical bytes through both paths");
    assert_eq!(
        env_bytes, LEGACY_INDEX,
        "and the legacy bytes, as the env writer always wrote"
    );
}

#[test]
fn explicit_find_local_and_has_downloads_match_the_env_ones() {
    let _dir = DownloadsDir::new("explicit-find");
    let explicit = TempBase::new("find");
    materialize_env_tree();
    materialize_explicit_tree(explicit.path());

    assert!(has_downloads(ACCOUNT));
    assert!(has_downloads_in(explicit.path(), ACCOUNT));
    assert!(!has_downloads("nobody"), "the control has no such account either");
    assert!(!has_downloads_in(explicit.path(), "nobody"));

    // The old-shape download (no verified_size) and the current one are found through both.
    for item in [ITEM, EPISODE] {
        let env = find_local(ACCOUNT, item).expect("the env find");
        let found = find_local_in(explicit.path(), ACCOUNT, item).expect("the explicit find");
        assert_eq!(
            serde_json::to_value(&env.item).expect("the env item"),
            serde_json::to_value(&found.item).expect("the explicit item"),
            "the same item"
        );
        assert_eq!(
            serde_json::to_value(&env.series).expect("the env series"),
            serde_json::to_value(&found.series).expect("the explicit series"),
            "the same series"
        );
        assert_eq!(
            serde_json::to_value(&env.source).expect("the env source"),
            serde_json::to_value(&found.source).expect("the explicit source"),
            "the same source"
        );
        assert_eq!(
            serde_json::to_value(&env.segments).expect("the env segments"),
            serde_json::to_value(&found.segments).expect("the explicit segments"),
            "the same segments"
        );
        let file_names = |media: &super::LocalMedia| {
            media
                .subtitles
                .iter()
                .map(|(index, path)| {
                    (
                        *index,
                        path.file_name().expect("a file name").to_string_lossy().into_owned(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(file_names(&env), file_names(&found), "the same subtitles");
        // The paths differ only by the base directory.
        assert_eq!(
            env.path
                .strip_prefix(account_dir(ACCOUNT))
                .expect("under the env account"),
            found
                .path
                .strip_prefix(account_dir_in(explicit.path(), ACCOUNT))
                .expect("under the explicit account"),
            "the same relative path"
        );
    }

    // The interrupted download (.part only) is not found through either.
    assert!(find_local(ACCOUNT, INTERRUPTED).is_none());
    assert!(find_local_in(explicit.path(), ACCOUNT, INTERRUPTED).is_none());

    // `scan_finished` already takes the account dir explicitly: both resolved accounts scan
    // the same finished downloads, in the same order.
    let env_scanned = scan_finished(&account_dir(ACCOUNT));
    let explicit_scanned = scan_finished(&account_dir_in(explicit.path(), ACCOUNT));
    let env_names: Vec<&str> = env_scanned.iter().map(|(item, _)| item.name.as_str()).collect();
    let explicit_names: Vec<&str> = explicit_scanned.iter().map(|(item, _)| item.name.as_str()).collect();
    assert_eq!(env_names, explicit_names);
    assert_eq!(env_names, ["Downloaded", "Episode"]);
}
