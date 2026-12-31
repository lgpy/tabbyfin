//! The download store's on-disk shape, shared by every shell: the persisted types, the file
//! names and folder paths, and the JSON read/write they go through.
//!
//! Directory convention: the plain functions (`account_dir`, `item_dir`) resolve the platform
//! downloads directory through `config::downloads_dir()` (the `TABBYFIN_DOWNLOADS_DIR` /
//! `TABBYFIN_CONFIG_DIR` overrides); their `_in` variants take that base directory explicitly as
//! the first parameter and do the same joining onto it. Headless harnesses and future shells
//! should use the `_in` variants; the plain ones delegate to them with the resolved directory.
//!
//! The higher-level persistence built on this shape — the queue snapshot, the offline session,
//! the watch-state and pending-report files, and finding finished downloads — is the sibling
//! `persist` module. Transfers, the `.part` resume loop, the workers that run them, and the
//! queue's in-memory state stay at the shell edge. What lands on disk is defined here, so
//! changing it requires persisted-data compatibility evidence.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use jellyfin::models::{BaseItemDto, MediaSegmentDto, MediaSourceInfo};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::safe_name;
use crate::config;

/// `index.json`: the queue, in the order it was asked for.
pub const INDEX_FILE: &str = "index.json";
/// `item.json`: the item as it was downloaded, and what plays it.
pub const ITEM_FILE: &str = "item.json";
/// `session.json`: who was signed in, for a launch the server can't answer.
pub const SESSION_FILE: &str = "session.json";
/// `pending.json`: stop reports the server hasn't heard yet.
pub const PENDING_FILE: &str = "pending.json";

/// `item.json`: everything offline playback needs. Written before the media starts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalItem {
    /// The item, fetched with its chapters and media sources.
    pub item: BaseItemDto,
    /// An episode's parent series, with its genres, tags and original language: offline
    /// classification can't ask the server for them. Absent in an `item.json` from before.
    #[serde(default)]
    pub series: Option<BaseItemDto>,
    /// The version downloaded, from `PlaybackInfo` at the time: its stream list and defaults are
    /// what the player's track mapping follows.
    pub source: MediaSourceInfo,
    #[serde(default)]
    pub subtitles: Vec<LocalSubtitle>,
    #[serde(default)]
    pub segments: Vec<MediaSegmentDto>,
    /// File names in the item's folder, when the images were fetched.
    #[serde(default)]
    pub primary_image: Option<String>,
    #[serde(default)]
    pub backdrop_image: Option<String>,
    /// The media file's name, `media.<container>`.
    pub file: String,
    /// Its size in bytes, as `PlaybackInfo` gave it while the transfer ran, and the length that
    /// arrived once it finished; `0` when the server didn't say. Only a hint until the file is
    /// finished: the server's figure can differ from the bytes it serves.
    pub size: u64,
    /// The length of the finished media file as this transfer counted it, written before the file
    /// takes its name. A file of any other length is damaged. Absent in an `item.json` from before:
    /// those downloads were accepted when the bytes matched `Content-Length`, whatever `size`
    /// says, so the only check they can pass is that the file is there and isn't empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalSubtitle {
    /// The Jellyfin stream index, as `MediaStream::index`.
    pub index: i32,
    pub file: String,
}

impl LocalItem {
    /// The poster's path in the item's folder, when one was saved.
    pub fn poster(&self, dir: &Path) -> Option<PathBuf> {
        self.primary_image.as_ref().map(|file| dir.join(file))
    }
}

/// `index.json`: the queue and each item's persisted state. Done downloads are found on disk
/// instead, so they aren't in it.
#[derive(Default, Serialize, Deserialize)]
pub struct Index {
    #[serde(default)]
    pub entries: Vec<IndexEntry>,
}

#[derive(Serialize, Deserialize)]
pub struct IndexEntry {
    pub item: BaseItemDto,
    #[serde(default)]
    pub state: SavedState,
    /// The version it downloads, when a page picked one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_source_id: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum SavedState {
    #[default]
    Queued,
    Paused,
    Failed {
        message: String,
    },
}

/// The account's folder under an explicit downloads base `base`: the key is
/// `<server id>/<user id>`, and anything else a file name can't take becomes `_`.
pub fn account_dir_in(base: &Path, account_key: &str) -> PathBuf {
    base.join(safe_name(account_key))
}

/// The account's folder in the platform downloads directory ([`config::downloads_dir`]); see
/// [`account_dir_in`] for the explicit-base variant this delegates to.
pub fn account_dir(account_key: &str) -> PathBuf {
    account_dir_in(&config::downloads_dir(), account_key)
}

/// The item's folder under an explicit downloads base `base`: the account's folder there, then
/// the sanitized item id.
pub fn item_dir_in(base: &Path, account_key: &str, item_id: &str) -> PathBuf {
    account_dir_in(base, account_key).join(safe_name(item_id))
}

/// The item's folder in the platform downloads directory; see [`item_dir_in`] for the
/// explicit-base variant this delegates to.
pub fn item_dir(account_key: &str, item_id: &str) -> PathBuf {
    item_dir_in(&config::downloads_dir(), account_key, item_id)
}

/// A JSON file, `None` (with a warning) when it's missing or unreadable: a broken download
/// folder shouldn't take the queue down with it.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = match std::fs::read(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!("couldn't read {}: {err}", path.display());
            return None;
        }
    };
    serde_json::from_slice(&text)
        .inspect_err(|err| tracing::warn!("ignoring unreadable {}: {err}", path.display()))
        .ok()
}

/// Writes a JSON file aside and renames it over the old one, so a crash mid-write can't leave
/// half a file the next launch can't read (as `config.save` does). The data is synced before the
/// rename (and the folder after it, on Unix): after a power loss the rename could otherwise
/// survive without the data, leaving an empty file. That waits for the disk, so the callers that
/// matter run off the UI thread and the runtime's workers (`item.json`, `pending.json`).
///
/// The temp file's name is unique to the write, so two writers of one file can't trip over each
/// other's.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let text = serde_json::to_vec_pretty(value)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(format!(
        "{name}.{}-{}.tmp",
        std::process::id(),
        WRITES.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written?;
    sync_dir(dir);
    Ok(())
}

/// Syncs a folder, so a rename in it survives a power loss. Unix only (Windows has no way to
/// open a folder for it); best effort, since the rename has happened either way.
pub fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(dir) = std::fs::File::open(dir) {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[cfg(test)]
mod tests {
    use jellyfin::Ticks;

    use super::{PENDING_FILE, account_dir, read_json, write_json};
    use crate::downloads::test_support::DownloadsDir;
    use crate::downloads::{PendingReport, safe_name};

    const ACCOUNT: &str = "server/user";

    #[test]
    fn account_keys_become_one_folder_name() {
        let _dir = DownloadsDir::new("downloads-names");
        assert_eq!(account_dir(ACCOUNT), crate::config::downloads_dir().join("server_user"));
        assert_eq!(safe_name("../../etc"), "______etc");
    }

    fn pending(item_id: &str, played_at: &str) -> PendingReport {
        PendingReport {
            item_id: item_id.to_owned(),
            media_source_id: "source".to_owned(),
            position_ticks: Ticks(200_000_000),
            played_at: played_at.to_owned(),
        }
    }

    fn read_pending() -> Vec<PendingReport> {
        read_json(&account_dir(ACCOUNT).join(PENDING_FILE)).unwrap_or_default()
    }

    /// Writers of one JSON file each have a temp file of their own, so neither's rename finds
    /// the other's gone, and no temp file is left behind.
    #[test]
    fn concurrent_writes_of_one_json_file_dont_collide() {
        let _dir = DownloadsDir::new("downloads-write-race");
        let path = account_dir(ACCOUNT).join(PENDING_FILE);
        let writers: Vec<_> = (0..6)
            .map(|writer| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for round in 0..30 {
                        let report = pending(&format!("{writer}-{round}"), "2026-10-14T19:00:00.000000Z");
                        write_json(&path, &vec![report]).expect("a write that doesn't collide");
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().expect("a writer");
        }
        assert_eq!(read_pending().len(), 1, "one writer's whole file");
        let left: Vec<_> = std::fs::read_dir(account_dir(ACCOUNT))
            .expect("the account's folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(left, [std::ffi::OsString::from(PENDING_FILE)]);
    }
}
