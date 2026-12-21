//! Casting connection and playback policy shared by playback shells.
//!
//! Discovery, receiver I/O, TLS, and UI stay at the shell edge. This receiver retry policy is
//! distinct from local playback's fixed reconnect schedule.

use std::time::Duration;

use crate::playback::SubtitleChoice;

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

/// Carries a receiver's last reported position forward while it is playing. A missing elapsed
/// time, a stopped receiver, or a paused receiver freezes the report. The result saturates rather
/// than overflowing and never exceeds a known duration.
pub fn position_now(
    position: Duration,
    elapsed: Option<Duration>,
    playing: bool,
    paused: bool,
    duration: Option<Duration>,
) -> Duration {
    match elapsed {
        Some(elapsed) if playing && !paused => {
            let position = position.saturating_add(elapsed);
            duration.map_or(position, |duration| position.min(duration))
        }
        _ => position,
    }
}

/// A receiver-reported subtitle index as the player's menus show it. Every negative index is
/// off and `None` is automatic; unlike a remote `Play` request, this is not a `-1`-only rule.
pub fn subtitle_from_index(index: Option<i32>) -> SubtitleChoice {
    match index {
        Some(index) if index >= 0 => SubtitleChoice::Stream(index),
        Some(_) => SubtitleChoice::Off,
        None => SubtitleChoice::Auto,
    }
}

/// The server address to give the TV. A loopback address means this computer to the TV, so the
/// server's own LAN address (`/System/Info/Public`'s `LocalAddress`) goes instead, as the web
/// client does.
pub fn server_address(base: &url::Url, local_address: Option<&str>) -> String {
    let loopback = match base.host() {
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    let address = match local_address.filter(|address| !address.is_empty()) {
        Some(local) if loopback => local.to_owned(),
        _ => base.as_str().to_owned(),
    };
    address.trim_end_matches('/').to_owned()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Reconnect, position_now, server_address, subtitle_from_index};
    use crate::playback::SubtitleChoice;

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

    #[test]
    fn receiver_position_freezes_clamps_and_saturates() {
        let elapsed = Some(Duration::from_secs(2));
        let position = Duration::from_secs(10);
        assert_eq!(
            position_now(position, elapsed, true, false, None),
            Duration::from_secs(12)
        );
        assert_eq!(position_now(position, None, true, false, None), position);
        assert_eq!(position_now(position, elapsed, false, false, None), position);
        assert_eq!(position_now(position, elapsed, true, true, None), position);
        assert_eq!(
            position_now(position, elapsed, true, false, Some(Duration::from_secs(11))),
            Duration::from_secs(11)
        );
        assert_eq!(position_now(Duration::MAX, elapsed, true, false, None), Duration::MAX);
    }

    #[test]
    fn receiver_subtitle_indexes_keep_their_menu_meaning() {
        assert_eq!(subtitle_from_index(None), SubtitleChoice::Auto);
        assert_eq!(subtitle_from_index(Some(3)), SubtitleChoice::Stream(3));
        assert_eq!(subtitle_from_index(Some(-1)), SubtitleChoice::Off);
        assert_eq!(subtitle_from_index(Some(-2)), SubtitleChoice::Off);
    }

    #[test]
    fn a_loopback_server_is_given_as_its_lan_address() {
        let local = Some("http://192.168.1.20:8096");
        let url = |s: &str| url::Url::parse(s).unwrap();
        assert_eq!(
            server_address(&url("http://localhost:8096/"), local),
            "http://192.168.1.20:8096"
        );
        assert_eq!(
            server_address(&url("http://127.0.0.1:8096"), local),
            "http://192.168.1.20:8096"
        );
        assert_eq!(
            server_address(&url("http://[::1]:8096"), local),
            "http://192.168.1.20:8096"
        );
        assert_eq!(
            server_address(&url("http://localhost:8096"), None),
            "http://localhost:8096"
        );
        assert_eq!(
            server_address(&url("https://jf.example.com/jellyfin/"), local),
            "https://jf.example.com/jellyfin"
        );
        assert_eq!(
            server_address(&url("http://LOCALHOST:8096/"), local),
            "http://192.168.1.20:8096"
        );
        assert_eq!(
            server_address(&url("http://localhost:8096/"), Some("")),
            "http://localhost:8096"
        );
    }
}
