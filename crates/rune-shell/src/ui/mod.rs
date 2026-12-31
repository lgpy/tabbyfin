//! The shell's components: what every page, menu and dialog is built from. Sizes and colours are
//! `docs/DESIGN.md`'s, the egui app's; `browse/gallery.rs` shows them all.
//!
//! A component is a function or a small builder that returns an [`rune::El`]. It draws and names
//! itself; what it does is the caller's `on_press`, or the closure it takes where it has more than
//! one thing to say (a slider's value, a stepper's direction). Every one takes the [`Look`] it
//! draws in, so the same button works on a page and, in the dark look, over a video.
//!
//! What floats over the page is [`layers`]': one open menu or panel, the dialogs and the toasts.

mod button;
mod cards;
mod choice;
mod dialog;
mod field;
pub mod icons;
pub mod layers;
pub mod mascot;
mod menu;
pub mod motion;
mod rows;
mod status;
mod surface;

use rune::{Color, Cursor, El};

pub use button::{Button, Ready, Round, action};
pub use cards::*;
pub use choice::{
    Mark, Slider, Step, filter_pill, pill, pill_on, segmented, select, stepper, switch, tabs, tag, toggle_row,
};
pub use dialog::{Confirm, Dialog, Polled, dialog_buttons, dialog_heading};
pub use field::{input, input_box, labelled, placeholder, search_box, secret};
pub use layers::{Layers, menu_anchor};
pub use menu::{Entry, Item, Tint, menu_panel};
pub use rows::{account_row, avatar, handles, list_block, list_row, number_slot, section_title, setting_row};
pub use status::{countdown, empty, error, glow, icon_message, loading, notice, spinner, status_dot, waiting};
pub use surface::{popover, surface};

use crate::theme::Look;

/// Words at `size` (`theme::XS` to `theme::XXL`) in `ink`. They wrap where there's no more room;
/// a control's label is [`rune::El::nowrap`] or [`rune::El::truncate`]d.
pub fn phrase(look: Look, size: f32, ink: Color, words: impl Into<String>) -> El {
    rune::text(owned(words)).font(look.text(size)).color(ink).wrap()
}

/// Over the whole of its parent.
pub fn spread(el: El) -> El {
    el.pin(Some(0.), Some(0.), Some(0.), Some(0.))
}

fn owned(words: impl Into<String>) -> String {
    words.into()
}

/// The keyboard's ring, on whatever free-standing control has the focus.
fn ring(el: El, look: Look) -> El {
    el.focus_ring(2., 2., look.brand)
}

/// A control read out as `role` and named `label`: the hand, Tab, and Enter or Space for a click.
/// The ring is the caller's, since a row's sits inside it.
fn control(el: El, role: &'static str, label: impl Into<String>) -> El {
    el.role(role)
        .label(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
}

/// A control that can't be used now.
fn unavailable(el: El) -> El {
    el.opacity(0.45)
        .aria_disabled(true)
        .focusable(false)
        .cursor(Cursor::Default)
}
