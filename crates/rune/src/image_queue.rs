//! Headless Rune integration for the shared image-load queue policy.
//!
//! This is a scheduling/element harness, not a production image loader. The shell supplies
//! cache-miss wants, logical timestamps, load slots, and completions; core `next_load` owns
//! newest-first selection and stale draining. A real Rune poll drives the same pump seam as the
//! app, and elements represent only queued/loading work. No request, decode, or GPU texture runs.

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use rune::{AppSpec, Cx, El, Tx, col, text};
use tabbyfin_core::images::next_load;

/// One poll's shell observations after core has made every queue decision.
#[derive(Debug, Default, PartialEq)]
pub struct Observation {
    pub started: Vec<String>,
    pub stale: Vec<String>,
}

/// Shell-owned queue/loading state around the shared core selection policy.
pub struct State {
    queue: HashMap<String, Instant>,
    newest: Instant,
    epoch: Instant,
    ids: BTreeSet<String>,
    loading: BTreeSet<String>,
    running: usize,
    max_loads: usize,
    observations: Vec<Observation>,
}

impl Default for State {
    fn default() -> Self {
        Self::with_load_slots(1)
    }
}

impl State {
    pub fn with_load_slots(max_loads: usize) -> Self {
        let epoch = Instant::now();
        Self {
            queue: HashMap::new(),
            newest: epoch,
            epoch,
            ids: BTreeSet::new(),
            loading: BTreeSet::new(),
            running: 0,
            max_loads,
            observations: Vec::new(),
        }
    }

    fn at(&self, clock: f64) -> Instant {
        self.epoch + Duration::from_secs_f64(clock.max(0.0))
    }

    /// Records one cache-miss want at a shell-supplied logical timestamp.
    pub fn want(&mut self, id: &str, clock: f64) {
        self.ids.insert(id.to_owned());
        let now = self.at(clock);
        self.newest = now;
        self.queue.insert(id.to_owned(), now);
    }

    /// Completes one shell load, freeing its slot. The fixture requires it to have been loading.
    pub fn complete(&mut self, id: &str) {
        assert!(self.loading.remove(id), "{id} was not loading");
        self.running -= 1;
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for id in &state.ids {
        if state.queue.contains_key(id.as_str()) || state.loading.contains(id.as_str()) {
            page = page.child(text(id.as_str()).key(format!("image-{id}")));
        }
    }
    page
}

/// Maps core's queue decisions through the shell's load-slot gate on a real Rune poll.
fn poll(state: &mut State, _: f64, _: &mut Tx) -> bool {
    let mut observation = Observation::default();
    while state.running < state.max_loads {
        let (next, stale) = next_load(&mut state.queue, state.newest);
        observation.stale.extend(stale);
        let Some(id) = next else { break };
        state.running += 1;
        state.loading.insert(id.clone());
        observation.started.push(id);
    }
    state.observations.push(observation);
    false
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        poll: Some(poll),
        ..AppSpec::new(
            "Tabbyfin Rune image queue harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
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

    #[track_caller]
    fn observation(rt: &rune::Runtime<State>) -> &Observation {
        rt.state.observations.last().expect("a poll observation")
    }

    #[test]
    fn newest_work_starts_first_then_completion_admits_the_next() {
        let mut state = State::with_load_slots(1);
        state.want("old", 0.0);
        state.want("new", 0.01);
        let mut rt = runtime(state);

        assert_eq!(observation(&rt).started, ["new"]);
        assert!(observation(&rt).stale.is_empty());
        assert_eq!(rt.state.running, 1);
        assert!(rt.find("image-old").is_some());
        assert!(rt.find("image-new").is_some());

        rt.update(|state, _| state.complete("new"));
        rt.step_headless(0.0);
        assert_eq!(observation(&rt).started, ["old"]);
        assert_eq!(rt.state.running, 1);
        assert!(rt.find("image-new").is_none());
        assert!(rt.find("image-old").is_some());
    }

    #[test]
    fn a_full_shell_leaves_fresh_work_queued_without_dropping_it() {
        let mut state = State::with_load_slots(1);
        state.want("old", 0.0);
        state.want("new", 0.01);
        let mut rt = runtime(state);
        assert_eq!(observation(&rt).started, ["new"]);
        let polls = rt.state.observations.len();

        rt.step_headless(0.0);
        assert_eq!(rt.state.observations.len(), polls + 1);
        assert!(observation(&rt).started.is_empty());
        assert!(observation(&rt).stale.is_empty());
        assert_eq!(rt.state.running, 1);
        assert!(rt.state.queue.contains_key("old"));
        assert!(rt.find("image-old").is_some());
        assert!(rt.find("image-new").is_some());
    }

    #[test]
    fn stale_work_drains_without_starting_and_removes_its_element() {
        let mut state = State::with_load_slots(2);
        state.want("gone", 0.0);
        state.want("visible", 0.1);
        let rt = runtime(state);

        assert_eq!(observation(&rt).started, ["visible"]);
        assert_eq!(observation(&rt).stale, ["gone"]);
        assert_eq!(rt.state.running, 1);
        assert!(rt.state.queue.is_empty());
        assert!(rt.find("image-visible").is_some());
        assert!(rt.find("image-gone").is_none());
    }
}
