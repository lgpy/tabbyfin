//! The app's own buttons: brand for a screen's main action (or danger when it deletes
//! something), quiet for the ones beside it, subtle and link for written-out actions, and
//! frosted ones over a picture (the player's bars, a hero's actions). Handlers are the
//! caller's: every button here returns an El to chain .on_press onto.

use rune::{Color, El, Tx, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::theme::{Tokens, text as text_style};
use crate::widgets::surface;

/// The room between an icon and its label.
const GAP: f32 = 8.;
/// The height of the cozy look's buttons: roomier than the stock 32 points.
pub const COZY_HEIGHT: f32 = 42.;

/// Whether a cozy button takes clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    Disabled,
    /// What it started is running: disabled, with a spinner at its right end and its label
    /// where it was.
    Loading,
}

/// Whether a cozy button is a stop for Tab. Rune's focus walk reaches every focusable
/// element; Skip buttons are made unfocusable (see `focusable`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// Tab reaches it and Space or Enter presses it, as on the sign-in form.
    Tab,
    /// Clicks only: for a dialog, whose keys are its own, and for any screen where the app's
    /// keyboard (the browse cursor) would otherwise lose Space/Enter to it.
    Skip,
}

fn cozy(label: &str, width: Option<f32>, fill: Color, ink: Color, tokens: &Tokens, scale: f32, state: State) -> El {
    let mut button = el()
        .key("button")
        .h(COZY_HEIGHT)
        .radius(tokens.radius_control)
        .fill(fill)
        .center()
        .role("button")
        .label(label.to_owned());
    if let Some(width) = width {
        button = button.w(width);
    } else {
        button = button.px(20.0);
    }
    let mut inner = row().key("button-row").center().gap(GAP);
    inner = inner.child(text(label.to_owned()).font(text_style::style("base", scale)).color(ink));
    if state == State::Loading {
        inner = inner.child(surface::spinner(18.0, ink));
    }
    button = button.child(inner);
    if state != State::Ready {
        button = button.opacity(0.55);
    }
    button
}

fn ready(button: El, state: State, focus: Focus) -> El {
    match (state, focus) {
        (State::Ready, Focus::Tab) => button.focusable(true),
        (State::Ready, Focus::Skip) => button.focusable(false),
        _ => button.focusable(false),
    }
}

/// A kit button at the cozy metrics, `width` applied after the build and the focus rules
/// of [`ready`] laid over the kit's own. Handlers are the caller's, chained on after.
fn kit_button(
    label: &str,
    variant: ButtonVariant,
    width: Option<f32>,
    state: State,
    focus: Focus,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let k = crate::widgets::kit::kit(tokens, scale);
    let mut b = Button::new(label)
        .variant(variant)
        .control_size(ControlSize::ExtraLarge);
    if state == State::Disabled {
        b = b.disabled(true);
    }
    let mut el = b.build(&k);
    if let Some(width) = width {
        el = el.w(width);
    }
    ready(el, state, focus)
}

/// The cozy look's main action: a brand button `width` wide (or hug-width inside padding when
/// None), its label centred.
pub fn brand(label: &str, width: Option<f32>, state: State, focus: Focus, tokens: &Tokens, scale: f32) -> El {
    if state == State::Loading {
        // Loading keeps the label where it was, with its spinner: the cozy drawing, not
        // the kit's Loading variant (a different, quieter look).
        return ready(
            cozy(
                label,
                width,
                tokens.brand,
                tokens.brand_foreground,
                tokens,
                scale,
                state,
            ),
            state,
            focus,
        )
        .hover(tokens.brand_hover);
    }
    kit_button(label, ButtonVariant::Submit, width, state, focus, tokens, scale)
}

/// brand for a main action that deletes something, in the danger-action colours.
pub fn danger(label: &str, width: Option<f32>, state: State, focus: Focus, tokens: &Tokens, scale: f32) -> El {
    if state == State::Loading {
        return ready(
            cozy(
                label,
                width,
                tokens.danger_action,
                tokens.danger_action_foreground,
                tokens,
                scale,
                state,
            ),
            state,
            focus,
        )
        .hover(tokens.danger_action_hover);
    }
    // The Danger variant's ink is the palette's danger red (for menu rows on a
    // surface); on this button's danger-action fill the label takes the action
    // foreground instead.
    let k = crate::widgets::kit::kit(tokens, scale);
    let fg = tokens.danger_action_foreground;
    let owned = label.to_owned();
    let mut b = Button::new(label)
        .variant(ButtonVariant::Danger)
        .control_size(ControlSize::ExtraLarge)
        .label_with(move |font, _ink| text(owned.clone()).font(font).color(fg));
    if state == State::Disabled {
        b = b.disabled(true);
    }
    let mut el = b.build(&k);
    if let Some(width) = width {
        el = el.w(width);
    }
    ready(el, state, focus)
}

/// A cozy action that isn't the main one: outlined, on the surface, the same size as brand.
pub fn quiet(label: &str, width: Option<f32>, state: State, focus: Focus, tokens: &Tokens, scale: f32) -> El {
    quiet_in(label, None, width, state, focus, tokens, scale)
}

/// A quiet button whose label is in the danger colour, for an action that leaves or loses
/// something but isn't the view's main one (*Leave group*).
pub fn quiet_danger(label: &str, width: Option<f32>, state: State, focus: Focus, tokens: &Tokens, scale: f32) -> El {
    quiet_in(label, Some(tokens.danger), width, state, focus, tokens, scale)
}

fn quiet_in(
    label: &str,
    label_color: Option<Color>,
    width: Option<f32>,
    state: State,
    focus: Focus,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let ink = label_color.unwrap_or(tokens.ink);
    if state == State::Loading {
        // As brand's Loading: the cozy drawing with its spinner.
        return ready(
            cozy(label, width, tokens.inset, ink, tokens, scale, state).border(1.0, tokens.surface_border),
            state,
            focus,
        )
        .hover(tokens.inset_hover);
    }
    let k = crate::widgets::kit::kit(tokens, scale);
    let mut b = Button::new(label)
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::ExtraLarge);
    if label_color.is_some() {
        let owned = label.to_owned();
        b = b.label_with(move |font, _ink| text(owned.clone()).font(font).color(ink));
    }
    if state == State::Disabled {
        b = b.disabled(true);
    }
    let mut el = b.build(&k);
    if let Some(width) = width {
        el = el.w(width);
    }
    ready(el, state, focus)
}

/// A link-like button in the muted ink, for an aside under a panel ("Use another server").
pub fn subtle(label: &str, tokens: &Tokens, scale: f32) -> El {
    el().key("subtle-button")
        .center()
        .role("button")
        .label(label.to_owned())
        .child(
            text(label.to_owned())
                .font(text_style::style("sm", scale))
                .color(tokens.ink_muted),
        )
}

/// A link in the text it sits in: label then a ›, in the muted ink. Named by `label`, without
/// the ›.
pub fn link(label: &str, size: &str, tokens: &Tokens, scale: f32) -> El {
    el().key("link").role("link").label(label.to_owned()).center().child(
        text(format!("{label} ›"))
            .font(text_style::style(size, scale))
            .color(tokens.ink_muted),
    )
}

/// A small action written out in brand, with no frame, for a row of controls where a button
/// would be one box too many (*Clear filters* in the library's toolbar). Disabled, it's dimmed.
pub fn text_button(label: &str, enabled: bool, tokens: &Tokens, scale: f32) -> El {
    let mut button = el()
        .key("text-button")
        .center()
        .role("button")
        .label(label.to_owned())
        .focusable(false)
        .child(
            text(label.to_owned())
                .font(text_style::style("sm", scale))
                .color(tokens.brand),
        );
    if !enabled {
        button = button.opacity(0.55);
    }
    button
}

/// Attach a press that also gets the Tx (for clipboard and window actions), kept for symmetry
/// with the other buttons' handlers.
#[allow(dead_code)]
pub fn on_press_tx(button: El, f: impl Fn(&mut crate::app::State, &mut Tx) + 'static) -> El {
    button.on_press_tx(f)
}
