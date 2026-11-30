//! The machine's own clock, as a time rather than an instant: `SystemTime` is UTC, and only the
//! operating system knows the offset to the reader's wall clock (`Ends at 23:41`). Neither the
//! standard library nor egui has it, so each desktop asks its own.
//!
//! What it's for is a label, so a system that can't say (a timezone the OS won't resolve, a
//! platform not here) gives `None` and the caller leaves the label out rather than guess UTC.

use std::time::{SystemTime, UNIX_EPOCH};

/// The hour and minute of `at` on this machine's clock.
#[cfg(unix)]
pub fn hour_minute(at: SystemTime) -> Option<(u32, u32)> {
    // A `time_t`, which is what `localtime_r` reads.
    let seconds: i64 = match at.duration_since(UNIX_EPOCH) {
        Ok(since) => since.as_secs().try_into().ok()?,
        Err(before) => -i64::try_from(before.duration().as_secs()).ok()?,
    };
    let seconds: libc::time_t = seconds.try_into().ok()?;
    // SAFETY: `broken_down` is a fresh, writable `tm` that `localtime_r` fills from `seconds`
    // (it reports a time it can't read with a null pointer, and writes nothing else).
    let broken_down = unsafe {
        let mut broken_down: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&seconds, &mut broken_down).is_null() {
            return None;
        }
        broken_down
    };
    Some((
        u32::try_from(broken_down.tm_hour).ok()?,
        u32::try_from(broken_down.tm_min).ok()?,
    ))
}

/// [`hour_minute`] on Windows: the instant as a file time, as a `SYSTEMTIME`, in the reader's
/// time zone.
#[cfg(windows)]
pub fn hour_minute(at: SystemTime) -> Option<(u32, u32)> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    let since = at.duration_since(UNIX_EPOCH).ok()?;
    // A file time counts 100-nanosecond ticks from 1601-01-01.
    const EPOCH_TICKS: u64 = 11_644_473_600;
    let ticks = (since.as_secs() + EPOCH_TICKS)
        .checked_mul(10_000_000)?
        .checked_add(u64::from(since.subsec_nanos()) / 100)?;
    let file_time = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: both calls only fill the structures this function owns.
    unsafe {
        FileTimeToSystemTime(&file_time, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some((u32::from(local.wHour), u32::from(local.wMinute)))
}

/// Platforms without a clock here leave the label out.
#[cfg(not(any(unix, windows)))]
pub fn hour_minute(_at: SystemTime) -> Option<(u32, u32)> {
    None
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::hour_minute;

    /// Whatever the machine's offset, a time a day on reads as a clock time.
    #[test]
    fn a_time_reads_as_a_clock_time() {
        let at = SystemTime::now() + Duration::from_secs(90 * 60);
        if let Some((hour, minute)) = hour_minute(at) {
            assert!(hour < 24, "hours are 0–23: {hour}");
            assert!(minute < 60, "minutes are 0–59: {minute}");
        }
    }
}
