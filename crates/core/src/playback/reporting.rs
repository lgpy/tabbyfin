//! Playback report mutation and cadence shared by shells.

use std::time::Duration;

use jellyfin::{PlaybackReport, Ticks};
use tokio::time::Instant;

use super::{PlaybackEvent, volume_level};

/// How long after a volume or mute change its progress report goes out. A wheel spin or held
/// key changes the volume many times a second; one report covers them all.
pub const VOLUME_REPORT_AFTER: Duration = Duration::from_secs(1);

/// A report to send to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outgoing {
    Nothing,
    Start,
    Progress,
}

/// When a session reports to the server, from semantic player events. The shell sends what this
/// decides; the stop report goes out at the end if it started. App-specific command classification
/// stays at the shell edge and uses [`Reporting::progress`].
#[derive(Debug, Default)]
pub struct Reporting {
    /// The start report went out (the engine loaded the file). Nothing is reported before it,
    /// since the start report carries the state itself.
    started: bool,
    /// When the batched volume and mute report is due.
    volume_due: Option<Instant>,
}

impl Reporting {
    /// Updates `report` from a semantic event and says what to send.
    pub fn on_event(&mut self, event: &PlaybackEvent, report: &mut PlaybackReport, now: Instant) -> Outgoing {
        match event {
            PlaybackEvent::FileLoaded => {
                self.started = true;
                return Outgoing::Start;
            }
            PlaybackEvent::Position(position) => report.position = Ticks::from(*position),
            PlaybackEvent::Volume(volume) => {
                report.volume_level = volume_level(volume.percent);
                self.schedule_volume(now);
            }
            PlaybackEvent::Muted(muted) => {
                report.is_muted = *muted;
                self.schedule_volume(now);
            }
            PlaybackEvent::Paused(paused) => {
                report.is_paused = *paused;
                return self.progress();
            }
            PlaybackEvent::Seeked => return self.progress(),
            _ => {}
        }
        Outgoing::Nothing
    }

    /// Whether the start report went out.
    pub fn started(&self) -> bool {
        self.started
    }

    /// When the batched volume/mute report is due, if one is pending.
    pub fn volume_due(&self) -> Option<Instant> {
        self.volume_due
    }

    /// A progress report went out, which carries the volume too.
    pub fn volume_reported(&mut self) {
        self.volume_due = None;
    }

    /// Whether an applied change should produce a progress report now.
    pub fn progress(&self) -> Outgoing {
        if self.started {
            Outgoing::Progress
        } else {
            Outgoing::Nothing
        }
    }

    fn schedule_volume(&mut self, now: Instant) {
        if self.started {
            self.volume_due.get_or_insert(now + VOLUME_REPORT_AFTER);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::PlaybackReport;
    use tokio::time::Instant;

    use super::{Outgoing, Reporting, VOLUME_REPORT_AFTER};
    use crate::playback::{PlaybackEvent, VolumeEvent, VolumeOrigin};

    #[test]
    fn volume_changes_are_batched_into_one_report() {
        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        let now = Instant::now();
        reporting.on_event(&PlaybackEvent::FileLoaded, &mut report, now);
        let volume = |percent| {
            PlaybackEvent::Volume(VolumeEvent {
                percent,
                origin: VolumeOrigin::Engine,
            })
        };
        reporting.on_event(&volume(60.), &mut report, now);
        let later = now + Duration::from_millis(300);
        reporting.on_event(&volume(65.), &mut report, later);
        reporting.on_event(&PlaybackEvent::Muted(true), &mut report, later);
        // Due a second after the first change, carrying the last state.
        assert_eq!(reporting.volume_due(), Some(now + VOLUME_REPORT_AFTER));
        assert!(report.volume_level == 65 && report.is_muted);
        reporting.volume_reported();
        assert_eq!(reporting.volume_due(), None);
        assert_eq!(reporting.progress(), Outgoing::Progress);
    }
}
