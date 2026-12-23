//!
//! This is a state/input/element harness, not a production queue panel or playback controller.
//! The shell supplies the current item, upcoming items, following item, and key mapping; core
//! owns queue order, advance/step-back history, and repeat/end decisions. Enter only records the
//! decision—carrying it out stays with the shell. Right/Left are fixture navigation keys, not a
//! proposed production binding. SyncPlay/cast queues and actual playback remain outside.

use jellyfin::models::BaseItemDto;
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::local_queue::{AfterEnd, LocalQueue};

/// Shell-owned current/following items around the shared local queue.
#[derive(Default)]
pub struct State {
    pub queue: LocalQueue,
    pub current: BaseItemDto,
    pub next: Option<BaseItemDto>,
    pub following: Option<BaseItemDto>,
    action: Option<String>,
}

impl State {
    /// Builds a fixture with core-owned upcoming order and shell-supplied current/following items.
    pub fn new(current: BaseItemDto, upcoming: Vec<BaseItemDto>, following: Option<BaseItemDto>) -> Self {
        let mut queue = LocalQueue::default();
        queue.start(upcoming.into());
        let next = queue.front().cloned().or_else(|| following.clone());
        Self {
            queue,
            current,
            next,
            following,
            action: None,
        }
    }

    /// The queue front wins; an offered following episode is the fallback, as in the app.
    fn follow_queue(&mut self) {
        let next = self.queue.front().cloned().or_else(|| self.following.clone());
        self.next = next;
    }

    /// Starts the queue's front in the fixture, letting core advance its history.
    fn advance_front(&mut self) -> bool {
        let Some(started) = self.queue.front().cloned() else {
            return false;
        };
        let previous = self.current.clone();
        if !self.queue.advance(&started, Some(&previous)) {
            return false;
        }
        self.current = started;
        self.follow_queue();
        self.action = None;
        true
    }

    /// Goes back through core's played history and puts the old current item first again.
    fn step_back(&mut self) -> bool {
        let current = self.current.clone();
        let Some(previous) = self.queue.step_back(&current) else {
            return false;
        };
        self.current = previous;
        self.follow_queue();
        self.action = None;
        true
    }

    /// Records core's end decision without carrying it out.
    fn finish(&mut self) {
        self.action = Some(match self.queue.after_end(&self.current, self.next.clone()) {
            AfterEnd::Replay => "replay".to_owned(),
            AfterEnd::Next(item) => format!("next-{}", item.id),
            AfterEnd::Restart(item) => format!("restart-{}", item.id),
            AfterEnd::Stop => "stop".to_owned(),
        });
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    page = page.child(text(state.current.name.as_str()).key(format!("current-{}", state.current.id)));
    if let Some(next) = &state.next {
        page = page.child(text(next.name.as_str()).key(format!("next-{}", next.id)));
    }
    for (index, item) in state.queue.upcoming().enumerate() {
        page = page.child(text(item.name.as_str()).key(format!("upcoming-{index}-{}", item.id)));
    }
    if let Some(item) = state.queue.last_played() {
        page = page.child(text(item.name.as_str()).key(format!("played-{}", item.id)));
    }
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    page
}

/// Right/Left/Enter are only fixture input mappings around the shared queue.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match event.key {
        Key::Right => state.advance_front(),
        Key::Left => state.step_back(),
        Key::Enter => {
            state.finish();
            true
        }
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune local queue harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::{RepeatMode, models::BaseItemDto};
    use rune::{Env, Mods};
    use serde_json::json;

    use super::*;

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(json!({ "Id": id, "Name": id })).expect("an item")
    }

    fn items(ids: &[&str]) -> Vec<BaseItemDto> {
        ids.iter().map(|id| item(id)).collect()
    }

    fn state(current: &str, upcoming: &[&str], following: Option<&str>) -> State {
        State::new(item(current), items(upcoming), following.map(item))
    }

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

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    #[test]
    fn navigation_keys_drive_core_advance_and_step_back_history() {
        let mut rt = runtime(state("a", &["b", "c"], Some("following")));
        assert_eq!(keys(&rt, "current-"), ["current-a"]);
        assert_eq!(keys(&rt, "next-"), ["next-b"], "the queue front beats the fallback");
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b", "upcoming-1-c"]);
        assert!(keys(&rt, "played-").is_empty());

        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "current-"), ["current-b"]);
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-c"]);
        assert_eq!(keys(&rt, "played-"), ["played-a"]);

        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "current-"), ["current-c"]);
        assert!(keys(&rt, "upcoming-").is_empty());
        assert_eq!(
            keys(&rt, "next-"),
            ["next-following"],
            "the fallback survives an empty queue"
        );
        assert_eq!(keys(&rt, "played-"), ["played-b"]);

        press(&mut rt, Key::Left);
        assert_eq!(keys(&rt, "current-"), ["current-b"]);
        assert_eq!(keys(&rt, "next-"), ["next-c"], "stepping back restores the queue front");
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-c"]);
        assert_eq!(keys(&rt, "played-"), ["played-a"]);

        press(&mut rt, Key::Left);
        assert_eq!(keys(&rt, "current-"), ["current-a"]);
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b", "upcoming-1-c"]);
        assert!(keys(&rt, "played-").is_empty());

        press(&mut rt, Key::Left);
        assert_eq!(keys(&rt, "current-"), ["current-a"], "the first item has no previous");
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b", "upcoming-1-c"]);
    }

    #[test]
    fn enter_projects_replay_and_next_without_mutating_the_queue() {
        let mut state = state("a", &["b", "c"], None);
        state.queue.repeat = RepeatMode::RepeatOne;
        let mut rt = runtime(state);
        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-replay"]);
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b", "upcoming-1-c"]);
        assert_eq!(keys(&rt, "current-"), ["current-a"]);

        rt.update(|state, _| state.queue.repeat = RepeatMode::default());
        redraw(&mut rt);
        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-next-b"]);
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b", "upcoming-1-c"]);
        assert_eq!(
            keys(&rt, "current-"),
            ["current-a"],
            "the fixture does not carry out Next"
        );
    }

    #[test]
    fn repeat_all_restarts_at_the_end_and_no_repeat_stops() {
        let mut queue_state = state("a", &["b", "c"], Some("following"));
        queue_state.queue.repeat = RepeatMode::RepeatAll;
        let mut rt = runtime(queue_state);
        press(&mut rt, Key::Right);
        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "current-"), ["current-c"]);
        assert!(keys(&rt, "upcoming-").is_empty());
        assert_eq!(keys(&rt, "next-"), ["next-following"]);

        press(&mut rt, Key::Enter);
        assert_eq!(
            keys(&rt, "action-"),
            ["action-restart-a"],
            "repeat all wraps before an offered following episode"
        );
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b", "upcoming-1-c"]);
        assert_eq!(
            keys(&rt, "current-"),
            ["current-c"],
            "the fixture does not carry out Restart"
        );
        assert!(keys(&rt, "played-").is_empty());

        let mut stop = runtime(state("solo", &[], None));
        press(&mut stop, Key::Enter);
        assert_eq!(keys(&stop, "action-"), ["action-stop"]);
        assert_eq!(keys(&stop, "current-"), ["current-solo"]);
        assert!(keys(&stop, "upcoming-").is_empty());
    }
}
