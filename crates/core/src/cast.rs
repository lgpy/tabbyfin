//! Casting connection policy shared by playback shells.
//!
//! Discovery, receiver I/O, TLS, and UI stay at the shell edge. This receiver retry policy is
//! distinct from local playback's fixed reconnect schedule.

use std::time::Duration;

/// How a dropped connection is retried: `GET_STATUS`, and if the receiver still runs, `CONNECT`
/// and `Identify`, which answers with what it plays (docs/chromecast.md, *Staying connected*).
#[derive(Debug, Clone)]
pub struct Reconnect {
    /// The wait before the first attempt; each later one doubles it.
    pub initial: Duration,
    /// The longest wait between attempts.
    pub max: Duration,
    /// How many attempts before the cast is given up. Stopping or disconnecting ends it sooner.
    pub attempts: u32,
}

impl Default for Reconnect {
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(1),
            max: Duration::from_secs(16),
            attempts: 5,
        }
    }
}

impl Reconnect {
    /// The wait before attempt `attempt`, from 1: 1 s, 2 s, 4 s… up to `max`. Values below 1 use
    /// the first delay.
    pub fn delay(&self, attempt: u32) -> Duration {
        let doublings = attempt.saturating_sub(1).min(8);
        (self.initial * (1 << doublings)).min(self.max)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Reconnect;

    #[test]
    fn the_backoff_doubles_up_to_its_cap() {
        let policy = Reconnect {
            initial: Duration::from_secs(1),
            max: Duration::from_secs(8),
            attempts: 6,
        };
        let delays: Vec<u64> = (1..=6).map(|attempt| policy.delay(attempt).as_secs()).collect();
        assert_eq!(delays, [1, 2, 4, 8, 8, 8]);
        assert_eq!(policy.delay(0), Duration::from_secs(1));
        assert_eq!(policy.delay(u32::MAX), Duration::from_secs(8));
    }
}
