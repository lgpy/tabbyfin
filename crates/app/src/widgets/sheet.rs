//! A bottom sheet: how a popup opens with touch. A menu or panel hung from a button suits a
//! pointer, which put it there and can reach any corner of it; a finger wants the choices at
//! the bottom of the screen, rows tall enough to hit, the page dimmed behind so it's clear
//! what a tap outside does, and a title saying what the list is for (nothing points at its
//! button any more).
//!
//! The sheet rises from the bottom edge, as wide as a phone in portrait and centred on
//! anything wider, its top corners a surface's. A handle at the top says it can be pulled
//! down (dragging it down to dismiss comes later; a tap on the dimmed page or a Back key
//! closes it for now). Whether it's open is the caller's state, as it is for the menu it
//! replaces. Its contents scroll once they're taller than most of the screen.

use rune::{Cx, El, Tx, col, el, row, text};

use crate::app::State;
use crate::theme::{Tokens, text as text_style};

/// The widest a sheet gets: a phone's width in portrait, centred on a landscape phone or tablet.
const MAX_W: f32 = 560.;
/// How much of the screen's height a sheet may take before its contents scroll.
const MAX_SHARE: f32 = 0.85;
/// The handle's size, and the room it's centred in at the top of the sheet.
const HANDLE_W: f32 = 32.;
const HANDLE_H: f32 = 4.;
const HANDLE_ROOM: f32 = 22.;
/// The room under the title, and under the contents.
const TITLE_GAP: f32 = 8.;

/// A sheet with `title` over `content`, dimming the page behind. `on_close` runs when the
/// dimmed page is tapped (the sheet's own rows keep their presses).
pub fn sheet<F>(
    title: Option<&str>,
    detail: Option<&str>,
    tokens: &Tokens,
    scale: f32,
    content: El,
    on_close: F,
    s: &State,
    cx: &mut Cx<State>,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    let t = tokens;
    let (win_w, win_h) = cx.window_size();
    let width = win_w.min(MAX_W);
    let mut panel_col = col()
        .key("sheet-panel-col")
        .w_full()
        .gap(0.0)
        .child(
            row()
                .key("sheet-handle-row")
                .w_full()
                .h(HANDLE_ROOM)
                .center()
                .child(
                    el()
                        .key("sheet-handle")
                        .w(HANDLE_W)
                        .h(HANDLE_H)
                        .radius(HANDLE_H / 2.)
                        .fill(t.ink_muted.alpha(0.5)),
                ),
        );
    if title.is_some() || detail.is_some() {
        let mut title_row = row().key("sheet-title-row").w_full().px(20.0).center_y();
        if let Some(title) = title {
            let mut style = text_style::style("base", scale);
            style.weight = 600.;
            title_row = title_row.child(text(title.to_owned()).font(style).color(t.ink));
        }
        title_row = title_row.child(el().grow(1.0));
        if let Some(detail) = detail {
            title_row = title_row.child(
                text(detail.to_owned())
                    .font(text_style::style("sm", scale))
                    .color(t.ink_muted),
            );
        }
        panel_col = panel_col.child(title_row).child(el().h(TITLE_GAP));
    }
    panel_col = panel_col.child(content);
    let _ = s;
    col()
        .key("sheet")
        .w_full()
        .h_full()
        .fill(t.scrim)
        .justify_end()
        .align(rune::Align::Center)
        .on_press(on_close)
        .child(
            el()
                .key("sheet-panel")
                .w(width)
                .max_h(win_h * MAX_SHARE)
                .radius(t.radius_surface)
                .fill(t.surface)
                .shadow(-8.0, 24.0, t.surface_shadow)
                .child(panel_col),
        )
}

/// A separator line between a sheet's groups.
pub fn separator(pad: f32, color: rune::Color) -> El {
    el()
        .key("sheet-separator")
        .w_full()
        .h(1.0)
        .fill(color)
        .mx(pad)
        .my(6.0)
}

/// Wires a Tx press for a sheet's close affordances that need the Tx (kept for symmetry with
/// the menus' handlers).
#[allow(dead_code)]
pub fn on_press_tx(el: El, f: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    el.on_press_tx(f)
}