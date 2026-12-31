//! Semantic options for starting or restarting playback.
//!
//! Time is a `Duration` inside core. Jellyfin `Ticks` are converted at the client, casting, and
//! SyncPlay edges; engine adapters translate these choices rather than receiving raw mpv commands.

use std::time::Duration;

use super::{LanguageOverrides, Picture, SubtitleChoice};

/// What to play. Stream indexes are Jellyfin's `MediaStream.Index`; `None` leaves the choice
/// to the engine (and the user's engine config).
#[derive(Debug, Clone, Default)]
pub struct PlayOptions {
    /// The item's resume point or another explicit start position.
    pub start: Option<Duration>,
    pub media_source_id: Option<String>,
    pub audio_stream_index: Option<i32>,
    pub subtitle: SubtitleChoice,
    /// Automatic overrides carried to a continuation of this item.
    pub language_overrides: LanguageOverrides,
    /// Load paused (SyncPlay starts playback with a scheduled command).
    pub start_paused: bool,
    /// The SyncPlay queue entry this plays, when the group controls playback.
    pub group_item: Option<String>,
    /// `start` is the item's resume point, taken without asking (next episode, autoplay), so
    /// the player offers to start over.
    pub resumed: bool,
    /// The picture choices of the playback this restarts (the same item again, in another
    /// version or with other tracks, or after a lost stream); `None` starts as a new item does.
    pub picture: Option<Picture>,
    /// This continues the playthrough that's running (a lost stream, another version or track,
    /// the GPU fallback) rather than starting the item over (played again, repeat), so what
    /// belongs to the playthrough (the segments skipped, an end-of-item sleep timer) stays.
    pub continues: bool,
    /// The device failed to decode the file, so the server converts it rather than sending it
    /// as it is.
    pub convert: bool,
}
