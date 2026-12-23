//! Headless Rune integration for the shared image-cache memory-eviction policy.
//!
//! This is a state/element harness, not a production image cache. The shell supplies IDs, values,
//! byte sizes, and logical timestamps; core `Lru` owns recency, accounting, and eviction. Rune owns
//! the element tree, which includes only entries still retained by core. No image is decoded or
//! fetched, and no GPU texture or wall-clock pacing is involved.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use rune::{AppSpec, Cx, El, col, text};
use tabbyfin_core::images::Lru;

/// Shell-owned source IDs and eviction observations around the shared core cache.
pub struct State {
    cache: Lru<String, String>,
    ids: BTreeSet<String>,
    epoch: Instant,
    evicted: Vec<String>,
}

impl Default for State {
    fn default() -> Self {
        Self::with_limit(100, usize::MAX)
    }
}

impl State {
    pub fn with_limit(budget: usize, max_entries: usize) -> Self {
        Self {
            cache: Lru::with_limit(budget, max_entries),
            ids: BTreeSet::new(),
            epoch: Instant::now(),
            evicted: Vec::new(),
        }
    }

    fn at(&self, clock: f64) -> Instant {
        self.epoch + Duration::from_secs_f64(clock.max(0.0))
    }

    /// Inserts one shell value at a logical timestamp and records core's evicted values.
    pub fn insert(&mut self, id: &str, size: usize, clock: f64) {
        self.ids.insert(id.to_owned());
        let now = self.at(clock);
        let evicted = self.cache.insert_at(id.to_owned(), id.to_owned(), size, now);
        self.evicted.extend(evicted);
    }

    /// Marks an entry used at a logical timestamp, returning whether core retained it.
    pub fn touch(&mut self, id: &str, clock: f64) -> bool {
        let now = self.at(clock);
        self.cache.get_at(id, now).is_some()
    }

    /// Runs core's eviction policy at a logical timestamp and records what it returns.
    pub fn trim(&mut self, clock: f64) {
        let now = self.at(clock);
        let evicted = self.cache.trim(now);
        self.evicted.extend(evicted);
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for id in &state.ids {
        // A view read must not make an image recently used; core's `peek` is deliberately used.
        if state.cache.peek(id.as_str()).is_some() {
            page = page.child(text(id.as_str()).key(format!("cached-{id}")));
        }
    }
    page
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::new(
        "Tabbyfin Rune image cache harness",
        (320.0, 240.0),
        State::default,
        view,
    )
}

#[cfg(test)]
mod tests {
    use rune::Env;

    use super::*;

    fn runtime(state: State) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(state)
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn redraw(rt: &mut rune::Runtime<State>) {
        rt.step_headless(0.0);
    }

    #[track_caller]
    fn assert_elements(rt: &rune::Runtime<State>, retained: &[&str]) {
        for id in ["a", "b", "c"] {
            assert_eq!(
                rt.find(&format!("cached-{id}")).is_some(),
                retained.contains(&id),
                "unexpected element state for {id}"
            );
        }
    }

    #[test]
    fn touched_lru_eviction_updates_the_real_element_tree() {
        let mut rt = runtime(State::default());
        rt.update(|state, _| {
            state.insert("a", 40, 0.0);
            state.insert("b", 40, 1.0);
            assert!(state.touch("a", 2.0));
            state.insert("c", 40, 60.0);
        });
        redraw(&mut rt);

        assert_eq!(rt.state.evicted, ["b"]);
        assert_eq!(rt.state.cache.total(), 80);
        assert_elements(&rt, &["a", "c"]);
    }

    #[test]
    fn recent_overflow_waits_then_an_explicit_trim_updates_the_elements() {
        let mut rt = runtime(State::default());
        rt.update(|state, _| {
            state.insert("a", 80, 0.0);
            state.insert("b", 80, 5.0);
        });
        redraw(&mut rt);

        assert!(rt.state.evicted.is_empty());
        assert_eq!(rt.state.cache.total(), 160);
        assert!(rt.state.cache.over_budget());
        assert_elements(&rt, &["a", "b"]);

        rt.update(|state, _| state.trim(20.0));
        redraw(&mut rt);
        assert_eq!(rt.state.evicted, ["a"]);
        assert_eq!(rt.state.cache.total(), 80);
        assert!(!rt.state.cache.over_budget());
        assert_elements(&rt, &["b"]);
    }

    #[test]
    fn the_count_cap_evicts_recent_entries_from_the_real_element_tree() {
        let mut rt = runtime(State::with_limit(usize::MAX, 2));
        rt.update(|state, _| {
            state.insert("a", 1, 0.0);
            state.insert("b", 1, 1.0);
        });
        redraw(&mut rt);
        assert_elements(&rt, &["a", "b"]);

        rt.update(|state, _| state.insert("c", 1, 2.0));
        redraw(&mut rt);
        assert_eq!(rt.state.evicted, ["a"]);
        assert_eq!(rt.state.cache.len(), 2);
        assert_elements(&rt, &["b", "c"]);
    }
}
