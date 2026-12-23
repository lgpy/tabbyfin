//! Linux: the display is kept awake through the XDG portal or `org.freedesktop.ScreenSaver`
//! (`inhibit.rs`), and the media controls are an MPRIS service on the session bus
//! (`mpris.rs`). Both are served by `zbus` on the app's tokio runtime, never the UI thread.

mod inhibit;
mod mpris;

pub use inhibit::Inhibitor;

use std::time::Duration;

use super::{Controls, Link};

/// The first wait before retrying a failed D-Bus operation.
const D_BUS_RETRY_MIN: Duration = Duration::from_millis(500);
/// Failed D-Bus operations (inhibit or MPRIS service start) are retried at most this far apart.
const D_BUS_RETRY_MAX: Duration = Duration::from_secs(10);

/// Backoff after `failures` failed D-Bus attempts in a row: 500 ms doubling up to 10 seconds.
fn retry_delay(failures: u32) -> Duration {
    let shift = failures.saturating_sub(1).min(5);
    D_BUS_RETRY_MIN.saturating_mul(1 << shift).min(D_BUS_RETRY_MAX)
}

pub fn controls(_window: Option<*mut std::ffi::c_void>, link: &Link) -> Option<Box<dyn Controls>> {
    Some(Box::new(mpris::Mpris::start(link.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_dbus_attempts_back_off_up_to_a_cap() {
        assert_eq!(retry_delay(1), D_BUS_RETRY_MIN);
        assert_eq!(retry_delay(2), D_BUS_RETRY_MIN * 2);
        assert_eq!(retry_delay(3), D_BUS_RETRY_MIN * 4);
        assert_eq!(retry_delay(40), D_BUS_RETRY_MAX);
    }
}
