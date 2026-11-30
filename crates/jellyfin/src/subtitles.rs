//! Searching the server's subtitle providers (the Open Subtitles plugin and others) and
//! having it download a result into the library. Both need the user's *subtitle management*
//! permission ([`crate::models::UserPolicy::enable_subtitle_management`]); administrators
//! don't pass it automatically.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::client::Query;
use crate::models::RemoteSubtitleInfo;
use crate::{Client, Result};

/// A subtitle listed by the optional LAPSE plugin. Its path is an opaque server identifier.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SubtitleOption {
    pub path: Option<String>,
    pub display_name: Option<String>,
    pub language: Option<String>,
    pub format: Option<String>,
    pub needs_conversion: Option<bool>,
    pub supported: Option<bool>,
    pub text_based: Option<bool>,
    pub is_embedded: Option<bool>,
    pub codec: Option<String>,
    pub synced: Option<bool>,
}

/// What the LAPSE plugin says the signed-in account may do. Its `/Lapse/Access` endpoint needs
/// the usual authorization but answers `200` even when sync is turned off for the account, with
/// `CanEditSubtitles` false. A server without the plugin answers `404` instead.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LapseAccess {
    #[serde(default)]
    pub can_edit_subtitles: bool,
    #[serde(default)]
    pub is_administrator: bool,
}

/// LAPSE's answer to a single run. The paths and error text are server data.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SyncResult {
    pub success: bool,
    pub offset_ms: Option<i32>,
    pub slope: Option<f64>,
    pub intercept: Option<f64>,
    pub part_offsets_ms: Option<Vec<i32>>,
    pub part_starts: Option<Vec<i32>>,
    pub confidence: Option<f64>,
    pub verdict: Option<String>,
    #[serde(default)]
    pub low_confidence: bool,
    #[serde(default)]
    pub forced: bool,
    #[serde(default)]
    pub skipped: bool,
    #[serde(default)]
    pub already_in_sync: bool,
    #[serde(default)]
    pub unconfirmed: bool,
    pub input_path: Option<String>,
    pub output_path: Option<String>,
    pub error: Option<String>,
    pub engine_id: Option<String>,
}

/// What an app may do with a run. Tabbyfin applies only [`Self::Solid`] and [`Self::AlreadyInSync`];
/// everything else is told to the user and never swapped in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncOutcome {
    /// LAPSE found the subtitle already aligned: there's nothing to apply.
    AlreadyInSync,
    /// An explicit, solid, unforced verdict: the corrected file can be selected.
    Solid,
    /// A run that wrote a candidate, but whose timing LAPSE couldn't confirm. It may be worth
    /// reviewing in LAPSE's dashboard.
    Review,
    /// A run that skipped, wrote nothing, or found nothing: the original file is unchanged and
    /// no corrected file is promised.
    Unchanged,
    /// The plugin reported success without a confidence verdict (an older LAPSE build).
    NoVerdict,
    /// The run failed.
    Failed,
}

impl SyncResult {
    /// What the result is worth to the app. The rule stays conservative: a subtitle is applied
    /// only when LAPSE says it was already aligned, or gives it an explicit `solid` verdict that
    /// is neither low-confidence nor forced.
    pub fn outcome(&self) -> SyncOutcome {
        let output = self.output_path.as_deref().is_some_and(|path| !path.trim().is_empty());
        if !self.success {
            // A failed run can still leave a candidate beside the original, but it is never
            // applied. With no file, it is simply a failure rather than "already unchanged".
            return if output {
                SyncOutcome::Review
            } else {
                SyncOutcome::Failed
            };
        }
        if self.already_in_sync {
            return SyncOutcome::AlreadyInSync;
        }
        if output && !self.uncertain() && self.verdict_is("solid") {
            return SyncOutcome::Solid;
        }
        if self.uncertain() {
            return if output {
                SyncOutcome::Review
            } else {
                SyncOutcome::Unchanged
            };
        }
        if self.verdict.is_none() {
            // No verdict at all: LAPSE predates reporting one, so there's nothing to trust.
            return SyncOutcome::NoVerdict;
        }
        SyncOutcome::Failed
    }

    /// Whether LAPSE's answer says it couldn't confirm the timing, or that it acted against its
    /// own judgement (forced, low confidence, unconfirmed) or skipped.
    fn uncertain(&self) -> bool {
        self.low_confidence
            || self.forced
            || self.unconfirmed
            || self.skipped
            || self.verdict_is("unsure")
            || self.verdict_is("nothing")
    }

    fn verdict_is(&self, expected: &str) -> bool {
        self.verdict
            .as_deref()
            .is_some_and(|verdict| verdict.eq_ignore_ascii_case(expected))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct SyncRequest<'a> {
    item_id: &'a str,
    subtitle_path: &'a str,
    engine_id: &'static str,
    mode: &'static str,
    output_mode: &'static str,
}

impl Client {
    /// Whether the signed-in account may sync subtitles through the plugin. Tolerant of fields
    /// an older plugin leaves out (both then read false).
    pub async fn lapse_access(&self) -> Result<LapseAccess> {
        self.get("/Lapse/Access", &Query::new()).await
    }

    pub async fn lapse_subtitles(&self, item_id: &str) -> Result<Vec<SubtitleOption>> {
        self.get(&format!("/Lapse/Items/{item_id}/Subtitles"), &Query::new())
            .await
    }

    /// Asks LAPSE to write a sidecar, backing up any previous sidecar it replaces.
    pub async fn lapse_sync(&self, item_id: &str, subtitle_path: &str) -> Result<SyncResult> {
        let request = SyncRequest {
            item_id,
            subtitle_path,
            engine_id: "lapse",
            mode: "Auto",
            output_mode: "SidecarWithBackup",
        };
        self.post_with_timeout("/Lapse/Sync", &request, Duration::from_secs(30 * 60))
            .await
    }

    pub async fn lapse_rescan(&self, item_id: &str) -> Result<()> {
        self.post_no_content::<()>(&format!("/Lapse/Items/{item_id}/Rescan"), &Query::new(), None)
            .await
    }

    /// Subtitles the providers have for a movie or episode in one language, a three-letter
    /// ISO 639-2 code (`eng`, `por`). `perfect_match_only` keeps the ones matched by the
    /// file's hash. The list is empty when nothing is found, and also when no provider is
    /// enabled for the item's library: the server doesn't tell the two apart, and has no
    /// endpoint that lists the providers.
    ///
    /// Available since 10.8; `404` for an item that isn't a video.
    pub async fn search_subtitles(
        &self,
        item_id: &str,
        language: &str,
        perfect_match_only: bool,
    ) -> Result<Vec<RemoteSubtitleInfo>> {
        let mut q = Query::new();
        if perfect_match_only {
            q.push("isPerfectMatch", true);
        }
        self.get(
            &format!("/Items/{item_id}/RemoteSearch/Subtitles/{}", path_segment(language)),
            &q,
        )
        .await
    }

    /// Has the server download a search result (a [`RemoteSubtitleInfo::id`]) and add it to
    /// the item. The server answers `204` even when the download fails (it only logs it), and
    /// refreshes the item's metadata in the background, so the new stream shows up in the
    /// item's `MediaStreams` a moment later, not when this returns.
    pub async fn download_subtitle(&self, item_id: &str, subtitle_id: &str) -> Result<()> {
        self.post_no_content::<()>(
            &format!("/Items/{item_id}/RemoteSearch/Subtitles/{}", path_segment(subtitle_id)),
            &Query::new(),
            None,
        )
        .await
    }
}

/// Percent-encodes a value for one path segment: provider ids can hold `/`, `+` and `=`.
fn path_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{SyncOutcome, SyncResult, path_segment};

    fn solid() -> SyncResult {
        SyncResult {
            success: true,
            verdict: Some("solid".into()),
            output_path: Some("/media/movie.eng.srt".into()),
            ..Default::default()
        }
    }

    #[test]
    fn lapse_applies_only_solid_or_already_aligned_results() {
        let mut result = solid();
        assert_eq!(result.outcome(), SyncOutcome::Solid);
        result.verdict = Some("Solid".into());
        assert_eq!(result.outcome(), SyncOutcome::Solid, "verdicts are case-insensitive");
        result.verdict = Some("solid".into());
        result.forced = true;
        assert_eq!(result.outcome(), SyncOutcome::Review);
        result.forced = false;
        result.low_confidence = true;
        assert_eq!(result.outcome(), SyncOutcome::Review);
        result.low_confidence = false;
        result.unconfirmed = true;
        assert_eq!(result.outcome(), SyncOutcome::Review);
        result.unconfirmed = false;
        result.already_in_sync = true;
        result.verdict = None;
        assert_eq!(result.outcome(), SyncOutcome::AlreadyInSync);
    }

    #[test]
    fn uncertain_runs_are_reviewed_only_when_a_file_was_written() {
        for verdict in ["unsure", "nothing"] {
            let mut result = solid();
            result.verdict = Some(verdict.into());
            assert_eq!(result.outcome(), SyncOutcome::Review, "{verdict}");
            result.output_path = None;
            assert_eq!(result.outcome(), SyncOutcome::Unchanged, "{verdict}");
            result.output_path = Some("  ".into());
            assert_eq!(result.outcome(), SyncOutcome::Unchanged, "{verdict}");
            result.success = false;
            result.output_path = Some("/media/movie.eng.srt".into());
            assert_eq!(result.outcome(), SyncOutcome::Review, "{verdict}");
        }
        let mut skipped = solid();
        skipped.skipped = true;
        skipped.output_path = None;
        assert_eq!(skipped.outcome(), SyncOutcome::Unchanged);
        let mut failed = solid();
        failed.success = false;
        failed.forced = true;
        failed.output_path = None;
        assert_eq!(
            failed.outcome(),
            SyncOutcome::Failed,
            "a failed forced run wrote nothing"
        );
    }

    #[test]
    fn a_missing_verdict_is_not_applied_and_a_failure_stays_a_failure() {
        let mut result = solid();
        result.verdict = None;
        assert_eq!(result.outcome(), SyncOutcome::NoVerdict);
        // A solid verdict with no file to apply is a failure, not a review.
        result.verdict = Some("solid".into());
        result.output_path = None;
        assert_eq!(result.outcome(), SyncOutcome::Failed);
        result.success = false;
        result.error = Some("/media/movie.eng.srt: boom".into());
        result.output_path = None;
        assert_eq!(result.outcome(), SyncOutcome::Failed);
        result.already_in_sync = true;
        assert_eq!(
            result.outcome(),
            SyncOutcome::Failed,
            "a failed run is not already in sync"
        );
        result.output_path = Some("/media/movie.eng.srt".into());
        assert_eq!(
            result.outcome(),
            SyncOutcome::Review,
            "a failed run may leave a candidate"
        );
    }

    #[test]
    fn path_segments_are_encoded() {
        assert_eq!(path_segment("eng"), "eng");
        assert_eq!(path_segment("os_a/b+c=="), "os_a%2Fb%2Bc%3D%3D");
        assert_eq!(path_segment("é"), "%C3%A9");
    }
}
