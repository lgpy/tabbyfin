//! Adapter from the core's semantic playback session to the existing player backends.
//!
//! Video output and cue rendering stay on the engine-to-shell path. This module translates only
//! commands and metadata events; it never puts raw engine strings into the core error contract.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tabbyfin_core::playback::{
    PlayCommand, PlaybackEnd, PlaybackEvent, PlaybackFuture, PlaybackSession, VolumeEvent, VolumeOrigin, VolumeOwner,
};
use tabbyfin_core::{CoreError, MAX_VOLUME};

use crate::{EndReason, Error, Player, PlayerEvent};

/// A cloneable semantic handle around an existing `Player`. Clones share the last reported
/// position used to classify a lost stream.
#[derive(Clone)]
pub struct PlayerSession {
    player: Arc<Player>,
    volume_owner: VolumeOwner,
    position: PositionTracker,
}

impl PlayerSession {
    pub fn new(player: Player, volume_owner: VolumeOwner) -> Self {
        Self {
            player: Arc::new(player),
            volume_owner,
            position: PositionTracker::default(),
        }
    }

    /// Engine-side access for video output and engine-specific properties. This is deliberately
    /// not part of the core `PlaybackSession` interface.
    pub fn player(&self) -> &Player {
        &self.player
    }

    /// Converts an engine event without consuming it, so cue images can continue directly to
    /// their shell renderer. Cue events return `None`: they are not core metadata events. Player
    /// volume events are also ignored under system ownership; only the shell's stream observations
    /// describe audible volume there.
    pub fn translate_event(&self, event: &PlayerEvent) -> Option<PlaybackEvent> {
        self.position.translate(event, self.volume_owner)
    }

    /// Converts a shell system-stream observation into a follow-only semantic event. Player-owned
    /// sessions return `None`; system-owned events carry their origin so a controller must not
    /// write them back to the stream.
    pub fn system_volume_event(&self, percent: f64) -> Option<PlaybackEvent> {
        system_volume_event_for(self.volume_owner, percent)
    }

    /// Classifies a player-host crash at the last reported position.
    pub fn host_crashed(&self, error: &Error) -> PlaybackEvent {
        self.position.host_crashed(error)
    }
}

impl PlaybackSession for PlayerSession {
    fn command(&self, command: PlayCommand) -> PlaybackFuture<Result<(), CoreError>> {
        if let Err(error) = ensure_volume_owner(self.volume_owner, &command) {
            return Box::pin(async move { Err(error) });
        }
        let player = self.player.clone();
        Box::pin(async move {
            let result = match translate_command(command) {
                EngineCommand::Property(name, value) => player.set_property(name, value).await,
                EngineCommand::Command(value) => player.command(value).await,
                EngineCommand::Quit => player.quit().await,
            };
            result.map_err(|error| {
                // Detail remains in the engine-side log, never in CoreError.args.
                tracing::warn!(%error, "semantic player command failed");
                semantic_error(&error)
            })
        })
    }
}

#[derive(Clone, Default)]
struct PositionTracker {
    position: Arc<Mutex<Duration>>,
}

impl PositionTracker {
    fn get(&self) -> Duration {
        *self.position.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn translate(&self, event: &PlayerEvent, owner: VolumeOwner) -> Option<PlaybackEvent> {
        if let PlayerEvent::Position(position) = event {
            *self.position.lock().unwrap_or_else(|error| error.into_inner()) = *position;
        }
        translate_event_at(event, self.get(), owner)
    }

    fn host_crashed(&self, error: &Error) -> PlaybackEvent {
        PlaybackEvent::EndFile(PlaybackEnd::Lost {
            position: self.get(),
            error: semantic_error(error),
            crashed: true,
        })
    }
}

#[derive(Debug, PartialEq)]
enum EngineCommand {
    Property(&'static str, Value),
    Command(Value),
    Quit,
}

fn translate_command(command: PlayCommand) -> EngineCommand {
    match command {
        PlayCommand::TogglePause => EngineCommand::Command(json!(["cycle", "pause"])),
        PlayCommand::SetPaused(paused) => EngineCommand::Property("pause", json!(paused)),
        PlayCommand::SeekBy(seconds) => EngineCommand::Command(json!(["seek", seconds, "relative"])),
        PlayCommand::SeekTo(position) => EngineCommand::Command(json!(["seek", position.as_secs_f64(), "absolute"])),
        PlayCommand::SetSpeed(speed) => EngineCommand::Property("speed", json!(speed)),
        PlayCommand::SetVolume(volume) => EngineCommand::Property("volume", json!(volume.clamp(0., MAX_VOLUME))),
        PlayCommand::SetMuted(muted) => EngineCommand::Property("mute", json!(muted)),
        PlayCommand::ToggleMute => EngineCommand::Command(json!(["cycle", "mute"])),
        PlayCommand::Stop => EngineCommand::Quit,
    }
}

fn ensure_volume_owner(owner: VolumeOwner, command: &PlayCommand) -> Result<(), CoreError> {
    if owner == VolumeOwner::SystemStream && matches!(command, PlayCommand::SetVolume(_)) {
        return Err(CoreError::new("volume-platform", "shell-error-broken"));
    }
    Ok(())
}

fn system_volume_event_for(owner: VolumeOwner, percent: f64) -> Option<PlaybackEvent> {
    (owner == VolumeOwner::SystemStream).then_some(PlaybackEvent::Volume(VolumeEvent {
        percent,
        origin: VolumeOrigin::System,
    }))
}

fn translate_event_at(event: &PlayerEvent, position: Duration, owner: VolumeOwner) -> Option<PlaybackEvent> {
    match event {
        PlayerEvent::FileLoaded => Some(PlaybackEvent::FileLoaded),
        PlayerEvent::Position(position) => Some(PlaybackEvent::Position(*position)),
        PlayerEvent::Duration(duration) => Some(PlaybackEvent::Duration(*duration)),
        PlayerEvent::Paused(paused) => Some(PlaybackEvent::Paused(*paused)),
        PlayerEvent::Volume(_) if owner == VolumeOwner::SystemStream => None,
        PlayerEvent::Volume(percent) => Some(PlaybackEvent::Volume(VolumeEvent {
            percent: *percent,
            origin: VolumeOrigin::Engine,
        })),
        PlayerEvent::Muted(muted) => Some(PlaybackEvent::Muted(*muted)),
        PlayerEvent::Seeked => Some(PlaybackEvent::Seeked),
        PlayerEvent::Restarted => Some(PlaybackEvent::Restarted),
        PlayerEvent::EndFile(reason) => Some(PlaybackEvent::EndFile(match reason {
            EndReason::Eof => PlaybackEnd::Finished,
            EndReason::Stopped => PlaybackEnd::Stopped,
            EndReason::Quit => PlaybackEnd::Quit,
            EndReason::Error(_) => PlaybackEnd::Lost {
                position,
                error: CoreError::new("engine-stream", "shell-error-broken"),
                crashed: false,
            },
        })),
        PlayerEvent::Exited => Some(PlaybackEvent::Exited),
        PlayerEvent::Cues(_) => None,
    }
}

/// Maps engine failures to stable codes without carrying command lines, URLs, paths, or other
/// raw engine detail into the shared contract.
fn semantic_error(error: &Error) -> CoreError {
    let code = match error {
        Error::Spawn(_) => "engine-spawn",
        Error::LibmpvUnavailable(_) => "engine-unavailable",
        Error::Command { .. } => "engine-command",
        Error::GpuUnavailable(_) => "engine-gpu",
        Error::Closed => "engine-closed",
        Error::Host(_) => "engine-host",
        Error::Timeout(_) => "engine-timeout",
    };
    let message_id = if matches!(error, Error::Timeout(_)) {
        "shell-error-timeout"
    } else {
        "shell-error-broken"
    };
    CoreError::new(code, message_id)
}

#[cfg(test)]
mod tests {
    use jellyfin::PlaybackReport;
    use tabbyfin_core::playback::{Outgoing, Reporting, VOLUME_REPORT_AFTER, VolumeOrigin};
    use tokio::time::Instant;

    use super::*;
    use crate::{Cue, CueImage, Cues};

    #[test]
    fn semantic_commands_translate_to_player_operations() {
        assert_eq!(
            translate_command(PlayCommand::TogglePause),
            EngineCommand::Command(json!(["cycle", "pause"]))
        );
        assert_eq!(
            translate_command(PlayCommand::SetPaused(true)),
            EngineCommand::Property("pause", json!(true))
        );
        assert_eq!(
            translate_command(PlayCommand::SeekBy(2.5)),
            EngineCommand::Command(json!(["seek", 2.5, "relative"]))
        );
        assert_eq!(
            translate_command(PlayCommand::SeekTo(Duration::from_millis(1500))),
            EngineCommand::Command(json!(["seek", 1.5, "absolute"]))
        );
        assert_eq!(
            translate_command(PlayCommand::SetSpeed(1.25)),
            EngineCommand::Property("speed", json!(1.25))
        );
        assert_eq!(
            translate_command(PlayCommand::SetVolume(180.)),
            EngineCommand::Property("volume", json!(MAX_VOLUME))
        );
        assert_eq!(
            translate_command(PlayCommand::SetMuted(true)),
            EngineCommand::Property("mute", json!(true))
        );
        assert_eq!(
            translate_command(PlayCommand::ToggleMute),
            EngineCommand::Command(json!(["cycle", "mute"]))
        );
        assert_eq!(translate_command(PlayCommand::Stop), EngineCommand::Quit);
    }

    #[test]
    fn semantic_errors_have_stable_codes_and_no_engine_detail() {
        let secret = || "secret URL, path, and token".to_owned();
        let cases = [
            (
                Error::Spawn(std::io::Error::other(secret())),
                "engine-spawn",
                "shell-error-broken",
            ),
            (
                Error::LibmpvUnavailable(secret()),
                "engine-unavailable",
                "shell-error-broken",
            ),
            (
                Error::Command {
                    command: secret(),
                    message: secret(),
                },
                "engine-command",
                "shell-error-broken",
            ),
            (Error::GpuUnavailable(secret()), "engine-gpu", "shell-error-broken"),
            (Error::Closed, "engine-closed", "shell-error-broken"),
            (Error::Host(secret()), "engine-host", "shell-error-broken"),
            (Error::Timeout(secret()), "engine-timeout", "shell-error-timeout"),
        ];
        for (error, code, message_id) in cases {
            let mapped = semantic_error(&error);
            assert_eq!(mapped.code, code);
            assert_eq!(mapped.message_id, message_id);
            assert!(mapped.args.is_empty(), "{error}");
            assert!(!mapped.to_string().contains("secret"), "{error}");
        }
    }

    #[test]
    fn system_volume_policy_separates_platform_writes_from_engine_events() {
        let error = ensure_volume_owner(VolumeOwner::SystemStream, &PlayCommand::SetVolume(50.))
            .expect_err("system volume must use the platform writer");
        assert_eq!(error.code, "volume-platform");
        assert!(error.args.is_empty());
        assert!(ensure_volume_owner(VolumeOwner::SystemStream, &PlayCommand::SetPaused(true)).is_ok());
        assert!(ensure_volume_owner(VolumeOwner::Player, &PlayCommand::SetVolume(50.)).is_ok());

        let engine_volume = PlayerEvent::Volume(65.);
        assert_eq!(
            translate_event_at(&engine_volume, Duration::ZERO, VolumeOwner::SystemStream),
            None,
            "the player stays at full while the system stream owns audible volume"
        );
        assert_eq!(
            system_volume_event_for(VolumeOwner::SystemStream, 65.),
            Some(PlaybackEvent::Volume(VolumeEvent {
                percent: 65.,
                origin: VolumeOrigin::System,
            }))
        );
        assert_eq!(system_volume_event_for(VolumeOwner::Player, 65.), None);
    }

    #[test]
    fn lifecycle_events_keep_position_origin_and_error_secrecy() {
        let tracker = PositionTracker::default();
        assert_eq!(
            tracker.translate(&PlayerEvent::Position(Duration::from_secs(42)), VolumeOwner::Player),
            Some(PlaybackEvent::Position(Duration::from_secs(42)))
        );
        assert_eq!(
            tracker.translate(&PlayerEvent::Volume(65.), VolumeOwner::Player),
            Some(PlaybackEvent::Volume(VolumeEvent {
                percent: 65.,
                origin: VolumeOrigin::Engine,
            }))
        );
        let lost = tracker.translate(
            &PlayerEvent::EndFile(EndReason::Error("secret URL and token".into())),
            VolumeOwner::Player,
        );
        let Some(PlaybackEvent::EndFile(PlaybackEnd::Lost {
            position,
            error,
            crashed,
        })) = lost
        else {
            panic!("an engine error must map to a lost stream: {lost:?}");
        };
        assert_eq!(position, Duration::from_secs(42));
        assert!(!crashed);
        assert!(error.args.is_empty());
        assert!(!error.to_string().contains("secret"));

        let crash = tracker.host_crashed(&Error::Host("secret host detail".into()));
        let PlaybackEvent::EndFile(PlaybackEnd::Lost {
            position,
            error,
            crashed,
        }) = crash
        else {
            panic!("a host crash must map to a lost stream");
        };
        assert_eq!(position, Duration::from_secs(42));
        assert!(crashed);
        assert!(error.args.is_empty());
        assert!(!error.to_string().contains("secret"));
        assert_eq!(
            tracker.translate(&PlayerEvent::Exited, VolumeOwner::Player),
            Some(PlaybackEvent::Exited)
        );
    }

    #[test]
    fn cue_images_stay_outside_core_and_the_raw_event_is_not_consumed() {
        let tracker = PositionTracker::default();
        let event = PlayerEvent::Cues(Cues {
            cues: vec![Cue::Image(CueImage {
                width: 1,
                height: 1,
                rgba: vec![0, 0, 0, 255],
                rect: [0., 0., 1., 1.],
            })],
            aspect: 1.,
        });
        assert_eq!(tracker.translate(&event, VolumeOwner::Player), None);
        assert!(matches!(event, PlayerEvent::Cues(_)));
    }

    #[test]
    fn translated_events_drive_core_reporting_and_keep_system_volume_follow_only() {
        let tracker = PositionTracker::default();
        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        let now = Instant::now();
        let loaded = tracker
            .translate(&PlayerEvent::FileLoaded, VolumeOwner::Player)
            .expect("file loaded is semantic");
        assert_eq!(reporting.on_event(&loaded, &mut report, now), Outgoing::Start);

        let position = tracker
            .translate(&PlayerEvent::Position(Duration::from_secs(42)), VolumeOwner::Player)
            .expect("position is semantic");
        assert_eq!(reporting.on_event(&position, &mut report, now), Outgoing::Nothing);
        assert_eq!(Duration::from(report.position), Duration::from_secs(42));

        let volume = tracker
            .translate(&PlayerEvent::Volume(65.), VolumeOwner::Player)
            .expect("player-owned volume is semantic");
        reporting.on_event(&volume, &mut report, now);
        assert_eq!(report.volume_level, 65);
        assert_eq!(reporting.volume_due(), Some(now + VOLUME_REPORT_AFTER));

        assert_eq!(
            tracker.translate(&PlayerEvent::Volume(80.), VolumeOwner::SystemStream),
            None,
            "the engine's full-scale volume is not the system stream's volume"
        );
        let system = system_volume_event_for(VolumeOwner::SystemStream, 70.).expect("system observation");
        reporting.on_event(&system, &mut report, now + Duration::from_millis(300));
        assert_eq!(report.volume_level, 70);
        assert_eq!(
            reporting.volume_due(),
            Some(now + VOLUME_REPORT_AFTER),
            "the later observation does not postpone the first batched report"
        );
    }

    #[test]
    fn adapter_is_object_safe_and_send_sync() {
        fn assert_object_safe(_: Option<Arc<dyn PlaybackSession>>) {}
        fn assert_send_sync<T: Send + Sync>() {}
        assert_object_safe(None);
        assert_send_sync::<PlayerSession>();
    }
}
