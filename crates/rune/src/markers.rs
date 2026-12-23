//!
//! This is a state/input/element harness, not a production player or chapter/skip design. The
//! shell supplies parsed chapters/segments, position, actions, and playback flags; core owns
//! chapter navigation and skip decisions. Rune exposes those results as elements and maps only
//! PageUp/PageDown to chapter seeks. Wire parsing, labels, actual player commands, and up-next
//! presentation stay outside this fixture.

use std::cell::Cell;
use std::time::Duration;

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::markers::{
    Chapter, Segment, SegmentKind, SkipActions, auto_skippable, current_chapter, next_chapter, prev_chapter, skippable,
};

/// Shell-owned marker and playback inputs, plus observations inspected by the tests.
#[derive(Default)]
pub struct State {
    pub chapters: Vec<Chapter>,
    pub segments: Vec<Segment>,
    pub position: Duration,
    pub actions: SkipActions,
    pub loading: bool,
    pub position_known: bool,
    pub up_next_showing: bool,
    up_next_calls: Cell<usize>,
    seeks: Vec<Duration>,
}

fn kind_key(kind: SegmentKind) -> &'static str {
    match kind {
        SegmentKind::Intro => "intro",
        SegmentKind::Recap => "recap",
        SegmentKind::Preview => "preview",
        SegmentKind::Commercial => "commercial",
        SegmentKind::Outro => "outro",
    }
}

fn segment_key(prefix: &str, segment: Segment) -> String {
    format!("{prefix}-{}-{}", kind_key(segment.kind), segment.end.as_secs())
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    if let Some(chapter) = current_chapter(&state.chapters, state.position) {
        page = page.child(text(chapter.name.as_deref().unwrap_or("chapter")).key(format!("current-{}", chapter.index)));
    }
    if let Some(start) = next_chapter(&state.chapters, state.position) {
        page = page.child(text(start.as_secs().to_string()).key(format!("next-{}", start.as_secs())));
    }
    if let Some(start) = prev_chapter(&state.chapters, state.position) {
        page = page.child(text(start.as_secs().to_string()).key(format!("prev-{}", start.as_secs())));
    }
    if let Some(segment) = skippable(&state.segments, state.position, &state.actions, || {
        state.up_next_calls.set(state.up_next_calls.get() + 1);
        state.up_next_showing
    }) {
        page = page.child(text("skip").key(segment_key("skip", segment)));
    }
    if let Some(segment) = auto_skippable(
        &state.segments,
        state.position,
        &state.actions,
        state.loading,
        state.position_known,
    ) {
        page = page.child(text("auto skip").key(segment_key("auto", segment)));
    }
    page
}

/// PageUp/PageDown are shell key mappings; core chooses the target and the fixture records it.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    let target = match event.key {
        Key::PageDown => next_chapter(&state.chapters, state.position),
        Key::PageUp => prev_chapter(&state.chapters, state.position),
        _ => return false,
    };
    let Some(target) = target else {
        return false;
    };
    state.position = target;
    state.seeks.push(target);
    true
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new("Tabbyfin Rune markers harness", (320.0, 240.0), State::default, view)
    }
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods};
    use tabbyfin_core::markers::SkipAction;

    use super::*;

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn chapter(index: usize, start: u64, name: &str) -> Chapter {
        Chapter {
            start: secs(start),
            name: Some(name.into()),
            image_tag: None,
            index,
        }
    }

    fn segment(kind: SegmentKind, start: u64, end: u64) -> Segment {
        Segment {
            kind,
            start: secs(start),
            end: secs(end),
        }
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
    fn chapter_keys_and_elements_use_core_navigation() {
        let mut rt = runtime(State {
            chapters: vec![
                chapter(0, 0, "Intro"),
                chapter(1, 10, "Episode"),
                chapter(2, 45, "Credits"),
            ],
            position: secs(3),
            ..State::default()
        });
        assert_eq!(keys(&rt, "current-"), ["current-0"]);
        assert_eq!(keys(&rt, "next-"), ["next-10"]);
        assert_eq!(keys(&rt, "prev-"), ["prev-0"]);

        press(&mut rt, Key::PageDown);
        assert_eq!(rt.state.seeks, [secs(10)]);
        assert_eq!(keys(&rt, "current-"), ["current-1"]);
        assert_eq!(keys(&rt, "next-"), ["next-45"]);
        assert_eq!(keys(&rt, "prev-"), ["prev-0"]);

        press(&mut rt, Key::PageDown);
        assert_eq!(rt.state.seeks, [secs(10), secs(45)]);
        assert_eq!(keys(&rt, "current-"), ["current-2"]);
        assert!(keys(&rt, "next-").is_empty());
        assert_eq!(keys(&rt, "prev-"), ["prev-10"]);

        press(&mut rt, Key::PageUp);
        assert_eq!(rt.state.seeks, [secs(10), secs(45), secs(10)]);
        assert_eq!(keys(&rt, "current-"), ["current-1"]);
        assert_eq!(keys(&rt, "next-"), ["next-45"]);

        rt.update(|state, _| state.position = secs(50));
        redraw(&mut rt);
        press(&mut rt, Key::PageDown);
        assert_eq!(rt.state.seeks.len(), 3, "the last chapter has no next target");
    }

    #[test]
    fn skip_elements_preserve_up_next_and_last_second_guards() {
        let mut actions = SkipActions::default();
        actions.set(SegmentKind::Outro, Some(SkipAction::Ask));
        let mut rt = runtime(State {
            segments: vec![segment(SegmentKind::Intro, 0, 10), segment(SegmentKind::Outro, 20, 30)],
            position: secs(2),
            actions,
            up_next_showing: true,
            ..State::default()
        });
        assert_eq!(keys(&rt, "skip-"), ["skip-intro-10"]);
        assert_eq!(rt.state.up_next_calls.get(), 0, "an intro does not evaluate up-next");

        rt.update(|state, _| state.position = secs(22));
        redraw(&mut rt);
        assert!(keys(&rt, "skip-").is_empty());
        assert_eq!(rt.state.up_next_calls.get(), 1);

        rt.update(|state, _| state.up_next_showing = false);
        redraw(&mut rt);
        assert_eq!(keys(&rt, "skip-"), ["skip-outro-30"]);
        assert_eq!(rt.state.up_next_calls.get(), 2);

        rt.update(|state, _| state.actions.set(SegmentKind::Outro, Some(SkipAction::Off)));
        redraw(&mut rt);
        assert!(keys(&rt, "skip-").is_empty());
        assert_eq!(
            rt.state.up_next_calls.get(),
            2,
            "an absent segment does not evaluate up-next"
        );

        rt.update(|state, _| {
            state.actions.set(SegmentKind::Outro, Some(SkipAction::Ask));
            state.position = secs(29);
        });
        redraw(&mut rt);
        assert!(keys(&rt, "skip-").is_empty(), "the last second is not skippable");
        assert_eq!(rt.state.up_next_calls.get(), 2);
    }

    #[test]
    fn automatic_skip_waits_for_a_known_position_and_separates_ask() {
        let mut actions = SkipActions::default();
        actions.set(SegmentKind::Intro, Some(SkipAction::Skip));
        let mut rt = runtime(State {
            segments: vec![segment(SegmentKind::Intro, 10, 20)],
            position: secs(12),
            actions,
            loading: true,
            position_known: true,
            ..State::default()
        });
        assert!(keys(&rt, "auto-").is_empty(), "loading suppresses automatic skip");

        rt.update(|state, _| {
            state.loading = false;
            state.position_known = false;
        });
        redraw(&mut rt);
        assert!(
            keys(&rt, "auto-").is_empty(),
            "an unknown position suppresses automatic skip"
        );

        rt.update(|state, _| state.position_known = true);
        redraw(&mut rt);
        assert_eq!(keys(&rt, "auto-"), ["auto-intro-20"]);

        rt.update(|state, _| state.position = secs(19));
        redraw(&mut rt);
        assert!(
            keys(&rt, "auto-").is_empty(),
            "the last second is not automatically skipped"
        );

        rt.update(|state, _| {
            state.position = secs(12);
            state.actions.set(SegmentKind::Intro, Some(SkipAction::Ask));
        });
        redraw(&mut rt);
        assert!(keys(&rt, "auto-").is_empty());
        assert_eq!(
            keys(&rt, "skip-"),
            ["skip-intro-20"],
            "Ask moves the same segment to the button"
        );
    }
}
