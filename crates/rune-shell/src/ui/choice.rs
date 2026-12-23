//! Controls that hold a value: switches, sliders, steppers, a choice of a few, pills and tags.

use std::rc::Rc;

use rune::{Cursor, El, Icon, Phase, Tx, col, el, icon, row};
use tabbyfin_i18n::tr;

use super::{control, icons, owned, phrase, ring, unavailable};
use crate::screens::State;
use crate::theme::{self, Look};

/// An on/off switch, 40 × 22. Named by the setting it's for.
pub fn switch(look: Look, key: impl Into<String>, label: impl Into<String>, on: bool) -> El {
    ring(control(track(look, on), "switch", label), look)
        .key(owned(key))
        .checked(on)
}

fn track(look: Look, on: bool) -> El {
    let knob = el()
        .size(16., 16.)
        .radius(8.)
        .fill(if on { look.brand_foreground } else { look.ink_muted });
    let mut track = row()
        .size(40., 22.)
        .shrink_by(0.)
        .px(3.)
        .items_center()
        .radius(11.)
        .fill(if on { look.brand } else { look.inset })
        .border(1., if on { look.brand } else { look.surface_border });
    track = if on { track.justify_end() } else { track.justify_start() };
    track
        .hover_fill(if on { look.brand_hover } else { look.inset_hover })
        .child(knob.key("knob"))
}

/// A switch with its label across a row, the whole row the target.
pub fn toggle_row(look: Look, key: impl Into<String>, label: impl Into<String>, on: bool) -> El {
    let label = label.into();
    let row = row()
        .w_full()
        .min_h(42.)
        .px(12.)
        .py(9.)
        .gap(12.)
        .items_center()
        .justify_between()
        .radius(theme::RADIUS)
        .fill(look.inset)
        .hover_fill(look.inset_hover)
        .child(phrase(look, theme::BASE, look.ink, label.clone()).shrink())
        .child(track(look, on));
    control(row, "switch", label)
        .key(owned(key))
        .checked(on)
        .focus_ring(2., -2., look.brand)
}

/// What a stepper was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Down,
    Up,
    /// Back to the value it starts with.
    Reset,
}

/// A value changed a step at a time: its label, then − value +, and ↺ once it has `moved` from
/// where it starts.
pub fn stepper(
    look: Look,
    key: &str,
    label: impl Into<String>,
    value: impl Into<String>,
    moved: bool,
    act: impl Fn(&mut State, Step, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let act = Rc::new(act);
    let button = |suffix: &str, glyph: &'static Icon, name: String, step: Step| {
        let act = act.clone();
        ring(
            control(
                el().key(format!("{key}-{suffix}"))
                    .size(30., 28.)
                    .center()
                    .radius(14.)
                    .hover(look.round_hover)
                    .child(icon(glyph, 16.).color(look.ink)),
                "button",
                name.clone(),
            ),
            look,
        )
        .help(name)
        .on_press(move |state: &mut State, tx: &mut Tx| act(state, step, tx))
    };
    let mut line = row()
        .w_full()
        .min_h(36.)
        .gap(6.)
        .items_center()
        .child(phrase(look, theme::BASE, look.ink, label.clone()).grow(1.));
    if moved {
        line = line.child(button(
            "reset",
            &icons::RESTART_ALT,
            tr!("widget-reset", label = label.clone()),
            Step::Reset,
        ));
    }
    line.child(
        row()
            .key(owned(key))
            .size(128., 30.)
            .shrink_by(0.)
            .items_center()
            .justify_between()
            .radius(15.)
            .fill(look.inset)
            .border(1., look.surface_border)
            .child(button(
                "down",
                &icons::REMOVE,
                tr!("widget-decrease", label = label.clone()),
                Step::Down,
            ))
            .child(
                phrase(look, theme::SM, look.ink, value)
                    .key(format!("{key}-value"))
                    .nowrap(),
            )
            .child(button(
                "up",
                &icons::ADD,
                tr!("widget-increase", label = label),
                Step::Up,
            )),
    )
}

/// One short choice of a few on a sunk track, the chosen one a raised pill.
pub fn segmented(
    look: Look,
    key: &str,
    label: impl Into<String>,
    options: impl IntoIterator<Item = String>,
    current: usize,
    pick: impl Fn(&mut State, usize, &mut Tx) + 'static,
) -> El {
    let pick = Rc::new(pick);
    let options = options.into_iter().enumerate().map(|(index, option)| {
        let (on, pick) = (index == current, pick.clone());
        let mut cell = el()
            .key(format!("{key}-{index}"))
            .h_full()
            .grow(1.)
            .px(12.)
            .center()
            .radius(8.)
            .child(
                phrase(
                    look,
                    theme::SM,
                    if on { look.ink } else { look.ink_muted },
                    option.clone(),
                )
                .group_color(look.ink)
                .nowrap(),
            )
            .hover_group();
        if on {
            cell = cell.fill(look.surface_border);
        }
        ring(control(cell, "radio", option), look)
            .checked(on)
            .on_press(move |state: &mut State, tx: &mut Tx| pick(state, index, tx))
    });
    row()
        .key(owned(key))
        .h(32.)
        .padding(2.)
        .gap(2.)
        .radius(10.)
        .fill(look.inset)
        .border(1., look.surface_border)
        .role("radiogroup")
        .label(label)
        .focus_group()
        .children(options)
}

/// Equal tabs across the width, each an icon and a label, the open one lifted off the track.
pub fn tabs(
    look: Look,
    key: &str,
    tabs: impl IntoIterator<Item = (&'static Icon, String)>,
    current: usize,
    pick: impl Fn(&mut State, usize, &mut Tx) + 'static,
) -> El {
    let pick = Rc::new(pick);
    let tabs = tabs.into_iter().enumerate().map(|(index, (glyph, label))| {
        let (on, pick) = (index == current, pick.clone());
        let ink = if on { look.ink } else { look.ink_muted };
        let mut cell = row()
            .key(format!("{key}-{index}"))
            .h_full()
            .grow(1.)
            .flex_basis(0.)
            .gap(6.)
            .center()
            .radius(10.)
            .hover_group()
            .child(icon(glyph, 18.).color(ink).group_color(look.ink))
            .child(
                phrase(look, theme::SM, ink, label.clone())
                    .group_color(look.ink)
                    .nowrap(),
            );
        if on {
            cell = cell.fill(look.surface_border);
        }
        ring(control(cell, "tab", label), look)
            .focus_selected(on)
            .on_press(move |state: &mut State, tx: &mut Tx| pick(state, index, tx))
    });
    row()
        .key(owned(key))
        .w_full()
        .h(40.)
        .padding(3.)
        .gap(2.)
        .radius(theme::RADIUS)
        .fill(look.inset)
        .role("tablist")
        .focus_group()
        .children(tabs)
}

type Slide = Rc<dyn Fn(&mut State, f32, bool, &mut Tx)>;

/// A bar dragged to a value between 0 and 1: the volume, a seek bar.
#[must_use]
pub struct Slider {
    key: String,
    label: String,
    value: f32,
    words: Option<String>,
    thickness: f32,
    step: f32,
    marks: Vec<f32>,
    span: Option<(f32, Option<f32>)>,
    warns_past: Option<f32>,
    slide: Option<Slide>,
}

impl Slider {
    pub fn new(key: impl Into<String>, label: impl Into<String>, value: f32) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            value: value.clamp(0., 1.),
            words: None,
            thickness: 4.,
            step: 0.05,
            marks: Vec::new(),
            span: None,
            warns_past: None,
            slide: None,
        }
    }

    /// The value as it's read out: "40 %", "12 minutes".
    pub fn words(mut self, words: impl Into<String>) -> Self {
        self.words = Some(words.into());
        self
    }

    /// How far an arrow key moves it.
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// How thick its bar is.
    pub fn thickness(mut self, thickness: f32) -> Self {
        self.thickness = thickness;
        self
    }

    /// Ticks along the bar: where chapters start.
    pub fn marks(mut self, marks: Vec<f32>) -> Self {
        self.marks = marks;
        self
    }

    /// A stretch of the bar lit between two ticks, or the first tick while there's no second.
    pub fn span(mut self, span: Option<(f32, Option<f32>)>) -> Self {
        self.span = span;
        self
    }

    /// Where the fill turns into a warning, with a tick there.
    pub fn warns_past(mut self, at: Option<f32>) -> Self {
        self.warns_past = at;
        self
    }

    /// Called as it moves, with whether the pointer has let go.
    pub fn on_slide(mut self, slide: impl Fn(&mut State, f32, bool, &mut Tx) + 'static) -> Self {
        self.slide = Some(Rc::new(slide));
        self
    }

    pub fn build(self, look: Look) -> El {
        const KNOB: f32 = 14.;
        let bar = self.thickness;
        let edge = |el: El| {
            el.pin(Some(0.), Some((24. - bar) / 2.), None, None)
                .h(bar)
                .radius(bar / 2.)
        };
        let tick = |at: f32, w: f32, h: f32, ink: rune::Color| {
            el().pin(None, Some((24. - h) / 2.), None, None)
                .left_frac(at)
                .offset(-w / 2., 0.)
                .size(w, h)
                .fill(ink)
        };
        let safe = self.warns_past.unwrap_or(1.).min(self.value);
        let mut extras = Vec::new();
        if self.value > safe {
            let past = edge(el()).left_frac(safe).w_frac(self.value - safe).fill(look.warning);
            extras.push(past);
        }
        if let Some(at) = self.warns_past {
            extras.push(tick(at, 2., bar + 4., look.ink_muted));
        }
        if let Some((from, to)) = self.span {
            if let Some(to) = to {
                let lit = edge(el()).left_frac(from).w_frac((to - from).max(0.));
                extras.push(lit.fill(look.ink.alpha(0.45)));
            }
            extras.extend(std::iter::once(from).chain(to).map(|at| tick(at, 3., 16., look.ink)));
        }
        extras.extend(self.marks.iter().map(|&at| tick(at, 2., 8., look.ink.alpha(0.6))));
        let mut slider = el()
            .key(self.key)
            .h(24.)
            .min_w(40.)
            .hover_group()
            .child(edge(el()).w_full().fill(look.track))
            .child(edge(el()).w_frac(safe).fill(look.brand))
            .children(extras)
            .child(
                el().pin(None, Some((24. - KNOB) / 2.), None, None)
                    .left_frac(self.value)
                    .offset(-KNOB / 2., 0.)
                    .size(KNOB, KNOB)
                    .radius(KNOB / 2.)
                    .fill(rune::Color::WHITE)
                    .shadow(1., 4., rune::Color::BLACK.alpha(0.3)),
            )
            .role("slider")
            .label(self.label)
            .focusable(true)
            .focus_ring(2., 2., look.brand)
            .cursor(Cursor::Pointer)
            .range_value(f64::from(self.value), 0., 1.)
            .range_step(f64::from(self.step));
        if let Some(words) = self.words {
            slider = slider.a11y_value(words);
        }
        let Some(slide) = self.slide else {
            return unavailable(slider);
        };
        let (value, step) = (self.value, self.step);
        let (stepped, set) = (slide.clone(), slide.clone());
        slider
            .on_drag(move |state: &mut State, drag: &mut rune::Drag, tx: &mut Tx| {
                if drag.phase == Phase::Down {
                    drag.data = value;
                }
                let at = if drag.cancelled() {
                    drag.data
                } else {
                    (drag.x / drag.w.max(1.)).clamp(0., 1.)
                };
                slide(state, at, drag.phase == Phase::Up, tx);
            })
            .on_step(move |state: &mut State, steps: i32, tx: &mut Tx| {
                stepped(state, (value + step * steps as f32).clamp(0., 1.), true, tx);
            })
            .on_set_value(move |state: &mut State, to: f64, tx: &mut Tx| {
                set(state, (to as f32).clamp(0., 1.), true, tx);
            })
    }
}

/// A pill over a grid that opens a menu; `open` while it's showing.
pub fn pill(look: Look, key: impl Into<String>, label: impl Into<String>, open: bool) -> El {
    let label = label.into();
    let pill = row()
        .key(owned(key))
        .h(36.)
        .px(14.)
        .gap(6.)
        .shrink_by(0.)
        .items_center()
        .radius(18.)
        .fill(if open { look.inset_hover } else { look.surface })
        .border(1., look.surface_border)
        .hover_fill(look.inset_hover)
        .child(phrase(look, theme::SM, look.ink, label.clone()).nowrap())
        .child(icon(&icons::EXPAND_MORE, 16.).color(look.ink_muted));
    ring(control(pill, "button", label), look).expanded(open)
}

/// A pill over a page that opens a menu and is filled `brand` while its filter is on.
pub fn pill_on(look: Look, key: impl Into<String>, label: impl Into<String>, on: bool, open: bool) -> El {
    let label = label.into();
    let ink = if on { look.brand_foreground } else { look.ink };
    let (fill, hover) = if on {
        (look.brand, look.brand_hover)
    } else if open {
        (look.inset_hover, look.inset_hover)
    } else {
        (look.surface, look.inset_hover)
    };
    let pill = row()
        .key(owned(key))
        .h(36.)
        .px(14.)
        .gap(6.)
        .shrink_by(0.)
        .items_center()
        .radius(18.)
        .fill(fill)
        .border(1., if on { look.brand } else { look.surface_border })
        .hover_fill(hover)
        .child(phrase(look, theme::SM, ink, label.clone()).nowrap())
        .child(icon(&icons::EXPAND_MORE, 16.).color(if on { ink } else { look.ink_muted }));
    ring(control(pill, "button", label), look)
        .expanded(open)
        .a11y_selected(on)
}

/// A field-like box showing the chosen value, which opens its list.
pub fn select(look: Look, key: impl Into<String>, label: impl Into<String>, value: impl Into<String>) -> El {
    let value = value.into();
    let select = row()
        .key(owned(key))
        .h(32.)
        .px(12.)
        .gap(8.)
        .items_center()
        .justify_between()
        .radius(theme::RADIUS)
        .fill(look.inset)
        .border(1., look.surface_border)
        .hover_border(look.ink_muted)
        .child(phrase(look, theme::SM, look.ink, value.clone()).truncate().shrink())
        .child(icon(&icons::ARROW_DROP_DOWN, 18.).color(look.ink_muted));
    ring(control(select, "combobox", label), look).a11y_value(value)
}

/// What a filter does with what it names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    Off,
    Included,
    Excluded,
}

/// A clickable filter: off, included with a tick, or excluded with a minus.
pub fn filter_pill(look: Look, key: impl Into<String>, name: impl Into<String>, mark: Mark) -> El {
    let name = name.into();
    let (fill, border, ink, glyph) = match mark {
        Mark::Off => (look.inset, look.surface_border, look.ink, None),
        Mark::Included => (look.brand, look.brand, look.brand_foreground, Some(&icons::CHECK)),
        Mark::Excluded => (look.inset, look.danger, look.danger, Some(&icons::REMOVE)),
    };
    let label = match mark {
        Mark::Off => name.clone(),
        Mark::Included => tr!("widget-included", label = name.clone()),
        Mark::Excluded => tr!("widget-excluded", label = name.clone()),
    };
    let mut pill = row()
        .key(owned(key))
        .min_h(28.)
        .px(12.)
        .gap(4.)
        .shrink_by(0.)
        .items_center()
        .radius(14.)
        .fill(fill)
        .border(1., border);
    if let Some(glyph) = glyph {
        pill = pill.child(icon(glyph, 14.).color(ink));
    }
    if mark == Mark::Off {
        pill = pill.hover_fill(look.inset_hover);
    }
    ring(
        control(pill.child(phrase(look, theme::SM, ink, name).nowrap()), "button", label),
        look,
    )
}

/// A small static pill naming something.
pub fn tag(look: Look, glyph: Option<&'static Icon>, name: impl Into<String>) -> El {
    let mut tag = row()
        .px(8.)
        .py(2.)
        .gap(4.)
        .shrink_by(0.)
        .items_center()
        .radius(12.)
        .fill(look.inset)
        .border(1., look.surface_border);
    if let Some(glyph) = glyph {
        tag = tag.child(icon(glyph, 14.).color(look.ink_muted));
    }
    tag.child(col().child(phrase(look, theme::XS, look.ink_muted, name).nowrap()))
}
