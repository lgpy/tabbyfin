//! Dialog chrome every dialog shares: [`mount_dialog`], which mounts a modal rune-kit
//! dialog into the kit layer, and the buttons row at the bottom right (the main one brand,
//! danger when it deletes something, and *Cancel* quiet; their buttons take no Tab focus,
//! Focus::Skip). A dialog's own keys arrive through its page's overlay key hook, except
//! Escape: that is the kit modal's dismissal, reaching the caller through `on_close`
//! (refused, together with a click outside and the close button, while `busy`).

use rune::{Cx, El, row};

use crate::app::State;
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::theme::text as text_style;
use crate::widgets::button::{self, Focus, State as ButtonState};
use crate::widgets::surface;

/// Mounts a dialog into the kit layer (which the kit root in app::view drains) as a modal
/// kit dialog: title in the kit header (description under it when given), body padded to the
/// header's inset, footer in the kit's action band. The panel keeps the old surface's metrics
/// (surface inset, surface corners, the 2xl heading) under the kit chrome. While busy,
/// close_disabled refuses Esc, outside clicks and the close button, and on_close guards
/// again, so a request in flight is never dropped unreported. Mounting also sets the frame's
/// kit-dialog flag, which lets Escape past the app's key capture to the modal (see
/// app::on_key_capture).
#[allow(clippy::too_many_arguments)]
pub(crate) fn mount_dialog(
    s: &State,
    cx: &mut Cx<State>,
    key: &str,
    title: String,
    description: Option<String>,
    busy: bool,
    width: f32,
    body_scrollable: bool,
    body: El,
    footer: Option<El>,
    on_close: impl Fn(&mut State) + Clone + 'static,
) {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    s.kit_dialog_open.set(true);
    let mut k = crate::widgets::kit::kit(&tokens, scale);
    k.metrics.dialog = Some(rune_kit::DialogMetrics {
        padding: surface::PADDING,
        radius: tokens.radius_surface,
        title: Some(text_style::style("2xl", scale)),
    });
    // The old surface capped the width to the window on touch; keep the cap so a phone
    // sees the same panel (the kit layer's own margin would also hold it in).
    let (win_w, _) = cx.window_size();
    let width = if cx.touch_controls() {
        width.min(win_w - 2. * crate::layout::side(s.layout_size(cx)))
    } else {
        width
    };
    let mut dialog = rune_kit::Dialog::new(key, title)
        .open(true)
        .modal(true)
        .width(width)
        .fit()
        .body_padded(true)
        .body_scrollable(body_scrollable)
        .close_disabled(busy)
        .on_close(on_close);
    if let Some(description) = description {
        dialog = dialog.description(description);
    }
    dialog = dialog.child(body);
    if let Some(footer) = footer {
        dialog = dialog.footer(footer);
    }
    let mut layer = s.kit_layer();
    dialog.build(&k, &mut layer);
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
