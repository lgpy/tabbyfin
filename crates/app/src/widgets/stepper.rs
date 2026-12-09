//! A value changed a step at a time: its label, optional keys, and a sunk pill of - value +. A
//! reset shows beside the pill once the value has left its default, so a setting at rest offers
//! nothing to undo. Its colours are the caller's, since it may sit over the video.

use std::sync::Arc;

use rune::{Color, El, el, text};

use crate::app::State;
use crate::theme::{Tokens, text as text_style};
use crate::widgets::round_button;

const MIN_HEIGHT: f32 = 36.;
pub const PILL_W: f32 = 128.;
pub const PILL_H: f32 = 30.;
/// The - and + circles, as tall as the pill, and their icons.
const BUTTON: f32 = PILL_H;
const ICON: f32 = 18.;
/// The room left of the label, which lines it up with the text of a menu row.
const PAD_LEFT: f32 = 8.;
const KEYS_GAP: f32 = 8.;

/// Material Symbols glyphs: remove, add, restart (filled set).
const GLYPH_REMOVE: &str = "\u{e15b}";
const GLYPH_ADD: &str = "\u{e145}";
const GLYPH_RESET: &str = "\u{f053}";

/// Which of a stepper's buttons was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Down,
    Up,
    Reset,
}

#[derive(Clone, Copy)]
pub struct Colours {
    pub fill: Color,
    /// A button under the pointer.
    pub hover: Color,
    pub ink: Color,
    pub ink_muted: Color,
}

/// A row across the width it's given: `label` also names its buttons for assistive technology
/// ("Decrease delay", from `widget-increase`/`widget-decrease`), `keys` are the keys that do
/// the same, shown as a muted aside, and `moved` says the value has left its default (only
/// then is the reset button there). A press runs `on_step` with the step pressed.
pub fn row(
    label: &str,
    keys: Option<&str>,
    value: &str,
    moved: bool,
    colours: Colours,
    tokens: &Tokens,
    scale: f32,
    on_step: impl Fn(&mut State, Step) + Send + Sync + 'static,
) -> El {
    let on_step = Arc::new(on_step);
    let height = MIN_HEIGHT.max(text_style::style("sm", scale).size + 16.);
    let mut line = rune::row()
        .key("stepper-row")
        .w_full()
        .h(height)
        .pl(PAD_LEFT)
        .gap(KEYS_GAP)
        .center_y()
        .child(
            text(label.to_owned())
                .key("stepper-label")
                .font(text_style::style("sm", scale))
                .color(colours.ink),
        );
    if let Some(keys) = keys {
        line = line.child(
            text(keys.to_owned())
                .key("stepper-keys")
                .font(text_style::style("xs", scale))
                .color(colours.ink_muted),
        );
    }
    line = line.child(el().grow(1.0));
    let word = label.to_lowercase();
    if moved {
        let pressed = on_step.clone();
        line = line.child(
            round_button::icon_button(
                GLYPH_RESET,
                &crate::i18n::tr!("widget-reset", label = word.as_str()),
                BUTTON,
                ICON,
                None,
                false,
                true,
                Some(round_button::Colours {
                    circle: colours.hover,
                    ink: colours.ink_muted,
                    ink_hover: colours.ink,
                    on: colours.ink,
                }),
                tokens,
                scale,
            )
            .on_press(move |s: &mut State| pressed(s, Step::Reset)),
        );
    }
    let down = on_step.clone();
    let up = on_step;
    let button_colours = round_button::Colours {
        circle: colours.hover,
        ink: colours.ink,
        ink_hover: colours.ink,
        on: colours.ink,
    };
    line.child(
        rune::row()
            .key("stepper-pill")
            .w(PILL_W)
            .h(PILL_H)
            .radius(PILL_H / 2.)
            .fill(colours.fill)
            .child(
                round_button::icon_button(
                    GLYPH_REMOVE,
                    &crate::i18n::tr!("widget-decrease", label = word.as_str()),
                    BUTTON,
                    ICON,
                    None,
                    false,
                    true,
                    Some(button_colours),
                    tokens,
                    scale,
                )
                .on_press(move |s: &mut State| down(s, Step::Down)),
            )
            .child(
                el()
                    .key("stepper-value")
                    .grow(1.0)
                    .h_full()
                    .center()
                    .child(
                        text(value.to_owned())
                            .key("stepper-value-text")
                            .font(text_style::style("sm", scale))
                            .color(colours.ink),
                    ),
            )
            .child(
                round_button::icon_button(
                    GLYPH_ADD,
                    &crate::i18n::tr!("widget-increase", label = word.as_str()),
                    BUTTON,
                    ICON,
                    None,
                    false,
                    true,
                    Some(button_colours),
                    tokens,
                    scale,
                )
                .on_press(move |s: &mut State| up(s, Step::Up)),
            ),
    )
}