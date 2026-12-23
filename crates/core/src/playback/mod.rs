//! Playback choices shared by the shells and engine adapters.

mod ab_loop;
mod adjustments;
mod aspect;
mod event_queue;
mod finish;
mod negotiate;
mod open;
mod options;
mod picture;
mod port;
mod prompts;
mod reconnect;
mod reporting;
mod seek;
mod session_book;
mod sleep;
mod spec;
mod step_quiet;
mod stream;
mod subscription;
mod subtitles;
mod terminal;

pub use ab_loop::AbLoop;
pub use adjustments::{AdjustmentStep, Adjustments};
pub use aspect::Aspect;
pub use event_queue::PlaybackEventQueue;
pub use finish::{FinishedDisposition, finished_disposition};
pub use negotiate::negotiate_tracks;
pub use open::{OpenGate, OpenResource, cancel_open_before_player, open_resource};
pub use options::PlayOptions;
pub use picture::Picture;
pub use port::{
    PlayCommand, PlaybackEnd, PlaybackEvent, PlaybackFuture, PlaybackSession, VolumeEvent, VolumeOrigin, VolumeOwner,
    extrapolate_position, initial_player_volume, step_volume, volume_level,
};
pub use prompts::{autoplay_allowed, resume_prompt, up_next_from, up_next_visible};
pub use reconnect::{
    LostDisposition, ReconnectTracks, SessionEndFacts, SessionOutcome, classify_session_end, is_early_end,
    lost_disposition, reconnect_delay, reconnect_options, settle_session_outcome,
};
pub use reporting::{Outgoing, Reporting, SessionFinalReport, VOLUME_REPORT_AFTER};
pub use seek::{DEFAULT_SEEK_STEP, SEEK_STEPS, seek_step_or_default};
pub use session_book::{FencedSender, Retirement, SessionBook, start_claim};
pub use sleep::{SleepTimer, drop_end_timer, hold_after_end};
pub use spec::{LanguageTracks, NegotiatedStream, PlayOffer, PlaySpec, playback_source, query_param};
pub use step_quiet::StepQuiet;
pub use stream::{DeliveryMethod, LanguageOverrides, StreamInfo, deinterlaces_by_default};
pub use subscription::FencedSubscription;
pub use subtitles::{SubtitleChoice, subtitle_index};
pub use terminal::{TerminalDisposition, TerminalKind, terminal_disposition};

/// Which player engine plays. Adapters interpret this choice; the core does not implement either
/// engine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    Mpv,
    /// Media3's ExoPlayer, on Android (docs/android.md, *Decision*); mpv elsewhere.
    Media3,
}
