//! egui adaptation for browsing pages: a cursor that moves through sections of cards (shelves,
//! grids and lists) with the arrow keys, Tab between sections and Enter to open.
//!
//! The UI-independent cursor and movement policy lives in `tabbyfin_core::browse` and is
//! re-exported here so existing pages keep their old paths. This module retains key dispatch,
//! card activation, and mouse handling. The cursor stays hidden until a key is pressed, and hides
//! again on a click, so mouse users never see it.

use crate::keys::Action;
use crate::views::PageCx;

pub use tabbyfin_core::browse::{Cursor, Move, Position, Section};

/// A page with a [`Cursor`]: what [`on_key`] needs to move it and act on it.
pub trait Browse {
    fn cursor(&mut self) -> &mut Cursor;

    /// The current layout, in the order sections appear on the page.
    fn sections(&self) -> Vec<Section>;

    /// Enter on a card.
    fn activate(&mut self, position: Position, cx: &mut PageCx);

    /// A key that would move the cursor past the first or last section. Returns whether the
    /// page used it. By default Up goes on to the shell, which moves into the top bar; the
    /// cursor hides meanwhile, and the next key on the page shows it where it was.
    fn at_edge(&mut self, mv: Move, _cx: &mut PageCx) -> bool {
        if mv == Move::Up {
            self.cursor().hide();
            return false;
        }
        true
    }

    /// Left or Right on a control that takes them itself (a picker or a switch), instead of
    /// moving the cursor. Returns whether it did.
    fn adjust(&mut self, _position: Position, _forward: bool, _cx: &mut PageCx) -> bool {
        false
    }
}

/// A browsing page's keys: its `Page::on_key`. Returns whether the key was used; the ones that
/// weren't go on to the shell.
pub fn on_key<B: Browse>(page: &mut B, action: Action, cx: &mut PageCx) -> bool {
    let mv = match action {
        Action::Move(mv) => mv,
        Action::Activate => match page.cursor().selected() {
            Some(position) => {
                page.activate(position, cx);
                return true;
            }
            // Enter with the cursor hidden shows it, like an arrow key.
            None => Move::Left,
        },
        _ => return false,
    };
    if let (Some(position), Move::Left | Move::Right) = (page.cursor().selected(), mv)
        && page.adjust(position, mv == Move::Right, cx)
    {
        return true;
    }
    let sections = page.sections();
    match page.cursor().apply(mv, &sections) {
        Some(_) => true,
        None => page.at_edge(mv, cx),
    }
}

/// Hides the cursor when the mouse is pressed on the page, so mouse users never see it. Call it
/// with the page's whole `Ui`.
pub fn hide_on_click(cursor: &mut Cursor, ui: &egui::Ui) {
    if ui.input(|input| input.pointer.any_pressed()) && ui.rect_contains_pointer(ui.max_rect()) {
        cursor.hide();
    }
}
