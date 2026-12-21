//! Headless Rune integration for the shared Home hero selection, turn, and crossfade policies.
//!
//! This is a state/input harness, not a production Home screen or visual design. Shell-supplied
//! Jellyfin items feed core `select`, `Turn`, and `Crossfade`; Rune owns key dispatch, polls, the
//! element tree, and one replaceable wake. Item clones are only this fixture's ownership adapter.

use std::time::Duration;

use jellyfin::models::BaseItemDto;
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, WakeKey, col, text};
use tabbyfin_core::hero::{Crossfade, HeroFrom, Turn, select};

const HERO_WAKE: WakeKey = WakeKey::new(3);

/// One poll's integrated observation, inspected by the headless tests.
#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    pub clock: f64,
    pub index: usize,
    pub current: Option<(String, HeroFrom)>,
    pub previous: Option<(String, f64)>,
    pub next_frame: Option<f64>,
}

/// Shell-owned source items, input state, and observations from the shared core policies.
pub struct State {
    movies: Vec<BaseItemDto>,
    shows: Vec<BaseItemDto>,
    unwatched: Vec<BaseItemDto>,
    chosen: Vec<(BaseItemDto, HeroFrom)>,
    turn: Turn,
    fade: Crossfade,
    waiting: bool,
    pixels_per_point: Option<f32>,
    observations: Vec<Observation>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            movies: Vec::new(),
            shows: Vec::new(),
            unwatched: Vec::new(),
            chosen: Vec::new(),
            turn: Turn::default(),
            fade: Crossfade::default(),
            waiting: false,
            pixels_per_point: Some(1.),
            observations: Vec::new(),
        }
    }
}

impl State {
    pub fn new(movies: Vec<BaseItemDto>, shows: Vec<BaseItemDto>, unwatched: Vec<BaseItemDto>) -> Self {
        Self {
            movies,
            shows,
            unwatched,
            ..Self::default()
        }
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for (index, (item, _)) in state.chosen.iter().enumerate() {
        page = page.child(text(item.name.as_str()).key(format!("hero-{index}")));
    }
    if let Some(observation) = state.observations.last() {
        if let Some((id, _)) = &observation.current {
            page = page.child(text(id.as_str()).key("current"));
        }
        if let Some((id, _)) = &observation.previous {
            page = page.child(text(id.as_str()).key("previous"));
        }
    }
    page
}

/// Right maps to the next bar in the shell; core owns the shown index, turn reset, and crossfade.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    if event.key != Key::Right || state.chosen.is_empty() {
        return false;
    }
    let next = (state.turn.index() + 1) % state.chosen.len();
    state.turn.show(next);
    true
}

/// Recomputes core selection, advances core turn/crossfade state, and maps the resulting deadline
/// to Rune. Item selection, automatic rollover, and crossfade rules stay in core.
fn poll(state: &mut State, clock: f64, tx: &mut Tx) -> bool {
    state.chosen = select(&state.movies, &state.shows, &state.unwatched)
        .into_iter()
        .map(|(item, from)| (item.clone(), from))
        .collect();
    let count = state.chosen.len();
    let waiting = state.waiting;
    let scale = state.pixels_per_point;
    let tick = state.turn.tick(clock, count, waiting, scale);
    let current = state.chosen.get(tick.index()).map(|(item, from)| (item.clone(), *from));
    let previous = match current.as_ref() {
        Some((item, _)) => state
            .fade
            .update(item, clock)
            .map(|(item, since)| (item.id.clone(), since)),
        None => None,
    };
    let next_frame = tick.next_frame();
    state.observations.push(Observation {
        clock,
        index: tick.index(),
        current: current.map(|(item, from)| (item.id, from)),
        previous,
        next_frame,
    });
    match next_frame {
        Some(delay) => tx.wake_after_key(HERO_WAKE, Duration::from_secs_f64(delay)),
        None => tx.cancel_wake(HERO_WAKE),
    }
    false
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        poll: Some(poll),
        ..AppSpec::new("Tabbyfin Rune hero state harness", (320.0, 240.0), State::default, view)
    }
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods};
    use tabbyfin_core::hero::{BAR_SHOWN_W, CROSSFADE, TURN};

    use super::*;

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id, "Type": "Movie" })).expect("item")
    }

    fn with_backdrop(id: &str) -> BaseItemDto {
        let mut item = item(id);
        item.backdrop_image_tags = vec!["tag".into()];
        item
    }

    fn two_items() -> State {
        State::new(
            vec![with_backdrop("first"), with_backdrop("second")],
            Vec::new(),
            Vec::new(),
        )
    }

    fn runtime(state: State) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(state)
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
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
    fn rune_view_and_keys_use_core_selection_and_crossfade() {
        let mut special = with_backdrop("special");
        special.parent_index_number = Some(0);
        let mut same_show = with_backdrop("show-again");
        same_show.series_id = Some("show".into());
        let state = State::new(
            vec![with_backdrop("film-1"), item("no-backdrop"), with_backdrop("film-2")],
            vec![special, with_backdrop("show")],
            vec![same_show, with_backdrop("film-1"), with_backdrop("old-film")],
        );
        let mut rt = runtime(state);
        let chosen: Vec<(&str, HeroFrom)> = rt
            .state
            .chosen
            .iter()
            .map(|(item, from)| (item.id.as_str(), *from))
            .collect();
        assert_eq!(
            chosen,
            [
                ("film-1", HeroFrom::Movie),
                ("show-again", HeroFrom::Unwatched),
                ("film-2", HeroFrom::Movie),
                ("old-film", HeroFrom::Unwatched),
            ]
        );
        for index in 0..4 {
            assert!(rt.find(&format!("hero-{index}")).is_some());
        }
        let first = rt.state.observations.last().expect("the initial poll");
        assert_eq!(first.current, Some(("film-1".into(), HeroFrom::Movie)));
        assert_eq!(first.previous, None);

        press(&mut rt, Key::Right);
        let changed = rt.state.observations.last().expect("the key-driven poll");
        assert_eq!(changed.current, Some(("show-again".into(), HeroFrom::Unwatched)));
        assert_eq!(changed.previous, Some(("film-1".into(), changed.clock)));
        assert!(rt.find("previous").is_some());
    }

    #[test]
    fn rollover_preserves_crossfade_then_expires_it_on_the_shared_clock() {
        let mut state = two_items();
        state.pixels_per_point = None;
        let mut rt = runtime(state);
        assert_wake(&rt, TURN);

        rt.step_headless(TURN);
        assert_wake(&rt, TURN);
        let rolled = rt.state.observations.last().expect("the rollover poll");
        assert_eq!(rolled.index, 1);
        assert_eq!(rolled.current, Some(("second".into(), HeroFrom::Movie)));
        assert_eq!(rolled.previous, Some(("first".into(), rolled.clock)));

        rt.step_headless(CROSSFADE + 0.01);
        let expired = rt.state.observations.last().expect("the expiry poll");
        assert_eq!(expired.previous, None);
        let remaining = TURN - CROSSFADE - 0.01;
        close(expired.next_frame.expect("the active turn's deadline"), remaining);
        assert_wake(&rt, remaining);
    }

    #[test]
    fn waiting_and_empty_selection_cancel_wakes_without_stale_elements() {
        let mut rt = runtime(two_items());
        assert_wake(&rt, TURN / f64::from(BAR_SHOWN_W));

        rt.update(|state, _| state.waiting = true);
        rt.step_headless(0.0);
        assert_eq!(rt.next_wake(), None);
        assert_eq!(rt.state.observations.last().expect("the waiting poll").next_frame, None);

        rt.update(|state, _| {
            state.waiting = false;
            state.movies.clear();
            state.shows.clear();
            state.unwatched.clear();
        });
        rt.step_headless(0.0);
        assert_eq!(rt.next_wake(), None);
        assert!(rt.state.chosen.is_empty());
        assert!(rt.state.observations.last().expect("the empty poll").current.is_none());
        assert!(rt.find("hero-0").is_none());
        assert!(rt.find("current").is_none());
    }
}
