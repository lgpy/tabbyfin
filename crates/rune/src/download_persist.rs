//! Headless Rune harness for the core download persistence built on the store's on-disk shape:
//! the offline session file, the watch state a stopped playback leaves, the pending stop
//! reports, the queue snapshot write, and finding what is on disk.
//!
//! This is a persistence harness, not a production Downloads page or offline player. The shell
//! supplies the fixture inputs — a temp root folder, an account key, item ids, and the persisted
//! values — and the fixture keys S/L/P/A/F/C/H/I drive the real core functions, with the results
//! projected into real Rune elements. The keys are fixture inputs, not proposed production
//! bindings.
//!
//! Path-resolution boundary: the account-keyed entry points — `save_session`/`saved_session`,
//! `record_progress`, `add_pending`, `find_local`, `has_downloads` — resolve their base folder
//! through `account_dir`/`item_dir`, which read the process-global `TABBYFIN_DOWNLOADS_DIR`/
//! `TABBYFIN_CONFIG_DIR`. This harness never sets those, so each of those entry points is
//! exercised as its explicit-path composition: the same real `read_json`/`write_json`/
//! `offline_watch_state`/`media_length`/`scan_finished` calls at the same relative layout under
//! the shell's temp root, which stands in for `config::downloads_dir()`. Each composition point
//! is marked in the code below. `account_dir`/`item_dir` themselves are checked read-only for
//! the path layout, as the `download_store` harness does. The path-taking entry points —
//! `write_index`, `scan_finished`, `finished`, `media_length` — are called directly.
//!
//! UNRUN boundaries, explicit:
//! - `flush_pending` needs a `Client` and the network: it is not called at all;
//! - the account-keyed entry points listed above are not invoked directly (their base folder is
//!   process-global); their marked compositions are, and the layout checks are read-only;
//! - no real download or transfer and no `.part` resume loop: the `.part`/`.validator` files are
//!   checked-in fixture bytes that every run asserts stayed byte-untouched;
//! - no real Jellyfin server: every DTO is a local fixture, mostly the checked-in 12.2 and
//!   legacy-downloads bytes;
//! - no `SystemTime::now()`: the fixture clock is parsed from a fixed ISO-8601 string, so every
//!   persisted date is deterministic;
//! - no OS keychain and no token anywhere: `SavedSession` is token-free by construction, and the
//!   written bytes and element keys are asserted to contain none;
//! - the Unix folder-fsync in `write_json` (`sync_dir`) is compiled out on Windows, so that path
//!   is not executed here;
//! - no windowed Rune run, GPU, or physical input: the headless runtime only; no Linux, macOS,
//!   or Android;
//! - these are fixture inputs, not production bindings.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::SystemTime;

use jellyfin::Ticks;
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::downloads::{
    INDEX_FILE, ITEM_FILE, Index, IndexWrites, LocalItem, LocalMedia, PENDING_FILE, PendingReport, SESSION_FILE,
    media_length, offline_watch_state, read_json, safe_name, scan_finished, write_index, write_json,
};
use tabbyfin_core::session::SavedSession;

/// Shell-supplied fixture inputs and the persistence results projected from them.
#[derive(Default)]
pub struct State {
    /// The temp root the shell picked; it stands in for `config::downloads_dir()`, and every
    /// write stays under it.
    pub root: PathBuf,
    /// The fixture account key (`<server id>/<user id>`).
    pub account: String,
    /// The fixture item the P and F keys act on.
    pub item_id: String,
    /// The fixture offline session; token-free by construction.
    pub session: Option<SavedSession>,
    /// The fixture playback stop: position, whether it finished, and the deterministic clock.
    pub position: Ticks,
    pub finished: bool,
    pub now: Option<SystemTime>,
    /// The fixture stop reports, added one per A press in order.
    pub reports: Vec<PendingReport>,
    /// The fixture queue snapshot and its sequence number for the I key.
    pub index: Option<Index>,
    pub seq: u64,
    /// The queue-snapshot write guard the I key writes through, kept across presses.
    writes: IndexWrites,
    /// Results of the last fixture key, projected into elements by the view.
    written: Vec<String>,
    projected: Vec<String>,
    next_report: usize,
}

impl State {
    /// The account folder `account_dir` would use, under the shell's temp root instead of the
    /// process-global downloads directory.
    fn account_folder(&self) -> PathBuf {
        self.root.join(safe_name(&self.account))
    }

    fn item_folder(&self) -> PathBuf {
        self.account_folder().join(safe_name(&self.item_id))
    }

    /// The path relative to the shell's root, with `/` separators on every platform.
    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .expect("a path under the shell's root")
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    fn begin(&mut self) {
        self.written.clear();
        self.projected.clear();
    }

    /// S: the `save_session` composition — the real `write_json` at the account folder's
    /// `session.json`. The entry point itself resolves `account_dir` through the process-global
    /// downloads directory, which this harness never sets; only that base differs here.
    fn save_session_fixture(&mut self) -> bool {
        self.begin();
        let path = self.account_folder().join(SESSION_FILE);
        let written = self
            .session
            .as_ref()
            .is_some_and(|session| write_json(&path, session).is_ok());
        if !written {
            return false;
        }
        self.written.push(self.relative(&path));
        true
    }

    /// L: the `saved_session` composition — the real `read_json` back. Only the user/server
    /// identity is projected, never a token (the type has no token field at all).
    fn load_session_fixture(&mut self) -> bool {
        self.begin();
        let path = self.account_folder().join(SESSION_FILE);
        match read_json::<SavedSession>(&path) {
            Some(saved) => {
                self.projected.push(format!("session-user-{}", saved.user.name));
                self.projected.push(format!("session-user-id-{}", saved.user.id));
                self.projected.push(format!(
                    "session-server-id-{}",
                    saved.server.id.as_deref().unwrap_or_default()
                ));
                self.projected.push(format!(
                    "session-server-version-{}",
                    saved.server.version.as_deref().unwrap_or_default()
                ));
            }
            None => self.projected.push("session-missing".to_owned()),
        }
        true
    }

    /// P: the `record_progress` composition, mirroring the entry point's body at the explicit
    /// item folder (which `item_dir` would resolve through the process-global downloads
    /// directory): read `item.json`, apply the real `offline_watch_state` policy, stamp the
    /// played-at date from the fixture clock, and write back through the real `write_json`.
    fn record_progress_fixture(&mut self) -> bool {
        self.begin();
        let Some(now) = self.now else {
            return false;
        };
        let path = self.item_folder().join(ITEM_FILE);
        let Some(mut local) = read_json::<LocalItem>(&path) else {
            self.projected.push("progress-missing".to_owned());
            return true;
        };
        let total = local.item.run_time_ticks.or(local.source.run_time_ticks);
        let progress = offline_watch_state(self.position, total, self.finished);
        let data = local.item.user_data.get_or_insert_with(Default::default);
        data.played = progress.played;
        data.playback_position_ticks = progress.position;
        if progress.played {
            data.last_played_date = Some(jellyfin::time::format_utc(now));
        }
        if write_json(&path, &local).is_err() {
            return false;
        }
        self.written.push(self.relative(&path));
        self.projected.push(format!("progress-played-{}", progress.played));
        self.projected
            .push(format!("progress-position-{}", progress.position.0));
        self.projected.push(
            if progress.played {
                "progress-stamped-yes"
            } else {
                "progress-stamped-no"
            }
            .to_owned(),
        );
        true
    }

    /// A: the `add_pending` composition, mirroring the entry point's read-modify-write at the
    /// explicit account folder: read `pending.json`, drop the item's earlier reports, push the
    /// new one, write back. The entry point's static mutex is uncontended in this
    /// single-threaded harness.
    fn add_pending_fixture(&mut self) -> bool {
        self.begin();
        let Some(report) = self.reports.get(self.next_report).cloned() else {
            return false;
        };
        self.next_report += 1;
        let path = self.account_folder().join(PENDING_FILE);
        let mut pending: Vec<PendingReport> = read_json(&path).unwrap_or_default();
        pending.retain(|earlier| earlier.item_id != report.item_id);
        pending.push(report);
        if write_json(&path, &pending).is_err() {
            return false;
        }
        self.written.push(self.relative(&path));
        self.projected.push(format!("pending-count-{}", pending.len()));
        for (position, report) in pending.iter().enumerate() {
            self.projected.push(format!("pending-{position}-{}", report.item_id));
            self.projected
                .push(format!("pending-{position}-position-{}", report.position_ticks.0));
        }
        true
    }

    /// F: the `find_local` composition, mirroring the entry point's body at the explicit item
    /// folder: read `item.json`, require the finished file through the real `media_length`, and
    /// assemble the same `LocalMedia` (a `.part` is not a download). Only the `item_dir` base
    /// resolution differs.
    fn find_local_fixture(&mut self) -> bool {
        self.begin();
        let dir = self.item_folder();
        let found = read_json::<LocalItem>(&dir.join(ITEM_FILE)).and_then(|local| {
            let size = media_length(&dir, &local)?;
            let media = LocalMedia {
                path: dir.join(&local.file),
                item: local.item.clone(),
                series: local.series.clone(),
                source: local.source.clone(),
                subtitles: local
                    .subtitles
                    .iter()
                    .map(|subtitle| (subtitle.index, dir.join(&subtitle.file)))
                    .filter(|(_, path)| path.is_file())
                    .collect(),
                segments: local.segments.clone(),
            };
            Some((media, size))
        });
        match found {
            Some((media, size)) => {
                let file = media
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.projected.push(format!("local-found-{}", media.item.name));
                self.projected.push(format!("local-file-{file}"));
                self.projected.push(format!("local-size-{size}"));
                self.projected.push(format!(
                    "local-series-{}",
                    if media.series.is_some() { "present" } else { "absent" }
                ));
                self.projected
                    .push(format!("local-subtitles-{}", media.subtitles.len()));
                self.projected.push(format!("local-segments-{}", media.segments.len()));
                match &media.item.user_data {
                    Some(data) => {
                        self.projected.push(format!("local-played-{}", data.played));
                        self.projected
                            .push(format!("local-resume-{}", data.playback_position_ticks.0));
                    }
                    None => {
                        self.projected.push("local-played-absent".to_owned());
                        self.projected.push("local-resume-absent".to_owned());
                    }
                }
            }
            None => self.projected.push("local-missing".to_owned()),
        }
        true
    }

    /// C: the real `scan_finished` over the shell's account folder — a path-taking entry point,
    /// called directly.
    fn scan_fixture(&mut self) -> bool {
        self.begin();
        let found = scan_finished(&self.account_folder());
        self.projected.push(format!("scan-count-{}", found.len()));
        for (position, (item, finished)) in found.iter().enumerate() {
            self.projected.push(format!("scan-{position}-{}", item.name));
            self.projected.push(format!("scan-{position}-size-{}", finished.size));
            self.projected.push(format!(
                "scan-{position}-poster-{}",
                if finished.poster.is_some() { "present" } else { "absent" }
            ));
        }
        true
    }

    /// H: the `has_downloads` composition — the real `scan_finished` over the account folder,
    /// negated, as the entry point's body does.
    fn has_downloads_fixture(&mut self) -> bool {
        self.begin();
        let has = !scan_finished(&self.account_folder()).is_empty();
        self.projected
            .push(if has { "has-downloads-yes" } else { "has-downloads-no" }.to_owned());
        true
    }

    /// I: the real `write_index` with the shell's `IndexWrites` guard at the explicit account
    /// folder — a path-taking entry point, called directly.
    fn write_index_fixture(&mut self) -> bool {
        self.begin();
        if self.index.is_none() {
            return false;
        }
        let path = self.account_folder().join(INDEX_FILE);
        let before = self.writes.written.load(Ordering::Acquire);
        write_index(
            &self.writes,
            self.seq,
            &path,
            self.index.as_ref().expect("the index was checked"),
        );
        let after = self.writes.written.load(Ordering::Acquire);
        self.projected.push(format!("index-seq-{after}"));
        // A stored sequence means the write went through unless the empty-queue early return
        // left no file behind.
        if after > before && path.exists() {
            self.written.push(self.relative(&path));
        }
        match read_json::<Index>(&path) {
            Some(read) => self.projected.push(format!("index-entries-{}", read.entries.len())),
            None => self.projected.push("index-entries-missing".to_owned()),
        }
        true
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for path in &state.written {
        page = page.child(text(path.as_str()).key(format!("written-{path}")));
    }
    for value in &state.projected {
        page = page.child(text(value.as_str()).key(format!("projected-{value}")));
    }
    page
}

/// S/L/P/A/F/C/H/I only map fixture input to the shared persistence interfaces.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Text(key) if key == "s" => state.save_session_fixture(),
        Key::Text(key) if key == "l" => state.load_session_fixture(),
        Key::Text(key) if key == "p" => state.record_progress_fixture(),
        Key::Text(key) if key == "a" => state.add_pending_fixture(),
        Key::Text(key) if key == "f" => state.find_local_fixture(),
        Key::Text(key) if key == "c" => state.scan_fixture(),
        Key::Text(key) if key == "h" => state.has_downloads_fixture(),
        Key::Text(key) if key == "i" => state.write_index_fixture(),
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune download persistence harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::SystemTime;

    use jellyfin::Ticks;
    use jellyfin::models::{AuthenticationResult, BaseItemDto, PublicSystemInfo};
    use rune::{Env, Key, KeyEvent, Mods};
    use serde_json::json;
    use tabbyfin_core::downloads::{
        INDEX_FILE, ITEM_FILE, Index, IndexEntry, LocalItem, OfflineProgress, PENDING_FILE, PendingReport,
        SESSION_FILE, SavedState, account_dir, finished, item_dir, latest_reports, media_length, offline_watch_state,
        read_json, safe_name, scan_finished, write_json,
    };
    use tabbyfin_core::session::SavedSession;

    use super::{State, spec};

    const ACCOUNT: &str = "server/user";
    /// The old-shape download of the checked-in legacy tree (pre-series, pre-verified_size).
    const ITEM: &str = "0123456789abcdef0123456789abcdef";
    /// The finished current-shape download of the legacy tree (an episode with its series).
    const EPISODE: &str = "11111111111111111111111111111111";
    /// The interrupted download of the legacy tree: only its `.part` and validator on disk.
    const INTERRUPTED: &str = "22222222222222222222222222222222";
    /// The dedicated item the watch-state test records progress on.
    const PROGRESS_ITEM: &str = "progress-item-1";
    /// The deterministic fixture clock; never `SystemTime::now()`.
    const PLAYED_AT: &str = "2026-10-14T19:00:00.000000Z";

    // The checked-in legacy tree, materialized under the shell's temp root.
    const LEGACY_SESSION: &[u8] = include_bytes!("../../core/tests/fixtures/legacy-downloads/server_user/session.json");
    const LEGACY_INDEX: &[u8] = include_bytes!("../../core/tests/fixtures/legacy-downloads/server_user/index.json");
    const LEGACY_PENDING: &[u8] = include_bytes!("../../core/tests/fixtures/legacy-downloads/server_user/pending.json");
    const LEGACY_OLD_ITEM: &[u8] = include_bytes!(
        "../../core/tests/fixtures/legacy-downloads/server_user/0123456789abcdef0123456789abcdef/item.json"
    );
    const LEGACY_OLD_MEDIA: &[u8] = include_bytes!(
        "../../core/tests/fixtures/legacy-downloads/server_user/0123456789abcdef0123456789abcdef/media.mkv"
    );
    const LEGACY_CURRENT_ITEM: &[u8] = include_bytes!(
        "../../core/tests/fixtures/legacy-downloads/server_user/11111111111111111111111111111111/item.json"
    );
    const LEGACY_CURRENT_MEDIA: &[u8] = include_bytes!(
        "../../core/tests/fixtures/legacy-downloads/server_user/11111111111111111111111111111111/media.mkv"
    );
    const LEGACY_INTERRUPTED_ITEM: &[u8] = include_bytes!(
        "../../core/tests/fixtures/legacy-downloads/server_user/22222222222222222222222222222222/item.json"
    );
    const LEGACY_PART: &[u8] = include_bytes!(
        "../../core/tests/fixtures/legacy-downloads/server_user/22222222222222222222222222222222/media.mkv.part"
    );
    const LEGACY_VALIDATOR: &[u8] = include_bytes!(
        "../../core/tests/fixtures/legacy-downloads/server_user/22222222222222222222222222222222/media.mkv.part.validator"
    );
    /// The exact bytes the pending dedup leaves for the legacy tree's two reports on one item.
    const REWRITTEN_PENDING: &[u8] =
        include_bytes!("../../core/tests/fixtures/legacy-rewritten/server_user/pending.json");

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    /// A unique per-test temp root, removed on drop. No process-global directory override is
    /// touched: every path goes to the core helpers explicitly.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "tabbyfin-rune-download-persist-{}-{name}-{sequence}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a temporary root");
            Self(path)
        }

        fn join(&self, relative: &str) -> PathBuf {
            self.0.join(relative)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fixture_now() -> SystemTime {
        jellyfin::time::parse_utc(PLAYED_AT).expect("the fixture clock")
    }

    /// The offline sign-in's construction: the same jellyfin 12.2 fixtures core's session
    /// round-trip test uses, so the written bytes pin against the checked-in `session.json`.
    fn fixture_session() -> SavedSession {
        let auth: AuthenticationResult =
            serde_json::from_str(include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json"))
                .expect("authenticate.json");
        let info: PublicSystemInfo =
            serde_json::from_str(include_str!("../../jellyfin/tests/fixtures/12.2/public_info.json"))
                .expect("public_info.json");
        SavedSession {
            user: auth.user,
            server: info,
        }
    }

    fn report(item_id: &str, position: i64, played_at: &str) -> PendingReport {
        PendingReport {
            item_id: item_id.to_owned(),
            media_source_id: "source".to_owned(),
            position_ticks: Ticks(position),
            played_at: played_at.to_owned(),
        }
    }

    /// The item JSON shape core's compat evidence pins, with the chapters and images a download
    /// keeps.
    fn item_json(id: &str) -> serde_json::Value {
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

    /// The queue snapshot construction core's compat evidence pins against the checked-in
    /// `index.json`.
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
                    media_source_id: Some("source".to_owned()),
                },
            ],
        }
    }

    fn queued_index(ids: &[&str]) -> Index {
        Index {
            entries: ids
                .iter()
                .map(|id| IndexEntry {
                    item: item(id),
                    state: SavedState::Queued,
                    media_source_id: None,
                })
                .collect(),
        }
    }

    /// Writes the checked-in legacy account tree under the shell's temp root, as an older
    /// version's shell left it on disk — the same bytes core's compat evidence materializes
    /// through `account_dir`, here under an explicit root.
    fn materialize_legacy_tree(root: &Path) {
        let account = root.join(safe_name(ACCOUNT));
        std::fs::create_dir_all(&account).expect("the account folder");
        std::fs::write(account.join(INDEX_FILE), LEGACY_INDEX).expect("index.json");
        std::fs::write(account.join(SESSION_FILE), LEGACY_SESSION).expect("session.json");
        std::fs::write(account.join(PENDING_FILE), LEGACY_PENDING).expect("pending.json");

        let old = account.join(safe_name(ITEM));
        std::fs::create_dir_all(&old).expect("the old download's folder");
        std::fs::write(old.join(ITEM_FILE), LEGACY_OLD_ITEM).expect("the old item.json");
        std::fs::write(old.join("media.mkv"), LEGACY_OLD_MEDIA).expect("the old media file");

        let current = account.join(safe_name(EPISODE));
        std::fs::create_dir_all(&current).expect("the current download's folder");
        std::fs::write(current.join(ITEM_FILE), LEGACY_CURRENT_ITEM).expect("the current item.json");
        std::fs::write(current.join("media.mkv"), LEGACY_CURRENT_MEDIA).expect("the current media file");

        let interrupted = account.join(safe_name(INTERRUPTED));
        std::fs::create_dir_all(&interrupted).expect("the interrupted download's folder");
        std::fs::write(interrupted.join(ITEM_FILE), LEGACY_INTERRUPTED_ITEM).expect("the interrupted item.json");
        std::fs::write(interrupted.join("media.mkv.part"), LEGACY_PART).expect("the .part file");
        std::fs::write(interrupted.join("media.mkv.part.validator"), LEGACY_VALIDATOR).expect("the validator");
    }

    fn runtime(state: State) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(state)
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn press(rt: &mut rune::Runtime<State>, key: &str) {
        rt.key(KeyEvent {
            key: Key::Text(key.to_owned()),
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    #[test]
    fn s_then_l_round_trip_the_session_with_the_exact_checked_in_bytes() {
        let temp = TempDir::new("session");
        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            session: Some(fixture_session()),
            ..State::default()
        });

        press(&mut rt, "s");
        let relative = format!("{}/{SESSION_FILE}", safe_name(ACCOUNT));
        assert_eq!(keys(&rt, "written-"), [format!("written-{relative}")]);

        // The exact on-disk bytes: the same construction core's compat evidence pins against
        // the checked-in `session.json`, written here through the save_session composition at
        // the explicit root.
        let path = temp.join(&relative);
        let bytes = std::fs::read(&path).expect("the written session.json");
        assert_eq!(bytes, LEGACY_SESSION, "the exact checked-in session bytes");
        let text = String::from_utf8(bytes).expect("utf-8");
        assert!(!text.to_lowercase().contains("token"), "no token in the fixture output");
        assert!(
            keys(&rt, "").iter().all(|key| !key.to_lowercase().contains("token")),
            "no token in any element key"
        );

        press(&mut rt, "l");
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-session-user-dev".to_owned(),
                "projected-session-user-id-404bcc4911024851afa0bb88dc53cdf8".to_owned(),
                "projected-session-server-id-a93d3c61bce64f4d8e8456ddf14de713".to_owned(),
                "projected-session-server-version-12.2.0".to_owned(),
            ]
        );

        // The decoded SavedSession is the fixture: the user/server identity, and no token field
        // exists on the type at all.
        let saved: SavedSession = read_json(&path).expect("the session.json decodes");
        assert_eq!(saved, fixture_session());
        assert_eq!(saved.user.name, "dev");
        assert_eq!(saved.user.id, "404bcc4911024851afa0bb88dc53cdf8");
        assert_eq!(saved.server.server_name.as_deref(), Some("tabbyfin dev"));
        assert_eq!(saved.server.id.as_deref(), Some("a93d3c61bce64f4d8e8456ddf14de713"));

        // Read-only path layout: the real `account_dir` resolves the same tail under the
        // process-global downloads directory, which this harness never sets.
        assert!(account_dir(ACCOUNT).ends_with(safe_name(ACCOUNT)));
        assert!(
            account_dir(ACCOUNT)
                .join(SESSION_FILE)
                .ends_with(PathBuf::from(safe_name(ACCOUNT)).join(SESSION_FILE))
        );
    }

    #[test]
    fn p_writes_the_exact_watch_state_for_a_mid_stop_and_a_finished_item() {
        let temp = TempDir::new("progress");
        // A finished download of an item with a known runtime, as the shell's transfer left it.
        let folder = temp.join(&format!("{}/{}", safe_name(ACCOUNT), safe_name(PROGRESS_ITEM)));
        std::fs::create_dir_all(&folder).expect("the item folder");
        let local: LocalItem = serde_json::from_value(json!({
            "item": {
                "Id": PROGRESS_ITEM,
                "Name": "Progress",
                "Type": "Movie",
                "RunTimeTicks": 1_000_000_000i64,
                "CanDownload": true
            },
            "source": { "Id": "source", "Container": "mkv", "Size": 5, "MediaStreams": [] },
            "file": "media.mkv",
            "size": 5,
            "verified_size": 5,
        }))
        .expect("the progress fixture item");
        let path = folder.join(ITEM_FILE);
        write_json(&path, &local).expect("item.json");
        std::fs::write(folder.join("media.mkv"), b"hello").expect("the media file");

        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            item_id: PROGRESS_ITEM.to_owned(),
            position: Ticks(400_000_000),
            finished: false,
            now: Some(fixture_now()),
            ..State::default()
        });

        // A mid-position stop: not played, the position kept, no played-at stamp.
        press(&mut rt, "p");
        let relative = format!("{}/{}/{ITEM_FILE}", safe_name(ACCOUNT), safe_name(PROGRESS_ITEM));
        assert_eq!(keys(&rt, "written-"), [format!("written-{relative}")]);
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-progress-played-false".to_owned(),
                "projected-progress-position-400000000".to_owned(),
                "projected-progress-stamped-no".to_owned(),
            ]
        );
        let text = std::fs::read_to_string(&path).expect("the rewritten item.json");
        assert!(
            text.contains(
                "    \"UserData\": {\n      \"PlaybackPositionTicks\": 400000000,\n      \"PlayedPercentage\": null,\n      \"PlayCount\": 0,\n      \"IsFavorite\": false,\n      \"Played\": false,\n      \"UnplayedItemCount\": null,\n      \"LastPlayedDate\": null\n    }"
            ),
            "the exact watch-state block for a mid-position stop"
        );
        assert!(
            !text.contains(PLAYED_AT),
            "a mid-position stop stamps no played-at date"
        );
        let saved: LocalItem = read_json(&path).expect("item.json decodes");
        let data = saved.item.user_data.expect("the watch state");
        assert!(!data.played);
        assert_eq!(data.playback_position_ticks, Ticks(400_000_000));
        assert!(data.last_played_date.is_none());

        // The policy the composition applied, called directly: the last tenth counts as played
        // and clears the resume point; finishing counts as played even with no runtime.
        assert_eq!(
            offline_watch_state(Ticks(400_000_000), Some(Ticks(1_000_000_000)), false),
            OfflineProgress {
                played: false,
                position: Ticks(400_000_000),
            }
        );
        assert_eq!(
            offline_watch_state(Ticks(899_999_999), Some(Ticks(1_000_000_000)), false),
            OfflineProgress {
                played: false,
                position: Ticks(899_999_999),
            }
        );
        assert_eq!(
            offline_watch_state(Ticks(900_000_000), Some(Ticks(1_000_000_000)), false),
            OfflineProgress {
                played: true,
                position: Ticks::ZERO,
            }
        );
        assert_eq!(
            offline_watch_state(Ticks(1), None, true),
            OfflineProgress {
                played: true,
                position: Ticks::ZERO,
            }
        );

        // A finished item: played, no position, stamped with the deterministic fixture clock.
        rt.update(|state, _| {
            state.position = Ticks(1);
            state.finished = true;
        });
        press(&mut rt, "p");
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-progress-played-true".to_owned(),
                "projected-progress-position-0".to_owned(),
                "projected-progress-stamped-yes".to_owned(),
            ]
        );
        assert_eq!(
            jellyfin::time::format_utc(fixture_now()),
            PLAYED_AT,
            "the fixture clock round-trips"
        );
        let text = std::fs::read_to_string(&path).expect("the rewritten item.json");
        assert!(
            text.contains(
                "    \"UserData\": {\n      \"PlaybackPositionTicks\": 0,\n      \"PlayedPercentage\": null,\n      \"PlayCount\": 0,\n      \"IsFavorite\": false,\n      \"Played\": true,\n      \"UnplayedItemCount\": null,\n      \"LastPlayedDate\": \"2026-10-14T19:00:00.000000Z\"\n    }"
            ),
            "the exact watch-state block for a finished item"
        );
        let saved: LocalItem = read_json(&path).expect("item.json decodes");
        let data = saved.item.user_data.expect("the watch state");
        assert!(data.played);
        assert_eq!(data.playback_position_ticks, Ticks::ZERO);
        assert_eq!(data.last_played_date.as_deref(), Some(PLAYED_AT));
    }

    #[test]
    fn a_dedups_two_reports_on_one_item_to_the_latest() {
        let temp = TempDir::new("pending");
        let earlier = report(ITEM, 200_000_000, "2026-10-14T19:00:00.000000Z");
        let later = report(ITEM, 300_000_000, "2026-10-14T19:05:00.000000Z");
        let other = report(EPISODE, 100_000_000, "2026-10-14T19:10:00.000000Z");
        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            reports: vec![earlier.clone(), later.clone(), other.clone()],
            ..State::default()
        });

        press(&mut rt, "a");
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-pending-count-1".to_owned(),
                format!("projected-pending-0-{ITEM}"),
                "projected-pending-0-position-200000000".to_owned(),
            ]
        );
        let path = temp.join(&format!("{}/{PENDING_FILE}", safe_name(ACCOUNT)));
        let saved: Vec<PendingReport> = read_json(&path).expect("pending.json decodes");
        assert_eq!(saved, vec![earlier.clone()]);

        // The second report on the same item replaces the first: only the item's latest stop
        // says where it stands.
        press(&mut rt, "a");
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-pending-count-1".to_owned(),
                format!("projected-pending-0-{ITEM}"),
                "projected-pending-0-position-300000000".to_owned(),
            ]
        );
        // The exact bytes are the checked-in rewritten fixture: the legacy tree's two reports
        // collapsed to the item's latest.
        assert_eq!(std::fs::read(&path).expect("pending.json"), REWRITTEN_PENDING);
        let saved: Vec<PendingReport> = read_json(&path).expect("pending.json decodes");
        assert_eq!(saved, vec![later.clone()]);
        // The policy function agrees: each item's last report only.
        assert_eq!(latest_reports(&[earlier.clone(), later.clone()]), vec![later.clone()]);

        // A report on another item coexists; the dedup only drops the same item's earlier ones.
        press(&mut rt, "a");
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-pending-count-2".to_owned(),
                format!("projected-pending-0-{ITEM}"),
                "projected-pending-0-position-300000000".to_owned(),
                format!("projected-pending-1-{EPISODE}"),
                "projected-pending-1-position-100000000".to_owned(),
            ]
        );
        let saved: Vec<PendingReport> = read_json(&path).expect("pending.json decodes");
        assert_eq!(saved, vec![later.clone(), other.clone()]);

        // `flush_pending` is not called: it needs a `Client` and the network (module doc).
    }

    #[test]
    fn f_c_h_find_the_finished_download_and_ignore_the_part_files() {
        let temp = TempDir::new("tree");
        materialize_legacy_tree(&temp.0);
        let account = temp.join(&safe_name(ACCOUNT));
        let episode_dir = account.join(safe_name(EPISODE));
        let interrupted_dir = account.join(safe_name(INTERRUPTED));

        // The resume files' bytes before anything runs, to prove every read leaves them
        // untouched.
        let part_before = std::fs::read(interrupted_dir.join("media.mkv.part")).expect("the .part");
        let validator_before = std::fs::read(interrupted_dir.join("media.mkv.part.validator")).expect("the validator");
        assert_eq!(part_before, LEGACY_PART);
        assert_eq!(validator_before, LEGACY_VALIDATOR);

        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            item_id: EPISODE.to_owned(),
            position: Ticks(150_000_000),
            finished: false,
            now: Some(fixture_now()),
            ..State::default()
        });

        // Record a mid-position stop on the finished episode first, so the find below has exact
        // resume data to project. The episode has no runtime on record, so the position is kept.
        press(&mut rt, "p");
        assert!(keys(&rt, "projected-").contains(&"projected-progress-played-false".to_owned()));

        // F: the finished episode is found, with its exact position/resume data.
        press(&mut rt, "f");
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-local-found-Episode".to_owned(),
                "projected-local-file-media.mkv".to_owned(),
                "projected-local-size-5".to_owned(),
                "projected-local-series-present".to_owned(),
                "projected-local-subtitles-0".to_owned(),
                "projected-local-segments-0".to_owned(),
                "projected-local-played-false".to_owned(),
                "projected-local-resume-150000000".to_owned(),
            ]
        );

        // The interrupted download is not found: a `.part` is not a download yet.
        rt.update(|state, _| state.item_id = INTERRUPTED.to_owned());
        press(&mut rt, "f");
        assert_eq!(keys(&rt, "projected-"), ["projected-local-missing".to_owned()]);

        // The old-shape `item.json` (pre-series, pre-verified_size) still plays: any non-empty
        // file counts when no verified length was recorded.
        rt.update(|state, _| state.item_id = ITEM.to_owned());
        press(&mut rt, "f");
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-local-found-Downloaded".to_owned(),
                "projected-local-file-media.mkv".to_owned(),
                "projected-local-size-5".to_owned(),
                "projected-local-series-absent".to_owned(),
                "projected-local-subtitles-0".to_owned(),
                "projected-local-segments-0".to_owned(),
                "projected-local-played-absent".to_owned(),
                "projected-local-resume-absent".to_owned(),
            ]
        );

        // C: the real `scan_finished` over the account folder finds the two finished downloads
        // by name and skips the interrupted one.
        press(&mut rt, "c");
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-scan-count-2".to_owned(),
                "projected-scan-0-Downloaded".to_owned(),
                "projected-scan-0-size-5".to_owned(),
                "projected-scan-0-poster-absent".to_owned(),
                "projected-scan-1-Episode".to_owned(),
                "projected-scan-1-size-5".to_owned(),
                "projected-scan-1-poster-present".to_owned(),
            ]
        );

        // H: the account has downloads; an account with no folder does not.
        press(&mut rt, "h");
        assert_eq!(keys(&rt, "projected-"), ["projected-has-downloads-yes".to_owned()]);
        rt.update(|state, _| state.account = "server/ghost".to_owned());
        press(&mut rt, "h");
        assert_eq!(keys(&rt, "projected-"), ["projected-has-downloads-no".to_owned()]);
        press(&mut rt, "c");
        assert_eq!(keys(&rt, "projected-"), ["projected-scan-count-0".to_owned()]);

        // The real path-taking functions agree, called directly on the explicit folders.
        let local: LocalItem = read_json(&episode_dir.join(ITEM_FILE)).expect("the episode item.json");
        assert_eq!(media_length(&episode_dir, &local), Some(5));
        let done = finished(&episode_dir).expect("the episode is finished");
        assert_eq!(done.size, 5);
        assert_eq!(done.item.name, "Episode");
        assert!(done.poster.expect("the poster path").ends_with("primary.png"));
        let interrupted: LocalItem = read_json(&interrupted_dir.join(ITEM_FILE)).expect("the interrupted item.json");
        assert_eq!(
            media_length(&interrupted_dir, &interrupted),
            None,
            "no finished file, only a .part"
        );
        let scanned = scan_finished(&account);
        let names: Vec<&str> = scanned.iter().map(|(item, _)| item.name.as_str()).collect();
        assert_eq!(names, ["Downloaded", "Episode"]);

        // Read-only path layout: the real `item_dir` resolves the same tail under the
        // process-global downloads directory, which this harness never sets.
        let mut tail = PathBuf::from(safe_name(ACCOUNT));
        tail.push(safe_name(EPISODE));
        assert!(item_dir(ACCOUNT, EPISODE).ends_with(tail));

        // Every read left the shell's resume files byte-untouched, and no media file appeared.
        assert_eq!(
            std::fs::read(interrupted_dir.join("media.mkv.part")).expect("the .part"),
            part_before
        );
        assert_eq!(
            std::fs::read(interrupted_dir.join("media.mkv.part.validator")).expect("the validator"),
            validator_before
        );
        assert!(!interrupted_dir.join("media.mkv").exists());
        let mut names: Vec<_> = std::fs::read_dir(&interrupted_dir)
            .expect("the interrupted folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                std::ffi::OsString::from(ITEM_FILE),
                std::ffi::OsString::from("media.mkv.part"),
                std::ffi::OsString::from("media.mkv.part.validator"),
            ]
        );
    }

    #[test]
    fn i_keeps_the_newest_queue_snapshot_when_writes_arrive_out_of_order() {
        let temp = TempDir::new("index");
        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            index: Some(legacy_index()),
            seq: 2,
            ..State::default()
        });

        press(&mut rt, "i");
        let relative = format!("{}/{INDEX_FILE}", safe_name(ACCOUNT));
        assert_eq!(keys(&rt, "written-"), [format!("written-{relative}")]);
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-index-seq-2".to_owned(),
                "projected-index-entries-2".to_owned(),
            ]
        );
        // The exact bytes are the checked-in legacy index fixture.
        let path = temp.join(&relative);
        assert_eq!(std::fs::read(&path).expect("index.json"), LEGACY_INDEX);

        // An older snapshot arriving later never replaces the newer one on disk.
        rt.update(|state, _| {
            state.index = Some(queued_index(&[ITEM]));
            state.seq = 1;
        });
        press(&mut rt, "i");
        assert!(keys(&rt, "written-").is_empty(), "the older write is skipped");
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-index-seq-2".to_owned(),
                "projected-index-entries-2".to_owned(),
            ],
            "the newer snapshot stays"
        );

        // A newer snapshot still goes through, even an empty one over an existing file.
        rt.update(|state, _| {
            state.index = Some(queued_index(&[]));
            state.seq = 3;
        });
        press(&mut rt, "i");
        assert_eq!(keys(&rt, "written-"), [format!("written-{relative}")]);
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-index-seq-3".to_owned(),
                "projected-index-entries-0".to_owned(),
            ]
        );
        let saved: Index = read_json(&path).expect("index.json decodes");
        assert!(saved.entries.is_empty());
    }

    #[test]
    fn i_leaves_no_file_behind_for_an_empty_queue() {
        let temp = TempDir::new("empty-index");
        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            index: Some(queued_index(&[])),
            seq: 1,
            ..State::default()
        });

        press(&mut rt, "i");
        assert!(
            keys(&rt, "written-").is_empty(),
            "no file is written for an empty queue"
        );
        assert_eq!(
            keys(&rt, "projected-"),
            [
                "projected-index-seq-1".to_owned(),
                "projected-index-entries-missing".to_owned(),
            ]
        );
        assert!(!temp.join(&format!("{}/{INDEX_FILE}", safe_name(ACCOUNT))).exists());
    }
}
