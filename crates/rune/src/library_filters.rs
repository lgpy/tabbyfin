//! Headless Rune integration for the shared library value-filter policy.
//!
//! This is a state/input/element harness, not a production popover or visual design. The shell
//! supplies the persisted view, offered values, search, and key mapping; core owns marks, cycling,
//! release, matching, and chosen ordering. Element keys expose those core results for inspection.

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::config::LibraryView;
use tabbyfin_core::library::{FilterValues, Mark, ValueKind, chosen, cycle, mark, matching, set_off};

/// Shell-owned filter inputs. Tests and other shells can replace them between frames.
pub struct State {
    pub view: LibraryView,
    pub values: FilterValues,
    pub search: String,
    pub kind: ValueKind,
    pub value: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            view: LibraryView::default(),
            values: FilterValues::default(),
            search: String::new(),
            kind: ValueKind::Genre,
            value: String::new(),
        }
    }
}

fn kind_key(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Genre => "genre",
        ValueKind::Tag => "tag",
    }
}

fn mark_key(mark: Mark) -> &'static str {
    match mark {
        Mark::Off => "off",
        Mark::Included => "included",
        Mark::Excluded => "excluded",
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    if !state.value.is_empty() {
        let mark = mark(&state.view, state.kind, &state.value);
        page = page.child(text(state.value.as_str()).key(format!("current-{}", mark_key(mark))));
    }
    for (kind, value, mark) in chosen(&state.view) {
        page = page.child(text(value.as_str()).key(format!("chosen-{}-{}-{value}", kind_key(kind), mark_key(mark))));
    }
    for (kind, value) in matching(&state.values, &state.search) {
        page = page.child(text(value.as_str()).key(format!("match-{}-{value}", kind_key(kind))));
    }
    page
}

/// Right and Left are only shell key mappings; core owns the resulting filter state.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    if state.value.is_empty() {
        return false;
    }
    match event.key {
        Key::Right => cycle(&mut state.view, state.kind, &state.value),
        Key::Left => set_off(&mut state.view, state.kind, &state.value),
        _ => return false,
    }
    true
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune library filters harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods};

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
    fn shell_keys_drive_core_cycling_and_release_through_real_elements() {
        let mut rt = runtime(State {
            value: "Drama".into(),
            ..State::default()
        });
        assert_eq!(keys(&rt, "current-"), ["current-off"]);

        press(&mut rt, Key::Right);
        assert_eq!(rt.state.view.genres, ["Drama"]);
        assert_eq!(keys(&rt, "current-"), ["current-included"]);

        press(&mut rt, Key::Right);
        assert!(rt.state.view.genres.is_empty());
        assert_eq!(rt.state.view.exclude_genres, ["Drama"]);
        assert_eq!(keys(&rt, "current-"), ["current-excluded"]);

        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "current-"), ["current-off"]);
        assert!(keys(&rt, "chosen-").is_empty());

        press(&mut rt, Key::Right);
        press(&mut rt, Key::Left);
        assert_eq!(keys(&rt, "current-"), ["current-off"]);
        assert!(rt.state.view.genres.is_empty() && rt.state.view.exclude_genres.is_empty());
    }

    #[test]
    fn search_elements_follow_core_matching_and_offered_order() {
        let mut rt = runtime(State {
            values: FilterValues {
                genres: vec!["Comedy".into(), "Documentary".into()],
                tags: vec!["test pattern".into(), "multi-version".into()],
                ratings: Vec::new(),
            },
            search: " PATT ".into(),
            ..State::default()
        });
        assert_eq!(keys(&rt, "match-"), ["match-tag-test pattern"]);

        rt.update(|state, _| state.search = "do".into());
        redraw(&mut rt);
        assert_eq!(keys(&rt, "match-"), ["match-genre-Documentary"]);

        rt.update(|state, _| state.search.clear());
        redraw(&mut rt);
        assert_eq!(
            keys(&rt, "match-"),
            [
                "match-genre-Comedy",
                "match-genre-Documentary",
                "match-tag-test pattern",
                "match-tag-multi-version",
            ]
        );
    }

    #[test]
    fn chosen_elements_keep_core_include_exclude_and_kind_order() {
        let rt = runtime(State {
            view: LibraryView {
                genres: vec!["Comedy".into(), "Drama".into()],
                tags: vec!["Kids".into()],
                exclude_genres: vec!["Horror".into()],
                exclude_tags: vec!["4K".into(), "Remake".into()],
                ..LibraryView::default()
            },
            ..State::default()
        });
        assert_eq!(
            keys(&rt, "chosen-"),
            [
                "chosen-genre-included-Comedy",
                "chosen-genre-included-Drama",
                "chosen-tag-included-Kids",
                "chosen-genre-excluded-Horror",
                "chosen-tag-excluded-4K",
                "chosen-tag-excluded-Remake",
            ]
        );
    }
}
