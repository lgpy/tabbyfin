//! The higher-level persistence built on the store's on-disk shape (`store`), shared by every
//! shell: the queue snapshot write, the offline session file, a downloaded item's watch state,
//! the pending stop reports, and finding what is on disk (a finished download, and whether an
//! account has one).
//!
//! Directory convention: the plain functions (`find_local`, `has_downloads`, `save_session`,
//! `saved_session`, `record_progress`, `add_pending`, `flush_pending`) resolve the platform
//! downloads directory through `config::downloads_dir()` (the `TABBYFIN_DOWNLOADS_DIR` /
//! `TABBYFIN_CONFIG_DIR` overrides); their `_in` variants take that base directory explicitly as
//! the first parameter (after the `Client`, for `flush_pending_in`) and do the same work on it.
//! Headless harnesses and future shells should use the `_in` variants; the plain ones delegate
//! to them with the resolved directory. `finished`, `media_length`, `scan_finished` and
//! `write_index` already take the directory or file path explicitly and need no variant.
//!
//! The shell keeps the transfers, the `.part` resume loop, the workers, the queue's in-memory
//! state, and the discovery that re-queues a damaged download. What lands on disk is defined
//! here, so changing it requires persisted-data compatibility evidence.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use jellyfin::models::{BaseItemDto, MediaSegmentDto, MediaSourceInfo, MediaStream};
use jellyfin::{Client, PlaybackReport, Ticks};
use url::Url;

use super::{
    ITEM_FILE, Index, LocalItem, PENDING_FILE, PendingReport, SESSION_FILE, account_dir_in, item_dir_in,
    latest_reports, offline_watch_state, read_json, subtitle_files as offline_subtitle_files, write_json,
};
// The tests below resolve their folders through the env-based helpers, as before.
#[cfg(test)]
use super::{account_dir, item_dir};
use crate::config;
use crate::session::SavedSession;

/// A finished download, as playback finds it.
#[derive(Debug, Clone)]
pub struct LocalMedia {
    pub path: PathBuf,
    pub item: BaseItemDto,
    /// An episode's saved parent series, for classification while offline.
    pub series: Option<BaseItemDto>,
    pub source: MediaSourceInfo,
    /// Jellyfin stream index and the file holding it, for the external subtitles that are there.
    pub subtitles: Vec<(i32, PathBuf)>,
    /// For the player's skip buttons when the server can't be asked (`playback::details`).
    pub segments: Vec<MediaSegmentDto>,
}

impl LocalMedia {
    /// The external subtitles as the player loads them, in `source.media_streams` order.
    pub fn subtitle_files(&self) -> Vec<(MediaStream, Url)> {
        offline_subtitle_files(&self.source, &self.subtitles)
    }
}

/// The finished download of `item_id` under an explicit downloads base `base`, for playback.
/// Reads the disk, so call it off the UI thread (`tokio::task::spawn_blocking`).
pub fn find_local_in(base: &Path, account_key: &str, item_id: &str) -> Option<LocalMedia> {
    let dir = item_dir_in(base, account_key, item_id);
    let local: LocalItem = read_json(&dir.join(ITEM_FILE))?;
    let path = dir.join(&local.file);
    // A finished file is the source of truth: a `.part` isn't a download yet, nor is a file that
    // isn't the size it should be.
    media_length(&dir, &local)?;
    Some(LocalMedia {
        path,
        source: local.source,
        subtitles: local
            .subtitles
            .iter()
            .map(|subtitle| (subtitle.index, dir.join(&subtitle.file)))
            .filter(|(_, path)| path.is_file())
            .collect(),
        item: local.item,
        series: local.series,
        segments: local.segments,
    })
}

/// The finished download of `item_id` in the platform downloads directory, for playback; see
/// [`find_local_in`] for the explicit-base variant this delegates to.
pub fn find_local(account_key: &str, item_id: &str) -> Option<LocalMedia> {
    find_local_in(&config::downloads_dir(), account_key, item_id)
}

/// A finished download as its folder holds it: the item as `item.json` has it, the media
/// file's size, and its poster when one was saved with it.
pub struct Finished {
    pub item: BaseItemDto,
    pub size: u64,
    pub poster: Option<PathBuf>,
}

/// `Some` when the item's folder holds its finished media file; the state a done download is
/// in, whatever `index.json` says.
pub fn finished(dir: &Path) -> Option<Finished> {
    let local: LocalItem = read_json(&dir.join(ITEM_FILE))?;
    let size = media_length(dir, &local)?;
    Some(Finished {
        size,
        poster: local.poster(dir),
        item: local.item,
    })
}

/// The length of the item's media file in `dir` when it's all there: as long as the transfer
/// that finished it counted (`verified_size`), or any length but none for a download from before
/// that was recorded. A shorter or empty file is what a power loss can leave behind a rename,
/// and it mustn't play or count as done. `size` isn't a check: it can be the library's figure
/// for a file the server serves at another length.
pub fn media_length(dir: &Path, local: &LocalItem) -> Option<u64> {
    let meta = std::fs::metadata(dir.join(&local.file)).ok()?;
    let whole = meta.is_file() && meta.len() > 0 && local.verified_size.is_none_or(|verified| meta.len() == verified);
    whole.then_some(meta.len())
}

/// Every finished download in the account's folder, for an index that lost some.
pub fn scan_finished(account: &Path) -> Vec<(BaseItemDto, Finished)> {
    let Ok(dir) = std::fs::read_dir(account) else {
        return Vec::new();
    };
    let mut found: Vec<(BaseItemDto, Finished)> = dir
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let finished = finished(&entry.path())?;
            Some((finished.item.clone(), finished))
        })
        .collect();
    found.sort_by(|(a, _), (b, _)| a.name.cmp(&b.name));
    found
}

/// Whether the account has a finished download on disk under an explicit downloads base `base`:
/// what makes opening it without the server worth it. The launch's offline check asks this.
pub fn has_downloads_in(base: &Path, account_key: &str) -> bool {
    !scan_finished(&account_dir_in(base, account_key)).is_empty()
}

/// Whether the account has a finished download in the platform downloads directory; see
/// [`has_downloads_in`] for the explicit-base variant this delegates to.
pub fn has_downloads(account_key: &str) -> bool {
    has_downloads_in(&config::downloads_dir(), account_key)
}

/// Keeps who this account was signed in as under an explicit downloads base `base`, so a launch
/// the server can't answer still knows its name and can show its downloads. A small file write:
/// call it off the UI thread (the shell's sign-in does, on a blocking thread).
pub fn save_session_in(base: &Path, account_key: &str, session: &SavedSession) {
    if let Err(err) = write_json(&account_dir_in(base, account_key).join(SESSION_FILE), session) {
        tracing::warn!("couldn't save the session for offline use: {err}");
    }
}

/// Keeps who this account was signed in as in the platform downloads directory; see
/// [`save_session_in`] for the explicit-base variant this delegates to.
pub fn save_session(account_key: &str, session: &SavedSession) {
    save_session_in(&config::downloads_dir(), account_key, session);
}

/// The session saved for the account under an explicit downloads base `base`, for a launch the
/// server can't answer. The offline screen signs in with it.
pub fn saved_session_in(base: &Path, account_key: &str) -> Option<SavedSession> {
    read_json(&account_dir_in(base, account_key).join(SESSION_FILE))
}

/// The session saved for the account in the platform downloads directory; see
/// [`saved_session_in`] for the explicit-base variant this delegates to.
pub fn saved_session(account_key: &str) -> Option<SavedSession> {
    saved_session_in(&config::downloads_dir(), account_key)
}

/// Writes the watch state a downloaded file's playback leaves under an explicit downloads base
/// `base`, so the next offline start resumes where this one stopped: its position, and played
/// (with no position) once it went past the last tenth or ended. A small read and write: call it
/// off the UI thread.
///
/// `now` is when the playback ended, which a played item is stamped with: the shell's clock,
/// passed in so the persisted date is the shell's to choose.
pub fn record_progress_in(
    base: &Path,
    account_key: &str,
    item_id: &str,
    position: Ticks,
    finished: bool,
    now: SystemTime,
) {
    let path = item_dir_in(base, account_key, item_id).join(ITEM_FILE);
    let Some(mut local) = read_json::<LocalItem>(&path) else {
        return;
    };
    let total = local.item.run_time_ticks.or(local.source.run_time_ticks);
    let progress = offline_watch_state(position, total, finished);
    let data = local.item.user_data.get_or_insert_with(Default::default);
    data.played = progress.played;
    data.playback_position_ticks = progress.position;
    if progress.played {
        data.last_played_date = Some(jellyfin::time::format_utc(now));
    }
    if let Err(err) = write_json(&path, &local) {
        tracing::warn!("couldn't save where the downloaded item stopped: {err}");
    }
}

/// Writes the watch state a downloaded file's playback leaves in the platform downloads
/// directory; see [`record_progress_in`] for the explicit-base variant this delegates to.
pub fn record_progress(account_key: &str, item_id: &str, position: Ticks, finished: bool, now: SystemTime) {
    record_progress_in(&config::downloads_dir(), account_key, item_id, position, finished, now);
}

/// Held across each read-modify-write of `pending.json` ([`add_pending`], and what
/// [`flush_pending`] writes back), and never across the network: each would otherwise write
/// back what it read and lose the other's change. A plain mutex, since nothing waits on anything
/// while it's held. One for every account's file, as each hold is a small file's.
static PENDING: Mutex<()> = Mutex::new(());

fn lock_pending() -> MutexGuard<'static, ()> {
    PENDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Appends a stop report the server didn't get under an explicit downloads base `base`, for
/// [`flush_pending`] to send later. A small read and write: call it off the UI thread.
pub fn add_pending_in(base: &Path, account_key: &str, report: PendingReport) {
    let path = account_dir_in(base, account_key).join(PENDING_FILE);
    let _writing = lock_pending();
    let mut pending: Vec<PendingReport> = read_json(&path).unwrap_or_default();
    // Only the item's latest stop says where it stands; sent after an earlier one, it would
    // look older than the playback that one recorded and be skipped.
    pending.retain(|earlier| earlier.item_id != report.item_id);
    pending.push(report);
    if let Err(err) = write_json(&path, &pending) {
        tracing::warn!("couldn't save the playback reports waiting for the server: {err}");
    }
}

/// Appends a stop report the server didn't get in the platform downloads directory; see
/// [`add_pending_in`] for the explicit-base variant this delegates to.
pub fn add_pending(account_key: &str, report: PendingReport) {
    add_pending_in(&config::downloads_dir(), account_key, report);
}

/// Sends the stop reports kept while the server couldn't be reached, in the order they
/// happened, reading and writing the account's `pending.json` under an explicit downloads base
/// `base`. An item the server has seen played since (its `LastPlayedDate` is newer than the
/// report's `played_at`) is left alone: that watch wins. Entries the server took or that are
/// settled are dropped, and one that fails to go stays for the next sign-in, with the ones
/// behind it (a report mustn't overtake an earlier one).
pub async fn flush_pending_in(client: &Client, base: &Path, account_key: &str) {
    let path = account_dir_in(base, account_key).join(PENDING_FILE);
    let reading = path.clone();
    let pending: Vec<PendingReport> = match tokio::task::spawn_blocking(move || read_json(&reading)).await {
        Ok(Some(pending)) => pending,
        Ok(None) => return,
        Err(err) => {
            tracing::warn!("couldn't read the pending playback reports: {err}");
            return;
        }
    };
    if pending.is_empty() {
        return;
    }
    let snapshot = pending.clone();
    // Each item's last report only, as `add_pending` keeps them: the server would take an
    // earlier one's stop as a playback newer than the later one.
    let pending = latest_reports(&pending);
    tracing::info!(count = pending.len(), "sending the playback reports the server missed");
    let mut left: Vec<PendingReport> = Vec::new();
    let mut blocked = false;
    for report in pending {
        if blocked {
            left.push(report);
            continue;
        }
        let item = match client.item(&report.item_id, &[]).await {
            Ok(item) => item,
            Err(jellyfin::Error::NotFound) => {
                tracing::info!(item = %report.item_id, "the server no longer has the item; dropping its playback report");
                continue;
            }
            Err(err) => {
                tracing::warn!(item = %report.item_id, "couldn't check where the item stands: {err}");
                blocked = true;
                left.push(report);
                continue;
            }
        };
        let watched_at = item
            .user_data
            .as_ref()
            .and_then(|data| data.last_played_date.as_deref())
            .and_then(jellyfin::time::parse_utc);
        if let Some(watched_at) = watched_at
            && jellyfin::time::parse_utc(&report.played_at).is_some_and(|at| watched_at > at)
        {
            tracing::info!(item = %report.item_id, "the item was played again since; leaving the server's state");
            continue;
        }
        let stop = PlaybackReport {
            item_id: report.item_id.clone(),
            media_source_id: report.media_source_id.clone(),
            play_session_id: None,
            position: report.position_ticks,
            ..Default::default()
        };
        match client.report_playback_stopped(&stop).await {
            Ok(()) => tracing::info!(
                item = %report.item_id,
                position = report.position_ticks.as_secs_f64(),
                "reported a playback the server missed"
            ),
            Err(err) => {
                tracing::warn!(item = %report.item_id, "couldn't report a playback the server missed: {err}");
                blocked = true;
                left.push(report);
            }
        }
    }
    // What the file holds now, not what it held when this began: a report added while the
    // requests were out is in it. Only the reports that were read and aren't left to retry come
    // out.
    let writing = path.clone();
    let written = tokio::task::spawn_blocking(move || {
        let _writing = lock_pending();
        let mut current: Vec<PendingReport> = read_json(&writing).unwrap_or_default();
        current.retain(|report| !snapshot.contains(report) || left.contains(report));
        if current.is_empty() {
            match std::fs::remove_file(&writing) {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(err),
            }
        } else {
            write_json(&writing, &current)
        }
    })
    .await;
    match written {
        Ok(Ok(())) => {}
        Ok(Err(err)) => tracing::warn!("couldn't save the playback reports still to send: {err}"),
        Err(err) => tracing::warn!("couldn't save the playback reports still to send: {err}"),
    }
}

/// Sends the stop reports kept while the server couldn't be reached, reading and writing the
/// account's `pending.json` in the platform downloads directory; see [`flush_pending_in`] for
/// the explicit-base variant this delegates to.
pub async fn flush_pending(client: &Client, account_key: &str) {
    flush_pending_in(client, &config::downloads_dir(), account_key).await;
}

/// What the writes of one account's `index.json` share: the lock that makes them take turns, and
/// the number of the newest snapshot written (readable without the lock, which a write holds
/// through its fsync).
#[derive(Default)]
pub struct IndexWrites {
    writing: Mutex<()>,
    pub written: AtomicU64,
}

/// Writes snapshot `seq` of the queue unless a newer one has been written already. A save waits
/// for the lock, so a slow older write can't land its rename after a newer one's; the one that
/// finds a newer snapshot on the disk just goes.
pub fn write_index(writes: &IndexWrites, seq: u64, path: &Path, index: &Index) {
    let _writing = writes.writing.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if writes.written.load(Ordering::Acquire) >= seq {
        return;
    }
    if index.entries.is_empty() && !path.exists() {
        // Nothing queued yet: don't leave an empty queue behind for every account signed in.
        writes.written.store(seq, Ordering::Release);
        return;
    }
    match write_json(path, index) {
        Ok(()) => writes.written.store(seq, Ordering::Release),
        Err(err) => tracing::warn!("couldn't save the download queue: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use jellyfin::ClientInfo;
    use serde_json::{Value, json};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::downloads::test_support::DownloadsDir;
    use crate::downloads::{INDEX_FILE, IndexEntry, SavedState};

    const ACCOUNT: &str = "server/user";
    const ITEM: &str = "0123456789abcdef0123456789abcdef";
    const OTHERS: [&str; 2] = ["11111111111111111111111111111111", "22222222222222222222222222222222"];

    /// An episode or movie as the server sends one, with the chapters and images a download
    /// keeps.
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

    fn dir(id: &str) -> PathBuf {
        super::item_dir(ACCOUNT, id)
    }

    /// Writes a downloaded item's `item.json` and its media file, as a finished download leaves
    /// them, for the tests that play one.
    fn finished_download(item: Value) -> LocalItem {
        std::fs::create_dir_all(dir(ITEM)).expect("the item's folder");
        let local: LocalItem = serde_json::from_value(json!({
            "item": item,
            "source": {"Id": "source", "Container": "mkv", "MediaStreams": []},
            "file": "media.mkv",
            "size": 5,
            "verified_size": 5,
        }))
        .expect("a local item");
        write_json(&dir(ITEM).join(ITEM_FILE), &local).expect("item.json");
        std::fs::write(dir(ITEM).join("media.mkv"), b"hello").expect("the media file");
        local
    }

    fn client(server: &MockServer) -> Client {
        client_at(&server.uri())
    }

    /// A client for a URL, for the tests that need none of the server's answers.
    fn client_at(url: &str) -> Client {
        let info = ClientInfo {
            client: "tabbyfin-tests".into(),
            device: "tests".into(),
            device_id: "test-device".into(),
            version: "0.1.0".into(),
        };
        Client::new(url, info).expect("the server's URL").with_token("token")
    }

    /// Waits for the tokio runtime's answer, as a shell's tasks do: the runtime is the process's
    /// shared one, and the test thread only waits.
    fn block_on<F>(future: F) -> F::Output
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let (send, receive) = std::sync::mpsc::channel();
        crate::runtime::detach(async move {
            let _ = send.send(future.await);
        });
        receive.recv().expect("the runtime answered")
    }

    fn start() -> Arc<MockServer> {
        block_on(async { Arc::new(MockServer::start().await) })
    }

    /// Mounts a mock on the runtime.
    fn mount(server: &Arc<MockServer>, mock: Mock) {
        let server = server.clone();
        block_on(async move { mock.mount(&server).await });
    }

    fn pending(item_id: &str, played_at: &str) -> PendingReport {
        PendingReport {
            item_id: item_id.to_owned(),
            media_source_id: "source".to_owned(),
            position_ticks: Ticks(200_000_000),
            played_at: played_at.to_owned(),
        }
    }

    fn write_pending(reports: &[PendingReport]) {
        write_json(&account_dir(ACCOUNT).join(PENDING_FILE), &reports.to_vec()).expect("pending.json");
    }

    fn read_pending() -> Vec<PendingReport> {
        read_json(&account_dir(ACCOUNT).join(PENDING_FILE)).unwrap_or_default()
    }

    /// Serves the item's own answer to `/Items/{id}` with `last_played` as its `LastPlayedDate`.
    fn serve_user_data(server: &Arc<MockServer>, last_played: Option<&str>) {
        let mut value = item_json(ITEM);
        if let Some(last_played) = last_played {
            value["UserData"] = json!({"LastPlayedDate": last_played});
        }
        mount(
            server,
            Mock::given(method("GET"))
                .and(path(format!("/Items/{ITEM}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(&value)),
        );
    }

    fn serve_stop(server: &Arc<MockServer>, status: u16, times: u64) {
        mount(
            server,
            Mock::given(method("POST"))
                .and(path("/Sessions/Playing/Stopped"))
                .respond_with(ResponseTemplate::new(status))
                .expect(times),
        );
    }

    /// An `item.json` written before episodes kept their series still loads.
    #[test]
    fn a_download_from_before_series_metadata_still_loads() {
        let _dir = DownloadsDir::new("downloads-no-series");
        finished_download(item_json(ITEM));
        let local = find_local(ACCOUNT, ITEM).expect("the finished download");
        assert!(local.series.is_none());
    }

    #[test]
    fn find_local_only_sees_a_finished_file() {
        let _dir = DownloadsDir::new("downloads-find");
        std::fs::create_dir_all(dir(ITEM)).expect("the item's folder");
        write_json(
            &dir(ITEM).join(ITEM_FILE),
            &serde_json::from_value::<LocalItem>(json!({
                "item": item_json(ITEM),
                "source": {"Id": "source", "Container": "mkv", "MediaStreams": []},
                "file": "media.mkv",
                "size": 5,
                "verified_size": 5,
            }))
            .expect("a local item"),
        )
        .expect("item.json");
        assert!(find_local(ACCOUNT, ITEM).is_none());
        std::fs::write(dir(ITEM).join("media.mkv.part"), b"hel").expect("a partial file");
        assert!(find_local(ACCOUNT, ITEM).is_none());
        std::fs::rename(dir(ITEM).join("media.mkv.part"), dir(ITEM).join("media.mkv")).expect("rename");
        assert!(
            find_local(ACCOUNT, ITEM).is_none(),
            "a file shorter than the recorded size isn't the download"
        );
        std::fs::write(dir(ITEM).join("media.mkv"), b"").expect("an empty file");
        assert!(find_local(ACCOUNT, ITEM).is_none());
        std::fs::write(dir(ITEM).join("media.mkv"), b"hello").expect("the whole file");
        assert!(find_local(ACCOUNT, ITEM).is_some());
    }

    /// Two snapshots of the queue written out of turn leave the newer one on disk, whichever
    /// reaches the file last.
    #[test]
    fn an_older_queue_snapshot_never_replaces_a_newer_one() {
        let _dir = DownloadsDir::new("downloads-index-order");
        let path = account_dir(ACCOUNT).join(INDEX_FILE);
        let snapshot = |ids: &[&str]| Index {
            entries: ids
                .iter()
                .map(|id| IndexEntry {
                    item: item(id),
                    state: SavedState::Queued,
                    media_source_id: None,
                })
                .collect(),
        };
        let writes = IndexWrites::default();
        write_index(&writes, 2, &path, &snapshot(&[ITEM, OTHERS[0]]));
        write_index(&writes, 1, &path, &snapshot(&[ITEM]));
        let index: Index = read_json(&path).expect("index.json");
        assert_eq!(index.entries.len(), 2, "the later snapshot stays");
        write_index(&writes, 3, &path, &snapshot(&[]));
        let index: Index = read_json(&path).expect("index.json");
        assert!(index.entries.is_empty(), "a newer one still goes through");
    }

    #[test]
    fn the_session_snapshot_round_trips() {
        let _dir = DownloadsDir::new("downloads-session");
        let auth: jellyfin::models::AuthenticationResult =
            serde_json::from_str(include_str!("../../../jellyfin/tests/fixtures/12.2/authenticate.json"))
                .expect("authenticate.json");
        let info: jellyfin::models::PublicSystemInfo =
            serde_json::from_str(include_str!("../../../jellyfin/tests/fixtures/12.2/public_info.json"))
                .expect("public_info.json");
        assert_eq!(saved_session(ACCOUNT), None, "nothing saved yet");
        save_session(
            ACCOUNT,
            &SavedSession {
                user: auth.user.clone(),
                server: info.clone(),
            },
        );
        let saved = saved_session(ACCOUNT).expect("the saved session");
        assert_eq!(
            saved,
            SavedSession {
                user: auth.user.clone(),
                server: info.clone(),
            }
        );
        assert_eq!(saved.user.name, "dev");
        assert!(saved.user.configuration.is_some());
        assert!(account_dir(ACCOUNT).join(SESSION_FILE).is_file());
    }

    #[test]
    fn only_an_account_with_a_finished_download_has_downloads() {
        let _dir = DownloadsDir::new("downloads-have");
        assert!(!has_downloads(ACCOUNT));
        std::fs::create_dir_all(dir(ITEM)).expect("the item's folder");
        write_json(
            &dir(ITEM).join(ITEM_FILE),
            &serde_json::from_value::<LocalItem>(json!({
                "item": item_json(ITEM),
                "source": {"Id": "source", "Container": "mkv", "MediaStreams": []},
                "file": "media.mkv",
                "size": 5,
            }))
            .expect("a local item"),
        )
        .expect("item.json");
        assert!(!has_downloads(ACCOUNT), "`item.json` alone isn't a download");
        std::fs::write(dir(ITEM).join("media.mkv"), b"hello").expect("the media file");
        assert!(has_downloads(ACCOUNT));
    }

    /// An item played to the end counts as watched even when the server never said how long it
    /// is.
    #[test]
    fn an_item_played_to_the_end_is_watched() {
        let _dir = DownloadsDir::new("downloads-finished");
        finished_download(item_json(ITEM));
        let now = jellyfin::time::parse_utc("2026-10-14T19:00:00.000000Z").expect("a played-at time");
        record_progress(ACCOUNT, ITEM, Ticks(1), true, now);
        let saved: LocalItem = read_json(&dir(ITEM).join(ITEM_FILE)).expect("item.json");
        let data = saved.item.user_data.expect("the watch state");
        assert!(data.played);
        assert_eq!(data.playback_position_ticks, Ticks::ZERO);
    }

    #[test]
    fn a_pending_report_goes_out_once_the_server_can_be_reached() {
        let _dir = DownloadsDir::new("downloads-pending-sent");
        let server = start();
        serve_user_data(&server, None);
        serve_stop(&server, 204, 1);
        write_pending(&[pending(ITEM, "2026-10-14T19:00:00.000000Z")]);
        let api = client(&server);
        block_on(async move { flush_pending(&api, ACCOUNT).await });
        assert_eq!(read_pending(), [], "a sent report is dropped");
        let server = server.clone();
        block_on(async move { server.verify().await });
    }

    /// An item played twice offline sends only its last stop: the first one, once sent, would
    /// make the server's last played date newer than the second and have it skipped.
    #[test]
    fn only_an_items_last_pending_report_goes_out() {
        let _dir = DownloadsDir::new("downloads-pending-last");
        add_pending(ACCOUNT, pending(ITEM, "2026-10-14T19:00:00.000000Z"));
        let mut later = pending(ITEM, "2026-10-14T19:05:00.000000Z");
        later.position_ticks = Ticks(300_000_000);
        add_pending(ACCOUNT, later.clone());
        assert_eq!(read_pending(), [later.clone()], "the later stop replaces the earlier");

        // A file written before that, holding both: still only the last goes out.
        write_pending(&[pending(ITEM, "2026-10-14T19:00:00.000000Z"), later]);
        let server = start();
        serve_user_data(&server, None);
        mount(
            &server,
            Mock::given(method("POST"))
                .and(path("/Sessions/Playing/Stopped"))
                .and(wiremock::matchers::body_partial_json(
                    json!({"PositionTicks": 300_000_000}),
                ))
                .respond_with(ResponseTemplate::new(204))
                .expect(1),
        );
        let api = client(&server);
        block_on(async move { flush_pending(&api, ACCOUNT).await });
        assert_eq!(read_pending(), []);
        let server = server.clone();
        block_on(async move { server.verify().await });
    }

    /// Watched again since (on another device, say): that watch wins over the report from here.
    #[test]
    fn a_pending_report_is_skipped_when_the_item_was_watched_since() {
        let _dir = DownloadsDir::new("downloads-pending-skip");
        let server = start();
        serve_user_data(&server, Some("2026-10-15T19:00:00.000000Z"));
        serve_stop(&server, 204, 0);
        write_pending(&[pending(ITEM, "2026-10-14T19:00:00.000000Z")]);
        let api = client(&server);
        block_on(async move { flush_pending(&api, ACCOUNT).await });
        assert_eq!(read_pending(), [], "a skipped report is dropped too");
        let server = server.clone();
        block_on(async move { server.verify().await });
    }

    #[test]
    fn a_pending_report_the_server_refuses_is_kept() {
        let _dir = DownloadsDir::new("downloads-pending-kept");
        let server = start();
        serve_user_data(&server, None);
        serve_stop(&server, 500, 1);
        let report = pending(ITEM, "2026-10-14T19:00:00.000000Z");
        write_pending(std::slice::from_ref(&report));
        let api = client(&server);
        block_on(async move { flush_pending(&api, ACCOUNT).await });
        assert_eq!(read_pending(), [report], "it waits for the next sign-in");
        let server = server.clone();
        block_on(async move { server.verify().await });
    }

    /// A report whose item the server no longer has can never be sent: it's dropped rather than
    /// retried forever.
    #[test]
    fn a_pending_report_for_an_item_the_server_forgot_is_dropped() {
        let _dir = DownloadsDir::new("downloads-pending-gone");
        let server = start();
        mount(
            &server,
            Mock::given(method("GET"))
                .and(path(format!("/Items/{ITEM}")))
                .respond_with(ResponseTemplate::new(404)),
        );
        serve_stop(&server, 204, 0);
        write_pending(&[pending(ITEM, "2026-10-14T19:00:00.000000Z")]);
        let api = client(&server);
        block_on(async move { flush_pending(&api, ACCOUNT).await });
        assert_eq!(read_pending(), []);
        let server = server.clone();
        block_on(async move { server.verify().await });
    }

    /// A report added while a flush has its requests out is kept: the flush takes out what it
    /// sent, not what it read.
    #[test]
    fn a_report_added_during_a_flush_survives_it() {
        let _dir = DownloadsDir::new("downloads-pending-race");
        let server = start();
        serve_user_data(&server, None);
        mount(
            &server,
            Mock::given(method("POST"))
                .and(path("/Sessions/Playing/Stopped"))
                .respond_with(ResponseTemplate::new(204).set_delay(Duration::from_millis(600)))
                .expect(1),
        );
        write_pending(&[pending(ITEM, "2026-10-14T19:00:00.000000Z")]);
        let (finished, flushed) = std::sync::mpsc::channel();
        let api = client(&server);
        crate::runtime::detach(async move {
            flush_pending(&api, ACCOUNT).await;
            let _ = finished.send(());
        });
        // Once the stop report is on its way, the flush has read the file.
        let start = Instant::now();
        loop {
            let asked = server.clone();
            let requests = block_on(async move { asked.received_requests().await.expect("recorded") });
            if requests.iter().any(|request| request.method.as_str() == "POST") {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "the flush sent nothing");
            std::thread::sleep(Duration::from_millis(10));
        }
        let later = pending(OTHERS[0], "2026-10-14T19:30:00.000000Z");
        add_pending(ACCOUNT, later.clone());
        flushed.recv_timeout(Duration::from_secs(10)).expect("the flush ended");
        assert_eq!(read_pending(), [later], "the sent one is gone and the new one waits");
    }
}
