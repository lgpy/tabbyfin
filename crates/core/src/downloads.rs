//! Download file-naming, offline playback policy, and the on-disk store shared by playback
//! shells.
//!
//! Alongside the naming rules, core owns the store's persisted types (`LocalItem`, `Index`,
//! `SavedState` and what they need), the file names and account/item folder paths, and the
//! atomic JSON read/write (`store`), plus the higher-level persistence built on them (`persist`):
//! the queue snapshot write, the offline session file, the watch-state and pending-report
//! files, and finding a finished download on disk. The shell keeps the transfers, the `.part`
//! resume loop, the workers, the queue's in-memory state, and the discovery that re-queues a
//! damaged download. These rules define existing on-disk names and formats, so changing them
//! requires persisted-data compatibility evidence.
//!
//! Directory convention: the plain persistence functions resolve the platform downloads
//! directory through `config::downloads_dir()` (the `TABBYFIN_DOWNLOADS_DIR` /
//! `TABBYFIN_CONFIG_DIR` overrides). Each has an `_in` variant that takes that base directory
//! explicitly as its first parameter (`flush_pending_in` takes it after the `Client`) and does
//! the identical work on it; the plain function is a thin delegate passing the directory it
//! resolves today. Headless harnesses and future shells should use the `_in` variants, which
//! need no process-global state. `finished`, `media_length`, `scan_finished`, `write_index`,
//! `read_json` and `write_json` already take paths explicitly.

#[cfg(test)]
mod compat;
#[cfg(test)]
mod explicit;
mod persist;
mod store;
#[cfg(test)]
pub(crate) mod test_support;

pub use persist::{
    Finished, IndexWrites, LocalMedia, add_pending, add_pending_in, find_local, find_local_in, finished, flush_pending,
    flush_pending_in, has_downloads, has_downloads_in, media_length, record_progress, record_progress_in, save_session,
    save_session_in, saved_session, saved_session_in, scan_finished, write_index,
};
pub use store::{
    INDEX_FILE, ITEM_FILE, Index, IndexEntry, LocalItem, LocalSubtitle, PENDING_FILE, SESSION_FILE, SavedState,
    account_dir, account_dir_in, item_dir, item_dir_in, read_json, sync_dir, write_json,
};

use std::path::PathBuf;

use jellyfin::{
    Ticks,
    models::{MediaSourceInfo, MediaStream, MediaStreamType},
};
use serde::{Deserialize, Serialize};
use url::Url;

/// A single safe child folder name. No dots either: `..` would name the parent folder. A value
/// that sanitises to nothing (an empty id or account key) still names a child of the parent,
/// never the parent itself.
pub fn safe_name(value: &str) -> String {
    let name: String = value
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    if name.is_empty() { "unknown".to_owned() } else { name }
}

/// The file extension for a media source's container (`mkv`); `bin` when the server doesn't say,
/// which mpv still plays (it sniffs the content).
pub fn extension(container: Option<&str>) -> String {
    let name = container
        .unwrap_or_default()
        .split(',')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>();
    if name.is_empty() {
        "bin".to_owned()
    } else {
        name.to_ascii_lowercase()
    }
}

/// The extension in a subtitle URL, which `Client::subtitle_url` builds with the format in its
/// path (`Stream.ass`).
pub fn file_extension(url: &Url) -> String {
    url.path()
        .rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, ext)| ext)
        .filter(|ext| (1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("srt")
        .to_ascii_lowercase()
}

/// The external subtitle streams with a supplied file, in `source.media_streams` order. The shell
/// discovers existing files; this matches their Jellyfin indexes and converts absolute paths to
/// URLs, skipping embedded streams, missing files, and paths that aren't valid file URLs.
pub fn subtitle_files(source: &MediaSourceInfo, files: &[(i32, PathBuf)]) -> Vec<(MediaStream, Url)> {
    source
        .media_streams
        .iter()
        .filter(|stream| stream.kind == MediaStreamType::Subtitle && stream.is_external_file())
        .filter_map(|stream| {
            let (_, path) = files.iter().find(|(index, _)| *index == stream.index)?;
            let url = Url::from_file_path(path).ok()?;
            Some((stream.clone(), url))
        })
        .collect()
}

/// The image's format from its magic bytes, for the file name (the server sends no name).
pub fn image_extension(body: &[u8]) -> &'static str {
    match body {
        [0xFF, 0xD8, 0xFF, ..] => "jpg",
        [0x89, b'P', b'N', b'G', ..] => "png",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        _ => "img",
    }
}

/// A stop report the server didn't get, kept in the account's `pending.json` until it can.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingReport {
    pub item_id: String,
    pub media_source_id: String,
    pub position_ticks: Ticks,
    /// When the playback ended, in the server's ISO-8601 format, to tell a later watch of the
    /// item (here or on another device) apart.
    pub played_at: String,
}

/// Each item's last report, in the order those last reports occur. Older duplicates are dropped
/// so an earlier stop cannot overtake the later playback it would make the server skip.
pub fn latest_reports(reports: &[PendingReport]) -> Vec<PendingReport> {
    reports
        .iter()
        .enumerate()
        .filter(|(index, report)| !reports[index + 1..].iter().any(|later| later.item_id == report.item_id))
        .map(|(_, report)| report.clone())
        .collect()
}

/// The watch state an offline shell persists after playback stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfflineProgress {
    pub played: bool,
    /// Where the next play resumes; zero once the item counts as played.
    pub position: Ticks,
}

/// How much of an item has to have played for it to count as watched: the server's default
/// `MaxResumePct`, past which it marks the item played and clears the resume point.
const PLAYED_SHARE: f64 = 0.9;

/// The offline watch state for `position`, with the shell having chosen the item's runtime.
/// Finishing counts as played even when no runtime is known.
pub fn offline_watch_state(position: Ticks, total: Option<Ticks>, finished: bool) -> OfflineProgress {
    let played = finished || total.is_some_and(|total| position.0 as f64 >= total.0 as f64 * PLAYED_SHARE);
    OfflineProgress {
        played,
        position: if played { Ticks::ZERO } else { position },
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use jellyfin::Ticks;
    use jellyfin::models::MediaSourceInfo;
    use url::Url;

    use super::{
        OfflineProgress, PendingReport, extension, file_extension, image_extension, latest_reports,
        offline_watch_state, safe_name, subtitle_files,
    };

    fn report(item_id: &str, position: i64) -> PendingReport {
        PendingReport {
            item_id: item_id.into(),
            media_source_id: "source".into(),
            position_ticks: Ticks(position),
            played_at: "2026-10-14T19:00:00.000000Z".into(),
        }
    }

    #[test]
    fn pending_reports_keep_their_persisted_shape() {
        let report = report("item", 123);
        let encoded = serde_json::to_string(&report).expect("serialize a report");
        assert_eq!(
            encoded,
            r#"{"item_id":"item","media_source_id":"source","position_ticks":123,"played_at":"2026-10-14T19:00:00.000000Z"}"#
        );
        let decoded: PendingReport = serde_json::from_str(&encoded).expect("deserialize a report");
        assert_eq!(decoded, report);
    }

    #[test]
    fn only_each_items_last_report_is_kept_in_last_report_order() {
        let reports = vec![
            report("a", 1),
            report("b", 2),
            report("a", 3),
            report("c", 4),
            report("b", 5),
        ];
        assert_eq!(
            latest_reports(&reports),
            vec![reports[2].clone(), reports[3].clone(), reports[4].clone()]
        );
        assert!(latest_reports(&[]).is_empty());
    }

    #[test]
    fn offline_subtitles_follow_source_order_and_valid_file_urls() {
        let source: MediaSourceInfo = serde_json::from_value(serde_json::json!({
            "Id": "s",
            "MediaStreams": [
                { "Index": 1, "Type": "Subtitle", "IsExternal": true },
                { "Index": 2, "Type": "Audio" },
                { "Index": 3, "Type": "Subtitle" },
                { "Index": 4, "Type": "Subtitle", "Path": "/media/missing.srt" },
                { "Index": 5, "Type": "Subtitle", "IsExternal": false, "Path": "/media/present.srt" },
                { "Index": 6, "Type": "Subtitle", "IsExternal": true }
            ]
        }))
        .expect("a source");
        let first = std::env::temp_dir().join("first.ass");
        let fifth = std::env::temp_dir().join("fifth.srt");
        let files = vec![
            (5, fifth.clone()),
            (3, std::env::temp_dir().join("embedded.srt")),
            (1, first.clone()),
            (6, PathBuf::from("relative.srt")),
            (2, std::env::temp_dir().join("audio.srt")),
        ];

        let subtitles = subtitle_files(&source, &files);
        let indexes: Vec<i32> = subtitles.iter().map(|(stream, _)| stream.index).collect();
        assert_eq!(indexes, [1, 5]);
        assert_eq!(subtitles[0].1, Url::from_file_path(&first).expect("the first URL"));
        assert_eq!(subtitles[1].1, Url::from_file_path(&fifth).expect("the fifth URL"));
    }

    #[test]
    fn offline_watch_state_marks_the_last_tenth_and_clears_resume() {
        let total = Some(Ticks(1000));
        assert_eq!(
            offline_watch_state(Ticks(899), total, false),
            OfflineProgress {
                played: false,
                position: Ticks(899),
            }
        );
        assert_eq!(
            offline_watch_state(Ticks(900), total, false),
            OfflineProgress {
                played: true,
                position: Ticks::ZERO,
            }
        );
        assert_eq!(
            offline_watch_state(Ticks(1200), total, false),
            OfflineProgress {
                played: true,
                position: Ticks::ZERO,
            }
        );
        assert_eq!(
            offline_watch_state(Ticks(12), None, false),
            OfflineProgress {
                played: false,
                position: Ticks(12),
            }
        );
        assert_eq!(
            offline_watch_state(Ticks(12), None, true),
            OfflineProgress {
                played: true,
                position: Ticks::ZERO,
            }
        );
    }

    #[test]
    fn safe_names_stay_in_one_child_folder() {
        assert_eq!(safe_name("Ab-09"), "Ab-09");
        assert_eq!(safe_name("a b/c"), "a_b_c");
        assert_eq!(safe_name("../../etc"), "______etc");
        assert_eq!(safe_name(""), "unknown");
    }

    #[test]
    fn container_extensions_are_sanitized() {
        assert_eq!(extension(Some("MKV")), "mkv");
        assert_eq!(extension(Some("mp4,webm")), "mp4");
        assert_eq!(extension(Some("M-K_V!")), "mkv");
        assert_eq!(extension(Some("!!!")), "bin");
        assert_eq!(extension(Some(",mkv")), "bin");
        assert_eq!(extension(None), "bin");
    }

    #[test]
    fn subtitle_url_extensions_are_bounded() {
        let url = |value| Url::parse(value).expect("a valid URL");
        assert_eq!(file_extension(&url("http://localhost/Stream.ASS")), "ass");
        assert_eq!(
            file_extension(&url("http://localhost/Stream.vtt?download=.jpeg")),
            "vtt"
        );
        assert_eq!(file_extension(&url("http://localhost/Stream")), "srt");
        assert_eq!(file_extension(&url("http://localhost/Stream.abcdef")), "srt");
        assert_eq!(file_extension(&url("http://localhost/Stream.s_rt")), "srt");
        assert_eq!(file_extension(&url("http://localhost/")), "srt");
    }

    #[test]
    fn image_extensions_come_from_magic_bytes() {
        assert_eq!(image_extension(&[0xFF, 0xD8, 0xFF, 0x00]), "jpg");
        assert_eq!(image_extension(&[0x89, b'P', b'N', b'G', 0x00]), "png");
        assert_eq!(image_extension(b"RIFF\x00\x00\x00\x00WEBP"), "webp");
        assert_eq!(image_extension(b"GIF89a"), "gif");
        assert_eq!(image_extension(b"not an image"), "img");
        assert_eq!(image_extension(&[]), "img");
    }
}
