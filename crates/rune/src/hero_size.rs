//! Headless Rune integration for the shared Home hero Spotlight sizing policy.
//!
//! This is a geometry harness, not a production Home layout. Rune supplies the real window
//! height; core owns flow/action/total-height arithmetic, and simple fixed-width elements make
//! those decisions observable without proposing a visual design.

use std::cell::Cell;

use rune::{AppSpec, Cx, El, el, row};
use tabbyfin_core::hero::HeroSize;

/// The latest core policy snapshot produced from Rune's window height.
pub struct State {
    seen: Cell<Option<HeroSize>>,
}

impl Default for State {
    fn default() -> Self {
        Self { seen: Cell::new(None) }
    }
}

impl State {
    pub fn observation(&self) -> Option<HeroSize> {
        self.seen.get()
    }
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    let size = HeroSize::for_window(cx.window_height());
    state.seen.set(Some(size));
    row()
        .gap(8.0)
        .child(el().key("height").size(80.0, size.height))
        .child(el().key("flow").size(80.0, size.flow))
        .child(el().key("actions").size(80.0, size.actions))
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::new(
        "Tabbyfin Rune hero sizing harness",
        (320.0, 900.0),
        State::default,
        view,
    )
}

#[cfg(test)]
mod tests {
    use rune::{App, Env};

    use super::*;

    fn runtime(height: f32) -> rune::Runtime<State> {
        let mut rt = App::new(spec()).headless_runtime((320.0, height), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn resize(rt: &mut rune::Runtime<State>, width: f32, height: f32) {
        rt.set_viewport((width, height), 1.0);
        rt.frame(1.0 / 60.0);
    }

    fn rect_height(rt: &rune::Runtime<State>, key: &str) -> f32 {
        rt.elements()
            .into_iter()
            .find(|element| !element.exiting && element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing live element {key}"))
            .rect[3]
    }

    fn expected(height: f32, flow: f32, actions: f32) -> HeroSize {
        HeroSize { height, flow, actions }
    }

    #[track_caller]
    fn assert_size(rt: &rune::Runtime<State>, expected: HeroSize) {
        assert_eq!(rt.state.observation(), Some(expected));
        assert_eq!(rect_height(rt, "height"), expected.height);
        assert_eq!(rect_height(rt, "flow"), expected.flow);
        assert_eq!(rect_height(rt, "actions"), expected.actions);
    }

    #[test]
    fn height_not_width_drives_real_element_heights_on_the_first_frame() {
        let mut rt = runtime(900.0);
        assert_size(&rt, expected(456.0, 330.0, 250.0));

        resize(&mut rt, 320.0, 901.0);
        assert_size(&rt, expected(457.0, 331.0, 251.0));

        resize(&mut rt, 480.0, 901.0);
        assert_size(&rt, expected(457.0, 331.0, 251.0));
    }

    #[test]
    fn short_and_tall_windows_clamp_to_the_shared_limits() {
        let mut rt = runtime(600.0);
        assert_size(&rt, expected(406.0, 280.0, 200.0));

        resize(&mut rt, 320.0, 1400.0);
        assert_size(&rt, expected(520.0, 394.0, 314.0));
    }

    #[test]
    fn exact_flow_thresholds_do_not_clamp_early() {
        let mut rt = runtime(850.0);
        assert_size(&rt, expected(406.0, 280.0, 200.0));

        resize(&mut rt, 320.0, 964.0);
        assert_size(&rt, expected(520.0, 394.0, 314.0));

        resize(&mut rt, 320.0, 849.99);
        assert_size(&rt, expected(406.0, 280.0, 200.0));

        resize(&mut rt, 320.0, 964.01);
        assert_size(&rt, expected(520.0, 394.0, 314.0));
    }
}
