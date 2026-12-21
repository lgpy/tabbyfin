//! Semantic playback commands and events shared by core and engine adapters.
//!
//! This is the session-level part of Shape C. Engine opening, video-surface wiring, proxy
//! ownership, and the core session controller are separate seams; none is implied by these types.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::CoreError;

/// A boxed, sendable engine operation. Boxing keeps the trait object-safe without an async-trait
/// dependency; adapters clone their engine handle before constructing the future.
pub type PlaybackFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Transport commands in engine-independent units. Track, picture, and queue commands join their
/// own vertical slices rather than making this initial interface a second `UiCommand`.
#[derive(Debug, Clone, PartialEq)]
pub enum PlayCommand {
    /// Cycle pause in the engine. A future controller may resolve this against fenced state;
    /// current shells retain the engine's toggle semantics.
    TogglePause,
    SetPaused(bool),
    /// Relative seconds, applied by the engine to its current position. A group controller that
    /// needs an absolute target converts from its last reported position, not an extrapolated one.
    SeekBy(f64),
    SeekTo(Duration),
    /// Playback rate; 1.0 is normal speed.
    SetSpeed(f64),
    /// Percent. Player-owned engines clamp to `MAX_VOLUME` (150); system-owned volume is written
    /// by the platform adapter, never sent to the engine.
    SetVolume(f64),
    SetMuted(bool),
    /// Cycle mute in the engine, with the same current-toggle semantics as `TogglePause`.
    ToggleMute,
    /// Signals quit. The caller keeps draining events through `Exited` so the final position and
    /// stop report are not lost; this command does not itself mark the session ended.
    Stop,
}

/// Who owns the audible volume. This is platform policy, not an engine-property name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeOwner {
    Player,
    SystemStream,
}

/// Where a volume observation came from. Keeping the origin in the event makes follow-only system
/// changes distinguishable from requests that may write the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeOrigin {
    Engine,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VolumeEvent {
    /// Percent; 100 is unchanged. Reports separately clamp to 0..=100.
    pub percent: f64,
    pub origin: VolumeOrigin,
}

/// How the engine's file ended. `Exited` is a separate event and remains the drain terminator.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaybackEnd {
    Finished,
    Stopped,
    Quit,
    /// The stream was lost after starting. The position is a `Duration` inside core; Jellyfin
    /// `Ticks` are converted at the client edge. Engine detail stays out of `CoreError.args`.
    Lost {
        position: Duration,
        error: CoreError,
        crashed: bool,
    },
}

/// Lifecycle and transport observations crossing the semantic session seam. Video frames and
/// decoded cue images never appear here; cue rendering stays on an engine-to-shell side path.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaybackEvent {
    FileLoaded,
    Position(Duration),
    Duration(Duration),
    Paused(bool),
    Volume(VolumeEvent),
    Muted(bool),
    Seeked,
    Restarted,
    EndFile(PlaybackEnd),
    /// Always the last engine event. Stop/replacement cleanup drains through this event.
    Exited,
}

/// One semantic session command sink. A later core controller may own this trait object and expose
/// request IDs/subscriptions; those lifecycle and fencing seams are deliberately not part of this
/// slice. Command futures do not depend on a UI frame or event subscriber.
pub trait PlaybackSession: Send + Sync {
    fn command(&self, command: PlayCommand) -> PlaybackFuture<Result<(), CoreError>>;
}

/// The engine property's volume when a session starts. A system-owned stream is already at its
/// audible level, so the engine stays at full; a player-owned engine gets the remembered volume
/// clamped to the configured ceiling. This does not choose the manager's audible-volume state.
pub fn initial_player_volume(owner: VolumeOwner, remembered: f64, max: f64) -> f64 {
    match owner {
        VolumeOwner::SystemStream => 100.,
        VolumeOwner::Player => remembered.clamp(0., max),
    }
}

/// Where a volume step lands, within 0 and `max`. A step up that would cross 100% stops there, so
/// boost is entered only from 100. Server reports and remote control remain within 0..=100.
pub fn step_volume(volume: f64, delta: f64, max: f64) -> f64 {
    let to = (volume + delta).clamp(0., max);
    if volume < 100. && to > 100. { 100. } else { to }
}

/// The whole-number percentage a server playback report carries.
pub fn volume_level(volume: f64) -> i32 {
    volume.clamp(0., 100.).round() as i32
}

/// Carries the last reported position forward between roughly 1 Hz engine updates. Paused and
/// loading sessions stay frozen; a negative speed never runs position backwards.
pub fn extrapolate_position(
    position: Duration,
    elapsed: Duration,
    paused: bool,
    loading: bool,
    speed: f64,
) -> Duration {
    if paused || loading {
        return position;
    }
    position + elapsed.mul_f64(speed.max(0.))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn volume_policy_preserves_boost_and_report_range() {
        assert_eq!(step_volume(98., 5., 150.), 100.);
        assert_eq!(step_volume(100., 5., 150.), 105.);
        assert_eq!(step_volume(148., 5., 150.), 150.);
        assert_eq!(step_volume(105., -5., 150.), 100.);
        assert_eq!(step_volume(2., -5., 100.), 0.);
        assert_eq!(volume_level(54.6), 55);
        assert_eq!(volume_level(125.), 100);
        assert_eq!(volume_level(-3.), 0);
    }

    #[test]
    fn initial_volume_follows_the_owner_and_player_ceiling() {
        assert_eq!(initial_player_volume(VolumeOwner::SystemStream, 35., 100.), 100.);
        assert_eq!(initial_player_volume(VolumeOwner::SystemStream, 150., 100.), 100.);
        assert_eq!(initial_player_volume(VolumeOwner::Player, 80., 100.), 80.);
        assert_eq!(initial_player_volume(VolumeOwner::Player, 130., 100.), 100.);
        assert_eq!(initial_player_volume(VolumeOwner::Player, 130., 150.), 130.);
        assert_eq!(initial_player_volume(VolumeOwner::Player, -10., 150.), 0.);
    }

    #[test]
    fn position_extrapolation_freezes_and_scales() {
        let position = Duration::from_secs(40);
        let elapsed = Duration::from_millis(500);
        assert_eq!(
            extrapolate_position(position, elapsed, false, false, 1.5),
            Duration::from_millis(40_750)
        );
        assert_eq!(extrapolate_position(position, elapsed, true, false, 1.5), position);
        assert_eq!(extrapolate_position(position, elapsed, false, true, 1.5), position);
        assert_eq!(extrapolate_position(position, elapsed, false, false, -1.), position);
    }

    struct DummySession;

    impl PlaybackSession for DummySession {
        fn command(&self, _command: PlayCommand) -> PlaybackFuture<Result<(), CoreError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn session_trait_objects_are_object_safe_and_send() {
        let session: Arc<dyn PlaybackSession> = Arc::new(DummySession);
        let task = crate::runtime::start(async move { session.command(PlayCommand::SetPaused(true)).await });
        task.await
            .expect("the runtime task joins")
            .expect("the command succeeds");
    }
}
