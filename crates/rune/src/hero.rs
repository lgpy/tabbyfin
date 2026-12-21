//! Headless Rune integration for the shared Home hero frame-timing policy.
//!
//! This is a scheduling harness, not a production Home screen. The shell owns item count, turn
//! state, waiting, and the animation-scale input; core owns the next-frame deadline. Rune owns
//! one replaceable keyed wake, with no wall-clock reads in the policy.

use std::time::Duration;

use rune::{AppSpec, Cx, El, Tx, WakeKey, el};
use tabbyfin_core::hero::{TURN, next_frame};

const HERO_WAKE: WakeKey = WakeKey::new(2);

/// One poll's shell/core observation, inspected by the headless tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observation {
    pub index: usize,
    pub clock: f64,
    pub elapsed: f64,
    pub delay: f64,
}

/// Shell-owned hero inputs and turn state. The logical Rune clock replaces egui's input time.
pub struct State {
    pub count: usize,
    pub waiting: bool,
    pub pixels_per_point: Option<f32>,
    index: usize,
    started: Option<f64>,
    observations: Vec<Observation>,
    turns: Vec<(usize, f64)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            count: 2,
            waiting: false,
            pixels_per_point: Some(1.),
            index: 0,
            started: None,
            observations: Vec::new(),
            turns: Vec::new(),
        }
    }
}

fn view(_: &State, _: &mut Cx<State>) -> El {
    el()
}

/// Mirrors the egui turn guard and rollover, but maps core's delay to Rune's real poll/wake
/// interface. Re-arming the same key replaces the previous deadline instead of accumulating them.
fn poll(state: &mut State, clock: f64, tx: &mut Tx) -> bool {
    state.index %= state.count.max(1);
    if state.count < 2 || state.waiting {
        state.started = None;
        tx.cancel_wake(HERO_WAKE);
        return false;
    }
    let started = *state.started.get_or_insert(clock);
    let mut elapsed = clock - started;
    if elapsed >= TURN {
        state.index = (state.index + 1) % state.count;
        state.started = Some(clock);
        elapsed = 0.;
        state.turns.push((state.index, clock));
    }
    let delay = next_frame(elapsed, state.pixels_per_point);
    state.observations.push(Observation {
        index: state.index,
        clock,
        elapsed,
        delay,
    });
    tx.wake_after_key(HERO_WAKE, Duration::from_secs_f64(delay));
    false
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        poll: Some(poll),
        ..AppSpec::new(
            "Tabbyfin Rune hero timing harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use rune::Env;
    use tabbyfin_core::hero::BAR_SHOWN_W;

    use super::*;

    fn runtime(scale: Option<f32>) -> rune::Runtime<State> {
        let state = State {
            pixels_per_point: scale,
            ..State::default()
        };
        let mut rt = spec()
            .with_state(state)
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 2e-9, "{actual} != {expected}");
    }

    #[track_caller]
    fn assert_wake(rt: &rune::Runtime<State>, expected: f64) {
        let actual = rt.next_wake().unwrap_or_else(|| panic!("missing wake for {expected}s"));
        let expected = Duration::from_secs_f64(expected);
        assert!(
            actual.abs_diff(expected) <= Duration::from_nanos(2),
            "wake {actual:?} != {expected:?}"
        );
    }

    #[test]
    fn pixel_deadlines_replace_one_wake_at_the_next_physical_pixel() {
        let pixel = TURN / f64::from(BAR_SHOWN_W);
        let mut rt = runtime(Some(1.));
        assert_wake(&rt, pixel);
        close(rt.state.observations[0].delay, pixel);

        rt.step_headless(pixel / 2.);
        assert_wake(&rt, pixel / 2.);
        rt.step_headless(pixel / 2.);
        assert_wake(&rt, pixel);
        let observed = rt.state.observations.last().copied().expect("the due poll");
        assert_eq!(observed.index, 0);
        close(observed.clock, pixel);
        close(observed.elapsed, pixel);
        close(observed.delay, pixel);
        assert!(rt.state.turns.is_empty());

        let hidpi = runtime(Some(2.));
        assert_wake(&hidpi, pixel / 2.);
    }

    #[test]
    fn animations_off_keep_the_millisecond_floor_and_roll_over_at_the_wake() {
        let mut rt = runtime(None);
        assert_wake(&rt, TURN);

        rt.step_headless(TURN - 0.0006);
        assert_wake(&rt, 0.001);
        close(
            rt.state.observations.last().expect("the near-end poll").elapsed,
            TURN - 0.0006,
        );

        rt.step_headless(0.001);
        assert_wake(&rt, TURN);
        assert_eq!(rt.state.index, 1);
        assert_eq!(rt.state.turns.len(), 1);
        assert_eq!(rt.state.turns[0].0, 1);
        close(rt.state.turns[0].1, TURN + 0.0004);
        close(rt.state.observations.last().expect("the rollover poll").elapsed, 0.);
    }

    #[test]
    fn waiting_and_a_single_item_cancel_the_wake_and_restart_the_turn() {
        let pixel = TURN / f64::from(BAR_SHOWN_W);
        let mut rt = runtime(Some(1.));
        assert_wake(&rt, pixel);
        assert_eq!(rt.state.started, Some(0.));

        rt.update(|state, _| state.waiting = true);
        rt.step_headless(0.0);
        assert_eq!(rt.next_wake(), None);
        assert_eq!(rt.state.started, None);

        rt.step_headless(0.05);
        rt.update(|state, _| state.waiting = false);
        rt.step_headless(0.0);
        assert_wake(&rt, pixel);
        let observed = rt.state.observations.last().copied().expect("the restarted turn");
        close(observed.clock, 0.05);
        close(observed.elapsed, 0.);

        rt.update(|state, _| state.count = 1);
        rt.step_headless(0.0);
        assert_eq!(rt.next_wake(), None);
        assert_eq!(rt.state.started, None);
        assert_eq!(rt.state.index, 0);
    }
}
