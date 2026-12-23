//! Headless playback-end disposition harness.
//!
//! This is a state/input/element harness, not a production player or playback controller. The
//! shell supplies items, group/loaded/sleep/cast flags, and fixture key mappings; core owns
//! finished, lost-stream, and terminal dispositions. Enter/L/S/F only project those decisions
//! into elements—playback, reporting, timers, cast ownership, and group requests stay with the
//! shell and are not carried out here. The keys are fixture inputs, not proposed production bindings.

use jellyfin::models::BaseItemDto;
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::local_queue::LocalQueue;
use tabbyfin_core::playback::{
    FinishedDisposition, LostDisposition, TerminalDisposition, TerminalKind, finished_disposition, lost_disposition,
    terminal_disposition,
};

/// Shell-owned inputs around the shared playback-end policies.
#[derive(Default)]
pub struct State {
    pub queue: LocalQueue,
    pub current: BaseItemDto,
    pub next: Option<BaseItemDto>,
    pub group_item: Option<String>,
    pub group_loaded: Option<String>,
    pub held: bool,
    pub cast_owns_player: bool,
    pub attempt: usize,
    action: Option<String>,
}

impl State {
    /// Builds a fixture with a core-owned queue and shell-supplied current/next items.
    pub fn new(current: BaseItemDto, upcoming: Vec<BaseItemDto>, next: Option<BaseItemDto>) -> Self {
        let mut queue = LocalQueue::default();
        queue.start(upcoming.into());
        Self {
            queue,
            current,
            next,
            group_item: None,
            group_loaded: None,
            held: false,
            cast_owns_player: false,
            attempt: 0,
            action: None,
        }
    }

    /// Projects core's finished disposition without carrying it out.
    fn finish(&mut self) {
        let cast_owns_player = self.cast_owns_player;
        let next = self.next.clone();
        let disposition = finished_disposition(
            self.group_item.as_deref(),
            self.held,
            || cast_owns_player,
            &mut self.queue,
            &self.current,
            next,
        );
        self.action = Some(match disposition {
            FinishedDisposition::GroupFinished(group_item) => format!("group-finished-{group_item}"),
            FinishedDisposition::Replay => "replay".to_owned(),
            FinishedDisposition::Next(item) => format!("next-{}", item.id),
            FinishedDisposition::Restart(item) => format!("restart-{}", item.id),
            FinishedDisposition::KeepPlayer => "keep-player".to_owned(),
            FinishedDisposition::Ended => "ended".to_owned(),
        });
    }

    /// Projects core's lost-stream disposition without reconnecting or reporting failure.
    fn lose(&mut self) {
        self.action = Some(match lost_disposition(self.group_item.is_some(), self.attempt) {
            LostDisposition::Reconnect(delay) => format!("reconnect-{}", delay.as_secs()),
            LostDisposition::GiveUp => "give-up".to_owned(),
        });
    }

    /// Projects core's terminal disposition without ending playback or leaving a group.
    fn terminal(&mut self, kind: TerminalKind) {
        let cast_owns_player = self.cast_owns_player;
        let disposition = terminal_disposition(kind, self.group_item.as_deref(), self.group_loaded.as_deref(), || {
            cast_owns_player
        });
        self.action = Some(match disposition {
            TerminalDisposition::KeepPlayer => "keep-player".to_owned(),
            TerminalDisposition::Ended => "ended".to_owned(),
            TerminalDisposition::GroupFailed(group_item) => format!("group-failed-{group_item}"),
        });
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    page = page.child(text(state.current.name.as_str()).key(format!("current-{}", state.current.id)));
    if let Some(group_item) = &state.group_item {
        page = page.child(text(group_item.as_str()).key(format!("group-{group_item}")));
    }
    if let Some(group_loaded) = &state.group_loaded {
        page = page.child(text(group_loaded.as_str()).key(format!("loaded-{group_loaded}")));
    }
    for (index, item) in state.queue.upcoming().enumerate() {
        page = page.child(text(item.name.as_str()).key(format!("upcoming-{index}-{}", item.id)));
    }
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    page
}

/// Enter/L/S/F are only fixture input mappings around the shared end policies.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Enter => {
            state.finish();
            true
        }
        Key::Text(text) if text == "l" => {
            state.lose();
            true
        }
        Key::Text(text) if text == "s" => {
            state.terminal(TerminalKind::Stopped);
            true
        }
        Key::Text(text) if text == "f" => {
            state.terminal(TerminalKind::Failed);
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
            "Tabbyfin Rune playback end harness",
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

    fn state(current: &str, upcoming: &[&str], next: Option<&str>) -> State {
        State::new(item(current), items(upcoming), next.map(item))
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
    fn enter_projects_group_replay_next_and_restart_before_cast() {
        let mut grouped = state("a", &["b", "c"], Some("b"));
        grouped.group_item = Some("entry".into());
        grouped.queue.repeat = RepeatMode::RepeatOne;
        grouped.cast_owns_player = true;
        let mut rt = runtime(grouped);
        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-group-finished-entry"]);
        assert_eq!(keys(&rt, "group-"), ["group-entry"]);
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b", "upcoming-1-c"]);

        let mut replay = state("a", &["b", "c"], Some("b"));
        replay.queue.repeat = RepeatMode::RepeatOne;
        replay.cast_owns_player = true;
        let mut rt = runtime(replay);
        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-replay"]);
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b", "upcoming-1-c"]);

        rt.update(|state, _| state.queue.repeat = RepeatMode::default());
        redraw(&mut rt);
        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-next-b"]);
        assert_eq!(keys(&rt, "current-"), ["current-a"], "Next is not carried out");
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b", "upcoming-1-c"]);

        let mut restart = state("a", &["b"], Some("following"));
        restart.queue.repeat = RepeatMode::RepeatAll;
        restart.cast_owns_player = true;
        let previous = restart.current.clone();
        let started = restart.queue.front().cloned().expect("the queue front");
        assert!(restart.queue.advance(&started, Some(&previous)));
        restart.current = started;
        let mut rt = runtime(restart);
        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-restart-a"]);
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b"]);
        assert_eq!(keys(&rt, "current-"), ["current-b"], "Restart is not carried out");
    }

    #[test]
    fn held_and_stopped_finishes_project_cast_or_ended() {
        let mut held = state("a", &["b"], Some("b"));
        held.held = true;
        held.queue.repeat = RepeatMode::RepeatOne;
        let mut rt = runtime(held);
        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-ended"], "the hold suppresses Replay");
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b"]);

        rt.update(|state, _| state.cast_owns_player = true);
        redraw(&mut rt);
        press(&mut rt, Key::Enter);
        assert_eq!(keys(&rt, "action-"), ["action-keep-player"]);
        assert_eq!(keys(&rt, "upcoming-"), ["upcoming-0-b"]);

        let mut stopped = runtime(state("solo", &[], None));
        press(&mut stopped, Key::Enter);
        assert_eq!(keys(&stopped, "action-"), ["action-ended"]);
        stopped.update(|state, _| state.cast_owns_player = true);
        redraw(&mut stopped);
        press(&mut stopped, Key::Enter);
        assert_eq!(keys(&stopped, "action-"), ["action-keep-player"]);
        assert_eq!(keys(&stopped, "current-"), ["current-solo"]);
    }

    #[test]
    fn stop_input_checks_cast_and_ignores_loaded_group_failure() {
        let mut stopped = state("a", &[], None);
        stopped.group_item = Some("entry".into());
        stopped.group_loaded = Some("entry".into());
        let mut rt = runtime(stopped);
        press(&mut rt, Key::Text("s".to_owned()));
        assert_eq!(keys(&rt, "action-"), ["action-ended"]);
        assert_eq!(keys(&rt, "group-"), ["group-entry"]);
        assert_eq!(keys(&rt, "loaded-"), ["loaded-entry"]);

        rt.update(|state, _| state.cast_owns_player = true);
        redraw(&mut rt);
        press(&mut rt, Key::Text("s".to_owned()));
        assert_eq!(keys(&rt, "action-"), ["action-keep-player"]);
    }

    #[test]
    fn failure_input_skips_cast_and_requires_the_loaded_entry() {
        let mut failed = state("a", &[], None);
        failed.group_item = Some("entry".into());
        failed.group_loaded = Some("other".into());
        failed.cast_owns_player = true;
        let mut rt = runtime(failed);
        press(&mut rt, Key::Text("f".to_owned()));
        assert_eq!(
            keys(&rt, "action-"),
            ["action-ended"],
            "cast is not consulted and another loaded entry does not leave"
        );
        assert_eq!(keys(&rt, "loaded-"), ["loaded-other"]);

        rt.update(|state, _| state.group_loaded = Some("entry".into()));
        redraw(&mut rt);
        press(&mut rt, Key::Text("f".to_owned()));
        assert_eq!(keys(&rt, "action-"), ["action-group-failed-entry"]);
        assert_eq!(keys(&rt, "loaded-"), ["loaded-entry"]);

        rt.update(|state, _| state.group_item = None);
        redraw(&mut rt);
        press(&mut rt, Key::Text("f".to_owned()));
        assert_eq!(keys(&rt, "action-"), ["action-ended"]);
    }

    #[test]
    fn loss_input_projects_reconnect_delays_and_give_up() {
        let mut rt = runtime(state("a", &[], None));
        for (attempt, expected) in [
            (0, "action-reconnect-2"),
            (1, "action-reconnect-5"),
            (2, "action-reconnect-10"),
            (3, "action-give-up"),
            (usize::MAX, "action-give-up"),
        ] {
            rt.update(|state, _| state.attempt = attempt);
            press(&mut rt, Key::Text("l".to_owned()));
            assert_eq!(keys(&rt, "action-"), [expected], "attempt {attempt}");
            assert_eq!(keys(&rt, "current-"), ["current-a"]);
        }

        rt.update(|state, _| {
            state.attempt = 0;
            state.group_item = Some("entry".into());
        });
        press(&mut rt, Key::Text("l".to_owned()));
        assert_eq!(keys(&rt, "action-"), ["action-give-up"]);
        assert_eq!(keys(&rt, "group-"), ["group-entry"]);
    }
}
