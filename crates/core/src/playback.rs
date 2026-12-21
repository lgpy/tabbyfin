//! Playback choices shared by the shells and engine adapters.

/// Which player engine plays. Adapters interpret this choice; the core does not implement either
/// engine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    Mpv,
    /// Media3's ExoPlayer, on Android (docs/android.md, *Decision*); mpv elsewhere.
    Media3,
}
