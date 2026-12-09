//! The app's timings, and the easing progress helper toasts read.
//!
//! Everything else animates with Rune's own springs and transitions (attached per element in
//! the views, `.motion(..)` / `.transition(..)`), which retarget from the value they're at and
//! honour the system's reduced-motion setting through the root view. What stays here is the
//! toast clock: a toast slides in and fades by the clock, not by a spring, because its way out
//! starts from an expiry the poll hook schedules.

/// How long a toast takes to slide in from the right and fade in. Past the 300 ms the rest keep
/// to: a notice arrives while the eyes are elsewhere, so it shouldn't flash, and a toast stays up
/// a while after.
pub const TOAST_IN: f64 = 0.400;
/// How long a toast takes to fade and slide out to the right.
pub const TOAST_OUT: f64 = 0.200;
/// How far, in points, a toast slides in from and out to the window's right edge.
pub const TOAST_SLIDE: f32 = 16.;

/// How far `now` has travelled from `since` through a `dur`-second run starting at `from`,
/// clamped to 0…1 with the run's ease-in-out: 0 before it starts, 1 once it's over.
pub fn progress(since: f64, now: f64, from: f64, dur: f64) -> f32 {
    if dur <= 0. {
        return 1.;
    }
    let t = ((now - since) / dur - from).clamp(0., 1.) as f32;
    // Smoothstep: gentle at both ends, like the springs the rest of the app uses.
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::progress;

    #[test]
    fn progress_clamps_and_eases() {
        assert_eq!(progress(10., 10., 0., 2.), 0.);
        assert_eq!(progress(10., 12., 0., 2.), 1.);
        assert_eq!(progress(10., 99., 0., 2.), 1.);
        let mid = progress(10., 11., 0., 2.);
        assert!(mid > 0.4 && mid < 0.6, "halfway is near half: {mid}");
        assert_eq!(progress(10., 10., 0., 0.), 1.);
    }
}
