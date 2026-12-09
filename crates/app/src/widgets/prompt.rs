//! The pieces of the player's prompts that the countdown pill (`countdown_pill.rs`) doesn't
//! draw: a quiet pill beside it (the up-next card's *Cancel*) and the resume prompt's pill, a
//! note with a compact action inside its right end. All of them are 44 tall and fully round, so
//! the prompts that share the player's corner read as one family. Their colours are the
//! caller's, since they sit over the video.

use rune::{Color, El, el, row, text};

use crate::app::State;
use crate::theme::text as text_style;
use crate::widgets::pill;
use crate::widgets::round_button;

/// A prompt pill's height, the countdown pill's.
pub const HEIGHT: f32 = 44.;
/// The room either side of a quiet pill's label.
const QUIET_PAD: f32 = 20.;
const NOTE_PAD_LEFT: f32 = 20.;
const NOTE_GAP: f32 = 14.;
/// The action inside a note: its height, its room before the icon and after the label, and the
/// icon's size.
const ACTION_H: f32 = 36.;
const ACTION_PAD: [f32; 2] = [14., 16.];
const ICON: f32 = 18.;
const ICON_GAP: f32 = 8.;

/// A quiet pill's colours.
#[derive(Clone, Copy)]
pub struct Quiet {
    pub ink: Color,
    pub outline: Color,
    /// The fill under the pointer.
    pub hover: Color,
}

/// A pill outlined in `outline` with its label in `ink`: an action beside a countdown pill that
/// isn't the main one. The caller chains its press handler.
pub fn quiet(label: &str, colours: Quiet, scale: f32) -> El {
    let width = pill::text_width(label, text_style::BASE * scale) + 2. * QUIET_PAD;
    el()
        .key("prompt-quiet")
        .role("button")
        .label(label.to_owned())
        .w(width)
        .h(HEIGHT)
        .radius(HEIGHT / 2.)
        .border(1.0, colours.outline)
        .hover(colours.hover)
        .center()
        .child(
            text(label.to_owned())
                .key("prompt-quiet-label")
                .font(text_style::style("base", scale))
                .color(colours.ink),
        )
}

/// A note's colours.
#[derive(Clone, Copy)]
pub struct Note {
    /// The pill's own fill and outline (the radius and margin are set here).
    pub fill: Color,
    pub border: Color,
    pub ink: Color,
    /// The action's fill, under the pointer, and its label and icon.
    pub action: Color,
    pub action_hover: Color,
    pub action_ink: Color,
}

/// A pill holding `note` and, inside its right end, a compact action with `icon` and `label`:
/// the action's press runs `on_action`. The rest of the pill takes clicks so they don't reach
/// what's behind it, but does nothing with them.
pub fn note(
    note: &str,
    icon: &str,
    label: &str,
    colours: Note,
    scale: f32,
    on_action: impl Fn(&mut State) + Send + Sync + 'static,
) -> El {
    let inset = (HEIGHT - ACTION_H) / 2.;
    row()
        .key("prompt-note")
        .h(HEIGHT)
        .radius(HEIGHT / 2.)
        .fill(colours.fill)
        .border(1.0, colours.border)
        .pl(NOTE_PAD_LEFT)
        .pr(inset)
        .py(inset)
        .gap(NOTE_GAP)
        .center_y()
        .child(
            text(note.to_owned())
                .key("prompt-note-text")
                .font(text_style::style("base", scale))
                .color(colours.ink),
        )
        .child(action(icon, label, colours, scale).on_press(on_action))
}

fn action(icon: &str, label: &str, colours: Note, scale: f32) -> El {
    let width = ACTION_PAD[0]
        + ICON
        + ICON_GAP
        + pill::text_width(label, text_style::BASE * scale)
        + ACTION_PAD[1];
    row()
        .key("prompt-action")
        .role("button")
        .label(label.to_owned())
        .w(width)
        .h(ACTION_H)
        .radius(ACTION_H / 2.)
        .fill(colours.action)
        .hover(colours.action_hover)
        .pl(ACTION_PAD[0])
        .pr(ACTION_PAD[1])
        .gap(ICON_GAP)
        .center_y()
        .child(round_button::glyph(icon, ICON, colours.action_ink, true))
        .child(
            text(label.to_owned())
                .key("prompt-action-label")
                .font(text_style::style("base", scale))
                .color(colours.action_ink),
        )
        .child(el().grow(1.0))
}