//! Headless Rune integration for the shared adaptive-layout policy.
//!
//! This is a geometry harness, not a production screen. Rune supplies the viewport and shell
//! flags; core owns the size class, spacing, dock/bar room, and wide scale. Simple spacers make
//! those decisions observable in the real element tree.

use std::cell::Cell;

use rune::{AppSpec, Cx, El, col, el, row};
use tabbyfin_core::layout::{Size, bar_room, page_end, side_for, size_for, wide_scale};

/// The core policy snapshot produced from Rune's current viewport and shell flags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observation {
    pub width: f32,
    pub size: Size,
    pub side: f32,
    pub bar: f32,
    pub end: f32,
    pub scale: f32,
}

impl Default for Observation {
    fn default() -> Self {
        Self {
            width: 0.0,
            size: Size::Compact,
            side: 0.0,
            bar: 0.0,
            end: 0.0,
            scale: 1.0,
        }
    }
}

/// Shell-owned inputs and the latest view observation inspected by the headless tests.
pub struct State {
    pub touch: bool,
    pub solid_bar: bool,
    pub phone_dock: bool,
    seen: Cell<Observation>,
}

impl State {
    pub fn with_shell(touch: bool, solid_bar: bool, phone_dock: bool) -> Self {
        Self {
            touch,
            solid_bar,
            phone_dock,
            seen: Cell::new(Observation::default()),
        }
    }

    pub fn observation(&self) -> Observation {
        self.seen.get()
    }
}

impl Default for State {
    fn default() -> Self {
        Self::with_shell(true, false, true)
    }
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    let width = cx.window_width();
    let size = size_for(width, state.touch);
    let compact = size == Size::Compact;
    let observed = Observation {
        width,
        size,
        side: side_for(compact),
        bar: bar_room(compact, state.solid_bar),
        end: page_end(compact, state.phone_dock),
        scale: wide_scale(width),
    };
    state.seen.set(observed);

    let key = match size {
        Size::Compact => "compact",
        Size::Medium => "medium",
        Size::Expanded => "expanded",
    };
    col()
        .child(el().key("bar-room").size(1.0, observed.bar))
        .child(
            row()
                .child(el().key("side-start").size(observed.side, 1.0))
                .child(el().key(key).size(100.0 * observed.scale, 40.0))
                .child(el().key("side-end").size(observed.side, 1.0)),
        )
        .child(el().key("page-end").size(1.0, observed.end))
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::new(
        "Tabbyfin Rune adaptive layout harness",
        (640.0, 640.0),
        State::default,
        view,
    )
}

#[cfg(test)]
mod tests {
    use rune::Env;
    use tabbyfin_core::layout::{PHONE_DOCK_ROOM, PHONE_TOP_H, SPOTLIGHT_BAR_H};

    use super::*;

    fn runtime(width: f32, touch: bool) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(State::with_shell(touch, false, true))
            .headless_runtime((width, 640.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn resize(rt: &mut rune::Runtime<State>, width: f32) {
        rt.set_viewport((width, 640.0), 1.0);
        rt.frame(1.0 / 60.0);
    }

    fn rect(rt: &rune::Runtime<State>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|element| !element.exiting && element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing live element {key}"))
            .rect
    }

    fn expected(width: f32, size: Size, side: f32, bar: f32, end: f32, scale: f32) -> Observation {
        Observation {
            width,
            size,
            side,
            bar,
            end,
            scale,
        }
    }

    #[track_caller]
    fn assert_layout(rt: &rune::Runtime<State>, expected: Observation, key: &str) {
        assert_eq!(rt.state.observation(), expected);
        let Observation {
            side, bar, end, scale, ..
        } = expected;
        assert_eq!(rect(rt, "side-start")[2], side);
        assert_eq!(rect(rt, "side-end")[2], side);
        assert_eq!(rect(rt, "bar-room")[3], bar);
        assert_eq!(rect(rt, "page-end")[3], end);
        assert_eq!(rect(rt, key)[2], 100.0 * scale);
        for other in ["compact", "medium", "expanded"] {
            if other != key {
                assert!(rt.find(other).is_none(), "stale live key {other}");
            }
        }
    }

    #[test]
    fn touch_width_classes_rebuild_on_the_first_resize_frame() {
        let mut rt = runtime(599.0, true);
        assert_layout(
            &rt,
            expected(599.0, Size::Compact, 16.0, PHONE_TOP_H, PHONE_DOCK_ROOM, 1.0),
            "compact",
        );

        resize(&mut rt, 600.0);
        assert_layout(
            &rt,
            expected(600.0, Size::Medium, 24.0, SPOTLIGHT_BAR_H, 0.0, 1.0),
            "medium",
        );

        resize(&mut rt, 840.0);
        assert_layout(
            &rt,
            expected(840.0, Size::Expanded, 24.0, SPOTLIGHT_BAR_H, 0.0, 1.0),
            "expanded",
        );
    }

    #[test]
    fn non_touch_stays_expanded_while_wide_scale_reaches_its_cap() {
        let mut rt = runtime(369.0, false);
        assert_layout(
            &rt,
            expected(369.0, Size::Expanded, 24.0, SPOTLIGHT_BAR_H, 0.0, 1.0),
            "expanded",
        );

        resize(&mut rt, 1250.0);
        assert_layout(
            &rt,
            expected(1250.0, Size::Expanded, 24.0, SPOTLIGHT_BAR_H, 0.0, 1.25),
            "expanded",
        );

        resize(&mut rt, 1920.0);
        assert_layout(
            &rt,
            expected(1920.0, Size::Expanded, 24.0, SPOTLIGHT_BAR_H, 0.0, 1.5),
            "expanded",
        );
    }

    #[test]
    fn compact_shell_flags_change_bar_and_dock_room() {
        let mut rt = runtime(500.0, true);
        assert_layout(
            &rt,
            expected(500.0, Size::Compact, 16.0, PHONE_TOP_H, PHONE_DOCK_ROOM, 1.0),
            "compact",
        );

        rt.update(|state, _| state.solid_bar = true);
        rt.frame(1.0 / 60.0);
        assert_layout(
            &rt,
            expected(500.0, Size::Compact, 16.0, 0.0, PHONE_DOCK_ROOM, 1.0),
            "compact",
        );

        rt.update(|state, _| state.phone_dock = false);
        rt.frame(1.0 / 60.0);
        assert_layout(&rt, expected(500.0, Size::Compact, 16.0, 0.0, 0.0, 1.0), "compact");
    }
}
