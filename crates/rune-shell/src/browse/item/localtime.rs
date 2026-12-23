//! The machine's own clock, as an hour and minute, for when a Play or Resume will end.

use std::time::{SystemTime, UNIX_EPOCH};

/// The hour and minute of `at` on this machine's clock.
#[cfg(unix)]
pub(super) fn hour_minute(at: SystemTime) -> Option<(u32, u32)> {
    let seconds: libc::time_t = match at.duration_since(UNIX_EPOCH) {
        Ok(since) => since.as_secs().try_into().ok()?,
        Err(before) => -libc::time_t::try_from(before.duration().as_secs()).ok()?,
    };
    // SAFETY: `broken_down` is a fresh, writable `tm` that `localtime_r` fills from `seconds`.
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
pub(super) fn hour_minute(at: SystemTime) -> Option<(u32, u32)> {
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
pub(super) fn hour_minute(_at: SystemTime) -> Option<(u32, u32)> {
    None
}
