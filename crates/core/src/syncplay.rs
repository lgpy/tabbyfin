//! SyncPlay timing policy shared by playback shells.
//!
//! Server-clock estimation, command scheduling, queue state, and engine commands stay at the
//! shell edge. This module owns only the pure drift and unpause decisions made from positions.

use std::time::Duration;

/// Off by more than this, a member seeks to the group's position before unpausing.
const SEEK_THRESHOLD: Duration = Duration::from_millis(400);
/// When drift starts adjusting the speed, when it seeks instead, the largest speed change, and
/// how fast drift is corrected (speed change per second of drift).
const DRIFT_TOLERANCE: f64 = 0.08;
const DRIFT_SEEK: f64 = 1.5;
const MAX_SPEED_CHANGE: f64 = 0.05;
const SPEED_PER_DRIFT: f64 = 0.25;

/// What drift correction does about `drift` seconds (positive: ahead of the group).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Correction {
    /// Play at this speed (1.0 when close enough).
    Speed(f64),
    /// Too far off to catch up: seek to the group's position.
    Seek,
}

pub fn correction(drift: f64) -> Correction {
    if drift.abs() > DRIFT_SEEK {
        Correction::Seek
    } else if drift.abs() > DRIFT_TOLERANCE {
        Correction::Speed(1. - (drift * SPEED_PER_DRIFT).clamp(-MAX_SPEED_CHANGE, MAX_SPEED_CHANGE))
    } else {
        Correction::Speed(1.)
    }
}

/// How to carry out an `Unpause`, from the local position, the group's position and how far
/// ahead (`Ok`) or late (`Err`) the command's time is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnpausePlan {
    /// Seek here first.
    pub seek: Option<Duration>,
    /// Unpause at the command's time this far ahead; `None`: now, it's late.
    pub after: Option<Duration>,
    /// The group's position as playback starts.
    pub from: Duration,
}

pub fn plan_unpause(local: Duration, position: Duration, delay: Result<Duration, Duration>) -> UnpausePlan {
    let off = |target: Duration| local.abs_diff(target) > SEEK_THRESHOLD;
    match delay {
        // Wait at the group's position, then start exactly at `when`.
        Ok(ahead) => UnpausePlan {
            seek: off(position).then_some(position),
            after: Some(ahead),
            from: position,
        },
        // Late: catch up by however late this is.
        Err(late) => {
            let target = position + late;
            UnpausePlan {
                seek: off(target).then_some(target),
                after: None,
                from: target,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Correction, UnpausePlan, correction, plan_unpause};

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    #[test]
    fn small_drift_is_left_alone() {
        assert_eq!(correction(0.05), Correction::Speed(1.));
        assert_eq!(correction(-0.08), Correction::Speed(1.));
    }

    #[test]
    fn drift_is_evened_out_by_speed_up_to_five_percent() {
        // Ahead plays slower, behind faster, by a quarter of the drift per second.
        assert_eq!(correction(0.1), Correction::Speed(1. - 0.025));
        assert_eq!(correction(-0.1), Correction::Speed(1. + 0.025));
        assert_eq!(correction(0.8), Correction::Speed(0.95));
        assert_eq!(correction(-1.5), Correction::Speed(1.05));
    }

    #[test]
    fn large_drift_seeks() {
        assert_eq!(correction(1.6), Correction::Seek);
        assert_eq!(correction(-3.), Correction::Seek);
    }

    #[test]
    fn an_unpause_ahead_waits_at_the_groups_position() {
        // Close enough: no seek.
        let plan = plan_unpause(secs(10.2), secs(10.), Ok(secs(0.5)));
        assert_eq!(
            plan,
            UnpausePlan {
                seek: None,
                after: Some(secs(0.5)),
                from: secs(10.)
            }
        );
        // Further off than 0.4 s: seek there first.
        let plan = plan_unpause(secs(12.), secs(10.), Ok(secs(0.5)));
        assert_eq!(plan.seek, Some(secs(10.)));
        assert_eq!(plan.after, Some(secs(0.5)));
    }

    #[test]
    fn a_late_unpause_catches_up_by_the_lateness() {
        let plan = plan_unpause(secs(10.), secs(10.), Err(secs(1.)));
        assert_eq!(
            plan,
            UnpausePlan {
                seek: Some(secs(11.)),
                after: None,
                from: secs(11.)
            }
        );
        // A little late: start now without seeking, on the group's timeline.
        let plan = plan_unpause(secs(10.), secs(10.), Err(secs(0.1)));
        assert_eq!(plan.seek, None);
        assert_eq!(plan.from, secs(10.1));
    }
}
