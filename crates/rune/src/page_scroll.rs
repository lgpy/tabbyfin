//! Headless Rune integration for shared page-scroll accumulation.
//!
//! This is a scroll-policy harness, not a production page. Rune owns the viewport and reports
//! `ScrollPos`; the shell clamps to the egui caller's `0..=max` contract, tracks area IDs and
//! previous offsets, and delegates accumulation to core `PageScroll`.

use rune::{AppSpec, Cx, El, ScrollPos, ScrollSpec, Tx, col, el};
use tabbyfin_core::layout::PageScroll;

/// Shell-owned scroll inputs and the accumulation inspected by the headless tests.
pub struct State {
    pub area: u64,
    pub content_height: f32,
    previous: Option<(u64, f32)>,
    pending: PageScroll,
    reports: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            area: 0,
            content_height: 400.0,
            previous: None,
            pending: PageScroll::default(),
            reports: 0,
        }
    }
}

impl State {
    fn note(&mut self, area: u64, pos: ScrollPos, tx: &mut Tx) {
        let offset = pos.offset[1].clamp(0.0, pos.max[1]);
        let previous = match self.previous {
            Some((previous_area, previous)) if previous_area == area => Some(previous),
            _ => None,
        };
        self.previous = Some((area, offset));
        self.pending.note(previous, offset, pos.max[1]);
        self.reports += 1;
        tx.live_only();
    }

    /// Takes the accumulated value, as the shell's bottom-bar policy does after reading it.
    pub fn take(&mut self) -> PageScroll {
        std::mem::take(&mut self.pending)
    }

    pub fn reports(&self) -> usize {
        self.reports
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let area = state.area;
    let content_height = state.content_height;
    col()
        .key(format!("page-{area}"))
        .size(200.0, 100.0)
        .scroll(ScrollSpec::default())
        .no_scroll_anchor()
        .on_scroll_offset_state(move |state: &mut State, pos, tx| {
            state.note(area, pos, tx);
        })
        .child(el().size(200.0, content_height))
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::new(
        "Tabbyfin Rune page scroll harness",
        (200.0, 100.0),
        State::default,
        view,
    )
}

#[cfg(test)]
mod tests {
    use rune::{App, Env};

    use super::*;

    fn runtime() -> rune::Runtime<State> {
        let mut rt = App::new(spec()).headless_runtime((200.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn scroll_to(rt: &mut rune::Runtime<State>, y: f32) {
        let key = format!("page-{}", rt.state.area);
        rt.update(|_, tx| tx.scroll_to_y(key, y));
        rt.frame(1.0 / 60.0);
    }

    fn expected(delta: f32, offset: f32, max: f32, at_end: bool) -> PageScroll {
        PageScroll {
            delta,
            offset,
            at_end,
            max,
        }
    }

    #[test]
    fn real_offsets_accumulate_forward_and_backward_deltas_until_taken() {
        let mut rt = runtime();
        assert_eq!(rt.state.reports(), 1, "initial layout reports once");
        assert_eq!(rt.state.take(), expected(0.0, 0.0, 300.0, false));

        scroll_to(&mut rt, 40.0);
        scroll_to(&mut rt, 55.0);
        scroll_to(&mut rt, 50.0);
        assert_eq!(
            rt.state.take(),
            expected(50.0, 50.0, 300.0, false),
            "40 + 15 - 5 points accumulate in core's sign convention"
        );
        assert_eq!(rt.state.take(), PageScroll::default(), "taking resets accumulation");

        scroll_to(&mut rt, 60.0);
        assert_eq!(rt.state.take(), expected(10.0, 60.0, 300.0, false));
        let reports = rt.state.reports();
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.reports(), reports, "idle frames do not re-fire");
    }

    #[test]
    fn content_growth_updates_range_without_a_false_delta_or_end() {
        let mut rt = runtime();
        rt.state.take();
        scroll_to(&mut rt, 999.0);
        assert_eq!(
            rt.state.take(),
            expected(300.0, 300.0, 300.0, true),
            "Rune clamps the request and core sees the real maximum"
        );

        rt.update(|state, _| state.content_height = 500.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.take(),
            expected(0.0, 300.0, 400.0, false),
            "growth alone moves neither the offset nor the accumulated delta"
        );

        scroll_to(&mut rt, 400.0);
        assert_eq!(rt.state.take(), expected(100.0, 400.0, 400.0, true));
    }

    #[test]
    fn a_new_area_first_sample_adds_no_jump() {
        let mut rt = runtime();
        rt.state.take();
        scroll_to(&mut rt, 40.0);
        assert_eq!(rt.state.take(), expected(40.0, 40.0, 300.0, false));

        rt.update(|state, _| state.area = 1);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.take(),
            expected(0.0, 0.0, 300.0, false),
            "the new area has no previous offset"
        );

        scroll_to(&mut rt, 25.0);
        assert_eq!(rt.state.take(), expected(25.0, 25.0, 300.0, false));
    }
}
