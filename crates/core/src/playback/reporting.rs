//! Playback report mutation and cadence shared by shells.

use std::time::Duration;

use jellyfin::{PlaybackReport, Ticks};
use tokio::time::Instant;

use super::{PlaybackEvent, SessionOutcome, volume_level};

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

/// One session's classified outcome and exact wire report, taken once from [`Reporting`].
///
/// `send_stop` is separate from session completion: an unstarted session still has a final
/// outcome to deliver, but no server stop report is due. Localized errors, downloads, transcode
/// cleanup, and other side effects remain at the shell edge. The move-only carrier transfers the
/// single decision to its recipient rather than allowing cloned duplicate deliveries.
#[derive(Debug)]
pub struct SessionFinalReport {
    outcome: SessionOutcome,
    report: PlaybackReport,
    send_stop: bool,
}

impl SessionFinalReport {
    pub fn outcome(&self) -> SessionOutcome {
        self.outcome
    }

    pub fn report(&self) -> &PlaybackReport {
        &self.report
    }

    /// Whether the started session's one server stop report is due.
    pub fn send_stop(&self) -> bool {
        self.send_stop
    }
}

/// When a session reports to the server, from semantic player events. The shell sends what this
/// decides; the stop report goes out once at the end if it started. App-specific command
/// classification stays at the shell edge and uses [`Reporting::progress`].
#[derive(Debug, Default)]
pub struct Reporting {
    /// The start report went out (the engine loaded the file). Nothing is reported before it,
    /// since the start report carries the state itself.
    started: bool,
    /// When the batched volume and mute report is due.
    volume_due: Option<Instant>,
    /// Stop/replacement was requested; the caller keeps draining through `Exited`.
    stopping: bool,
    /// The terminal semantic event arrived. Later events cannot change the final report.
    exited: bool,
    /// The final-report decision was taken. Taking it again never sends a duplicate stop.
    finished: bool,
}

impl Reporting {
    /// Updates `report` from a semantic event and says what to send.
    pub fn on_event(&mut self, event: &PlaybackEvent, report: &mut PlaybackReport, now: Instant) -> Outgoing {
        if self.exited || self.finished {
            return Outgoing::Nothing;
        }
        match event {
            PlaybackEvent::FileLoaded => {
                self.started = true;
                return Outgoing::Start;
            }
            PlaybackEvent::Exited => self.exited = true,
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

    /// Marks Stop/replacement requested. This does not end reporting: the caller must keep
    /// draining semantic events through `Exited`, so the last position reaches the final report.
    pub fn request_stop(&mut self) {
        if !self.exited && !self.finished {
            self.stopping = true;
        }
    }

    /// Whether Stop/replacement was requested while the session was running.
    pub fn stopping(&self) -> bool {
        self.stopping
    }

    /// Whether the terminal semantic `Exited` event arrived.
    pub fn exited(&self) -> bool {
        self.exited
    }

    /// Takes the final stop-report decision after the event loop ends. A started session returns
    /// `true` exactly once, however many times the caller takes the decision; an unstarted session
    /// never returns `true`. Events after this call are ignored.
    pub fn take_final_report(&mut self) -> bool {
        let send = self.started && !self.finished;
        self.finished = true;
        send
    }

    /// Takes the classified outcome and exact wire report as one carrier, exactly once.
    ///
    /// The first call returns `Some` even for an unstarted session, whose `send_stop` is false;
    /// completion delivery must not be confused with server stop policy. Later calls return
    /// `None`, as does a call after [`take_final_report`](Self::take_final_report), so mixing the
    /// two interfaces cannot duplicate the decision.
    pub fn take_session_final(
        &mut self,
        outcome: SessionOutcome,
        report: PlaybackReport,
    ) -> Option<SessionFinalReport> {
        if self.finished {
            return None;
        }
        let send_stop = self.take_final_report();
        Some(SessionFinalReport {
            outcome,
            report,
            send_stop,
        })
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

    use jellyfin::{PlaybackReport, Ticks};
    use tokio::time::Instant;

    use super::{Outgoing, Reporting, VOLUME_REPORT_AFTER};
    use crate::playback::{PlaybackEnd, PlaybackEvent, PlaybackEventQueue, SessionOutcome, VolumeEvent, VolumeOrigin};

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

    #[test]
    fn stop_drains_the_final_position_and_takes_one_final_report() {
        let mut queue = PlaybackEventQueue::default();
        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        let now = Instant::now();
        queue.push(PlaybackEvent::FileLoaded).expect("the session is running");
        assert_eq!(
            reporting.on_event(&queue.drain().next().expect("the loaded event"), &mut report, now),
            Outgoing::Start
        );

        reporting.request_stop();
        assert!(reporting.stopping());
        assert!(!reporting.exited());
        for event in [
            PlaybackEvent::Position(Duration::from_secs(41)),
            PlaybackEvent::Position(Duration::from_secs(42)),
            PlaybackEvent::EndFile(PlaybackEnd::Stopped),
            PlaybackEvent::Exited,
        ] {
            queue.push(event).expect("stop still drains through Exited");
        }
        for event in queue.drain() {
            reporting.on_event(&event, &mut report, now);
        }
        assert!(reporting.exited());
        assert_eq!(Duration::from(report.position), Duration::from_secs(42));
        assert!(reporting.take_final_report());
        assert!(
            !reporting.take_final_report(),
            "a repeated drain cannot duplicate the stop"
        );

        let late = PlaybackEvent::Position(Duration::from_secs(99));
        assert_eq!(reporting.on_event(&late, &mut report, now), Outgoing::Nothing);
        assert_eq!(Duration::from(report.position), Duration::from_secs(42));
    }

    #[test]
    fn an_unstarted_or_already_finished_session_never_takes_a_final_report() {
        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        let now = Instant::now();
        assert!(!reporting.take_final_report());
        assert!(!reporting.take_final_report());
        assert_eq!(
            reporting.on_event(&PlaybackEvent::FileLoaded, &mut report, now),
            Outgoing::Nothing,
            "finishing is terminal even when no start report was due"
        );
        assert!(!reporting.started());
    }

    #[test]
    fn session_final_carries_the_exact_report_and_one_stop_decision() {
        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        report.item_id = "item".into();
        report.media_source_id = "source".into();
        report.play_session_id = Some("session".into());
        report.position = Ticks(420_000_000);
        reporting.on_event(&PlaybackEvent::FileLoaded, &mut report, Instant::now());

        let final_report = reporting
            .take_session_final(SessionOutcome::Stopped, report)
            .expect("the first completion is delivered even though this session started");
        assert_eq!(final_report.outcome(), SessionOutcome::Stopped);
        assert!(final_report.send_stop());
        let report = final_report.report();
        assert_eq!(report.item_id, "item");
        assert_eq!(report.media_source_id, "source");
        assert_eq!(report.play_session_id.as_deref(), Some("session"));
        assert_eq!(report.position, Ticks(420_000_000));

        assert!(
            reporting
                .take_session_final(SessionOutcome::Finished, PlaybackReport::default())
                .is_none(),
            "a second completion cannot replace or duplicate the first"
        );
        assert!(!reporting.take_final_report());
    }

    #[test]
    fn unstarted_completion_and_legacy_taking_share_the_same_once_boundary() {
        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        report.position = Ticks(7);
        let final_report = reporting
            .take_session_final(SessionOutcome::Failed, report)
            .expect("an unstarted session still has a completion to deliver");
        assert_eq!(final_report.outcome(), SessionOutcome::Failed);
        assert!(!final_report.send_stop(), "no start means no server stop");
        assert_eq!(final_report.report().position, Ticks(7));
        assert!(
            reporting
                .take_session_final(SessionOutcome::Stopped, PlaybackReport::default())
                .is_none()
        );
        assert!(!reporting.take_final_report());

        let (mut legacy, mut report) = (Reporting::default(), PlaybackReport::default());
        legacy.on_event(&PlaybackEvent::FileLoaded, &mut report, Instant::now());
        assert!(legacy.take_final_report());
        assert!(
            legacy.take_session_final(SessionOutcome::Stopped, report).is_none(),
            "the older boolean interface cannot authorize a second carrier"
        );
    }
}
