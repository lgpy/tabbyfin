//! Headless Rune integration for the shared library menu/year policy.
//!
//! These are independent state/input/element fixtures, not production menus or visual designs.
//! Shells own values, selected indices, and key mapping; core owns menu choice, year/decade keys,
//! and decade coverage. Jump-bar letters and targets are deliberately a separate harness.

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::library_menu::{menu_choice, year_choices, years_of};

/// Shell-owned state for the independent "any, then values" menu fixture.
#[derive(Default)]
pub struct MenuState {
    pub values: Vec<String>,
    pub index: i32,
}

fn menu_view(state: &MenuState, _: &mut Cx<MenuState>) -> El {
    match menu_choice(&state.values, state.index) {
        Some(value) => text(value.as_str()).key(format!("choice-value-{value}")),
        None => text("Any").key("choice-any"),
    }
}

fn menu_key(state: &mut MenuState, event: &KeyEvent, _: &mut Tx) -> bool {
    match event.key {
        Key::Right => state.index = state.index.saturating_add(1),
        Key::Left => state.index = state.index.saturating_sub(1),
        _ => return false,
    }
    true
}

/// The independent value-menu app specification.
pub fn menu_spec() -> AppSpec<MenuState> {
    AppSpec::<MenuState> {
        on_key: Some(menu_key),
        ..AppSpec::new(
            "Tabbyfin Rune library value menu harness",
            (320.0, 240.0),
            MenuState::default,
            menu_view,
        )
    }
}

/// Shell-owned state for the independent year-menu fixture.
#[derive(Default)]
pub struct YearState {
    pub years: Vec<i32>,
    pub selected: usize,
}

fn year_view(state: &YearState, _: &mut Cx<YearState>) -> El {
    let mut page = col();
    let choices = year_choices(&state.years);
    for (index, key) in choices.iter().enumerate() {
        page = page.child(text(key.as_str()).key(format!("year-{index}-{key}")));
    }
    if let Some(key) = choices.get(state.selected) {
        for year in years_of(key) {
            page = page.child(text(year.to_string()).key(format!("cover-{year}")));
        }
    }
    page
}

fn year_key(state: &mut YearState, event: &KeyEvent, _: &mut Tx) -> bool {
    let len = year_choices(&state.years).len();
    if len == 0 {
        return false;
    }
    match event.key {
        Key::Down => state.selected = state.selected.saturating_add(1).min(len - 1),
        Key::Up => state.selected = state.selected.saturating_sub(1),
        _ => return false,
    }
    true
}

/// The independent year-menu app specification.
pub fn year_spec() -> AppSpec<YearState> {
    AppSpec::<YearState> {
        on_key: Some(year_key),
        ..AppSpec::new(
            "Tabbyfin Rune library year menu harness",
            (320.0, 240.0),
            YearState::default,
            year_view,
        )
    }
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods};

    use super::*;

    fn runtime<S: 'static>(spec: AppSpec<S>, state: S) -> rune::Runtime<S> {
        let mut rt = spec
            .with_state(state)
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn redraw<S: 'static>(rt: &mut rune::Runtime<S>) {
        rt.step_headless(0.0);
    }

    fn press<S: 'static>(rt: &mut rune::Runtime<S>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn keys<S: 'static>(rt: &rune::Runtime<S>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    #[test]
    fn menu_keys_use_core_choice_and_any_for_invalid_indices() {
        let mut rt = runtime(
            menu_spec(),
            MenuState {
                values: vec!["Comedy".into(), "Drama".into()],
                index: 0,
            },
        );
        assert_eq!(keys(&rt, "choice-"), ["choice-any"]);

        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "choice-"), ["choice-value-Comedy"]);
        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "choice-"), ["choice-value-Drama"]);
        press(&mut rt, Key::Right);
        assert_eq!(keys(&rt, "choice-"), ["choice-any"]);
        press(&mut rt, Key::Left);
        assert_eq!(keys(&rt, "choice-"), ["choice-value-Drama"]);

        rt.update(|state, _| state.index = i32::MIN);
        redraw(&mut rt);
        assert_eq!(keys(&rt, "choice-"), ["choice-any"]);
        press(&mut rt, Key::Right);
        assert_eq!(rt.state.index, i32::MIN + 1);
        assert_eq!(keys(&rt, "choice-"), ["choice-any"]);
    }

    #[test]
    fn year_elements_keep_core_order_and_decade_coverage() {
        let mut rt = runtime(
            year_spec(),
            YearState {
                years: vec![2024, 1999, 2025, 2024],
                selected: 0,
            },
        );
        assert_eq!(
            keys(&rt, "year-"),
            ["year-0-2020s", "year-1-2025", "year-2-2024", "year-3-1999"]
        );
        let decade: Vec<String> = (2020..2030).map(|year| format!("cover-{year}")).collect();
        assert_eq!(keys(&rt, "cover-"), decade);

        press(&mut rt, Key::Down);
        assert_eq!(keys(&rt, "cover-"), ["cover-2025"]);
        press(&mut rt, Key::Down);
        assert_eq!(keys(&rt, "cover-"), ["cover-2024"]);
        press(&mut rt, Key::Down);
        assert_eq!(keys(&rt, "cover-"), ["cover-1999"]);
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.selected, 3);
        assert_eq!(keys(&rt, "cover-"), ["cover-1999"]);
        press(&mut rt, Key::Up);
        assert_eq!(keys(&rt, "cover-"), ["cover-2024"]);
    }

    #[test]
    fn single_years_skip_decades_and_empty_menus_stay_empty() {
        let mut rt = runtime(
            year_spec(),
            YearState {
                years: vec![2024],
                selected: 0,
            },
        );
        assert_eq!(keys(&rt, "year-"), ["year-0-2024"]);
        assert_eq!(keys(&rt, "cover-"), ["cover-2024"]);

        rt.update(|state, _| state.years.clear());
        redraw(&mut rt);
        assert!(keys(&rt, "year-").is_empty());
        assert!(keys(&rt, "cover-").is_empty());
        press(&mut rt, Key::Down);
        assert!(keys(&rt, "year-").is_empty());
        assert!(keys(&rt, "cover-").is_empty());
    }
}
