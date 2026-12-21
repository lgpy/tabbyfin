//! Headless Rune integration for the shared live-refresh burst policy.
//!
//! This is a timing harness, not a production screen. Core owns the deadline and playback-drop
//! rule; Rune owns only poll scheduling. `Wait` arms one replaceable keyed wake, and only a core
//! `Refresh` decision records the observed refresh clock.

use std::time::{Duration, Instant};

use rune::{AppSpec, Cx, El, Tx, WakeKey, el};
use tabbyfin_core::live::{Refresh, RefreshDecision};

const REFRESH_WAKE: WakeKey = WakeKey::new(1);

/// State inspected by the headless tests. The instant epoch maps Rune's logical seconds onto
/// core's explicit-`Instant` interface without reading the wall clock during a poll.
pub struct State {
    refresh: Refresh,
    epoch: Instant,
    refresh_clocks: Vec<f64>,
    playing: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            refresh: Refresh::default(),
            epoch: Instant::now(),
            refresh_clocks: Vec::new(),
            playing: false,
        }
    }
}

impl State {
    fn at(&self, clock: f64) -> Instant {
        self.epoch + Duration::from_secs_f64(clock.max(0.0))
    }

    /// Records a server change at the shell's current logical clock.
    pub fn note(&mut self, clock: f64) {
        let now = self.at(clock);
        self.refresh.note(now);
    }
}

fn view(_: &State, _: &mut Cx<State>) -> El {
    el()
}

/// Translates core's decision into Rune's real poll/wakeup interface. Re-arming the same key
/// replaces the previous deadline, so unrelated polls cannot accumulate duplicate refreshes.
fn poll(state: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let now = state.at(clock);
    match state.refresh.due(now, state.playing) {
        RefreshDecision::Idle => {
            tx.cancel_wake(REFRESH_WAKE);
            false
        }
        RefreshDecision::Wait(remaining) => {
            tx.wake_after_key(REFRESH_WAKE, remaining);
            false
        }
        RefreshDecision::Refresh => {
            state.refresh_clocks.push(clock);
            tx.cancel_wake(REFRESH_WAKE);
            true
        }
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        poll: Some(poll),
        ..AppSpec::new(
            "Tabbyfin Rune live refresh harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use rune::{App, Env};

    use super::*;

    fn runtime() -> rune::Runtime<State> {
        let mut rt = App::new(spec()).headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    #[test]
    fn wait_arms_one_wake_and_refresh_fires_once_at_the_core_deadline() {
        let mut rt = runtime();
        rt.state.refresh = Refresh::after(Duration::from_millis(200));
        let clock = rt.clock();
        rt.state.note(clock);
        rt.step_headless(0.0);

        assert!(rt.state.refresh.is_pending());
        assert_eq!(rt.next_wake(), Some(Duration::from_millis(200)));
        assert_eq!(rt.state.refresh_clocks.len(), 0);

        rt.step_headless(0.05);
        assert_eq!(rt.state.refresh_clocks.len(), 0, "an early poll only waits");
        assert_eq!(rt.next_wake(), Some(Duration::from_millis(150)));

        rt.step_headless(0.10);
        assert_eq!(rt.state.refresh_clocks.len(), 0);
        assert_eq!(rt.next_wake(), Some(Duration::from_millis(50)));

        rt.step_headless(0.10);
        assert_eq!(rt.state.refresh_clocks.len(), 1, "the due wake refreshes once");
        assert!(
            (rt.state.refresh_clocks[0] - 0.2).abs() < 1e-12,
            "the refresh poll runs at the core deadline, not the stepping frame's end"
        );
        assert!(!rt.state.refresh.is_pending());
        assert_eq!(rt.next_wake(), None, "no stale wake remains");

        rt.step_headless(1.0);
        assert_eq!(
            rt.state.refresh_clocks.len(),
            1,
            "a completed burst never refreshes again"
        );
    }

    #[test]
    fn later_notes_keep_the_deadline_and_playback_drop_cancels_the_wake() {
        let mut rt = runtime();
        rt.state.refresh = Refresh::after(Duration::from_millis(100));
        let clock = rt.clock();
        rt.state.note(clock);
        rt.step_headless(0.0);
        assert_eq!(rt.next_wake(), Some(Duration::from_millis(100)));

        rt.step_headless(0.04);
        let clock = rt.clock();
        rt.state.note(clock);
        rt.step_headless(0.0);
        assert_eq!(
            rt.next_wake(),
            Some(Duration::from_millis(60)),
            "later messages join rather than extend the first burst"
        );

        rt.state.playing = true;
        rt.step_headless(0.06);
        assert_eq!(
            rt.state.refresh_clocks.len(),
            0,
            "a due burst during playback is dropped"
        );
        assert!(!rt.state.refresh.is_pending());
        assert_eq!(rt.next_wake(), None, "the dropped burst cancels its wake");

        rt.state.playing = false;
        rt.step_headless(0.5);
        assert_eq!(
            rt.state.refresh_clocks.len(),
            0,
            "leaving playback does not resurrect it"
        );
    }
}
