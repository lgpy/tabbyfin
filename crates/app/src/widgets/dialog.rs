//! What the page-drawn dialogs still share (media info, stop-cast, the subtitle dialogs, the
//! queue): the page under them dimmed with the theme's plum scrim, a surface
//! `width` points wide centred on the window, a heading against its left edge (a dialog isn't
//! a centred form), and the buttons in a row at the bottom right: the main one brand (or
//! danger when it deletes something) and *Cancel* quiet. The dialogs themselves draw what's
//! between and read their own keys through the page's overlay key hook: while a dialog is
//! open the app's capture routes keys to it, and its buttons take no Tab focus (Focus::Skip).
//!
//! A tap on the scrim closes it through the caller's `on_scrim_press` (which a busy dialog
//! turns away, as the egui modal did).

use rune::{Cx, El, col, el, row};

use crate::app::State;
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::widgets::button::{self, Focus, State as ButtonState};
use crate::widgets::surface;

/// A dialog `width` points wide (capped to the window minus margins with touch), titled
/// `title` with `subtitle` under it, and `contents` under the heading.
#[allow(clippy::too_many_arguments)]
pub fn dialog<F>(
    width: f32,
    title: &str,
    subtitle: Option<&str>,
    tokens: &Tokens,
    scale: f32,
    contents: El,
    on_scrim_press: F,
    s: &State,
    cx: &mut Cx<State>,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    let t = tokens;
    let (win_w, _) = cx.window_size();
    let width = if cx.touch_controls() {
        width.min(win_w - 2. * crate::layout::side(s.layout_size(cx)))
    } else {
        width
    };
    col()
        .key("dialog")
        .w_full()
        .h_full()
        .fill(t.scrim)
        .center()
        .on_press(on_scrim_press)
        .child(
            surface::panel(t).w(width).child(
                col()
                    .key("dialog-col")
                    .w_full()
                    .gap(0.0)
                    .child(surface::heading_left(title, subtitle, t, scale))
                    .child(el().h(surface::GAP_GROUP))
                    .child(contents),
            ),
        )
}

/// The dialog's buttons, right-aligned on a row of their own: pass them main first, then
/// Cancel (see `cancel_button`).
pub fn buttons(buttons: Vec<El>) -> El {
    let mut row_el = row()
        .key("dialog-buttons")
        .w_full()
        .justify_end()
        .gap(surface::GAP_ITEM)
        .pt(surface::GAP_GROUP);
    for button in buttons {
        row_el = row_el.child(button);
    }
    row_el
}

/// The dialog's main button, which does its work: Loading while that runs.
pub fn main_button(label: &str, state: ButtonState, tokens: &Tokens, scale: f32) -> El {
    button::brand(label, None, state, Focus::Skip, tokens, scale)
}

/// main_button for a dialog whose work deletes something.
pub fn danger_button(label: &str, state: ButtonState, tokens: &Tokens, scale: f32) -> El {
    button::danger(label, None, state, Focus::Skip, tokens, scale)
}

/// *Cancel*: closes the dialog, as Esc and a click on the scrim do. Disabled while `busy`
/// (the dialog's request is out, and closing would drop it unreported). The caller chains
/// its press handler.
pub fn cancel_button(busy: bool, tokens: &Tokens, scale: f32) -> El {
    let state = if busy {
        ButtonState::Disabled
    } else {
        ButtonState::Ready
    };
    button::quiet(&tr!("widget-cancel"), None, state, Focus::Skip, tokens, scale)
}
