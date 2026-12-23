//! Headless Rune integration for the shared library jump-bar policy.
//!
//! This is a state/input/element harness, not a production jump bar or scrolling design. The shell
//! supplies names, the legal A–Z/# letter list, selected index, direction, and key mapping; core
//! owns article-aware name letters and jump targets. No server count or actual scroll occurs.

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::library_menu::{Jump, jump_target, letter_of};

/// Shell-owned jump-bar inputs.
#[derive(Default)]
pub struct State {
    pub names: Vec<String>,
    pub letters: Vec<char>,
    pub selected: usize,
    pub descending: bool,
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for (index, name) in state.names.iter().enumerate() {
        let letter = letter_of(name);
        page = page.child(text(name.as_str()).key(format!("name-{index}-{letter}")));
    }
    if let Some(letter) = state.letters.get(state.selected) {
        let (label, key) = match jump_target(*letter, state.descending) {
            Jump::Top => ("Top".to_owned(), "jump-top".to_owned()),
            Jump::Bottom => ("Bottom".to_owned(), "jump-bottom".to_owned()),
            Jump::After(next) => (format!("After {next}"), format!("jump-after-{next}")),
        };
        page = page.child(text(label.as_str()).key(key));
    }
    page
}

/// Direction and letter keys are shell mappings; core owns the resulting target.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    if state.letters.is_empty() {
        return false;
    }
    match event.key {
        Key::Right => {
            state.selected = state.selected.saturating_add(1).min(state.letters.len() - 1);
        }
        Key::Left => state.selected = state.selected.saturating_sub(1),
        Key::Down => state.descending = true,
        Key::Up => state.descending = false,
        _ => return false,
    }
    true
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune library jump bar harness",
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
    fn name_elements_use_core_article_aware_letters_in_order() {
        let rt = runtime(State {
            names: vec![
                "Amber Tide".into(),
                "the Matrix".into(),
                "An Unexpected Turn".into(),
                "A".into(),
                "Annie".into(),
                "2001: A Space Odyssey".into(),
                "Été".into(),
            ],
            ..State::default()
        });
        assert_eq!(
            keys(&rt, "name-"),
            [
                "name-0-A", "name-1-M", "name-2-U", "name-3-A", "name-4-A", "name-5-#", "name-6-#",
            ]
        );
    }

    #[test]
    fn letter_and_direction_keys_use_core_jump_targets() {
        let mut rt = runtime(State {
            letters: vec!['M', '#', 'Z'],
            selected: 0,
            descending: false,
            ..State::default()
        });
        assert_eq!(keys(&rt, "jump-"), ["jump-after-M"]);

        press(&mut rt, Key::Down);
        assert_eq!(keys(&rt, "jump-"), ["jump-after-N"]);
        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "jump-"), ["jump-bottom"]);
        press(&mut rt, Key::Up);
        assert_eq!(keys(&rt, "jump-"), ["jump-top"]);
        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "jump-"), ["jump-after-Z"]);
        press(&mut rt, Key::Down);
        assert_eq!(keys(&rt, "jump-"), ["jump-top"]);
        press(&mut rt, Key::Right);
        assert_eq!(rt.state.selected, 2);
        assert_eq!(keys(&rt, "jump-"), ["jump-top"]);
        press(&mut rt, Key::Left);
        assert_eq!(keys(&rt, "jump-"), ["jump-bottom"]);
    }

    #[test]
    fn shrinking_letters_drops_stale_targets_until_a_key_selects_validly() {
        let mut rt = runtime(State {
            letters: vec!['M', '#'],
            selected: 1,
            descending: false,
            ..State::default()
        });
        assert_eq!(keys(&rt, "jump-"), ["jump-top"]);

        rt.update(|state, _| state.letters.clear());
        redraw(&mut rt);
        assert!(keys(&rt, "jump-").is_empty());
        press(&mut rt, Key::Down);
        assert!(!rt.state.descending);
        assert!(keys(&rt, "jump-").is_empty());

        rt.update(|state, _| state.letters.push('M'));
        redraw(&mut rt);
        assert_eq!(rt.state.selected, 1);
        assert!(keys(&rt, "jump-").is_empty());
        press(&mut rt, Key::Left);
        assert_eq!(rt.state.selected, 0);
        assert_eq!(keys(&rt, "jump-"), ["jump-after-M"]);
    }
}
