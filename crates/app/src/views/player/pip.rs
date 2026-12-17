//! The player in picture-in-picture (`crate::pip`): the video alone, in a small window.
//!
//! On the desktop the window has no frame, so the picture is its own: a drag moves the window
//! and its edges resize it. A click pauses, as on the full player, and a double click goes back
//! to the full window. With the pointer over it, play/pause sits in the middle, the way back
//! and Stop at the top right, and how far it has played along the bottom edge. The player's keys
//! all work; Esc, F and P go back to the full window.
//!
//! On Android the system draws the picture's buttons and takes its touches: the page shows only
//! the video, and does what the buttons ask ([`PlayerPage::pip_buttons`]).

use egui::{CursorIcon, Id, Rect, ResizeDirection, Response, Vec2, ViewportCommand, pos2, vec2};
use egui_material_icons::icons::{ICON_CLOSE, ICON_OPEN_IN_FULL, ICON_PAUSE, ICON_PLAY_ARROW};

use super::{CONTROL, PLAY_CONTROL, PlayerPage, View, control, gradient};
use crate::i18n::tr;
use crate::motion;
use crate::playback::UiCommand;
use crate::theme::over_video;
use crate::views::PageCx;

/// How far in from the window's edge the pointer resizes it.
const EDGE: f32 = 6.;
/// The buttons' distance from the window's edges.
const PAD: f32 = 8.;
/// The height of the line along the bottom that shows how far it has played.
const PROGRESS_H: f32 = 3.;

impl PlayerPage {
    /// Puts the playing video in a picture, if it has one.
    pub(super) fn enter_pip(&mut self, cx: &mut PageCx) {
        if cx.services.is_casting() {
            return;
        }
        let Some(aspect) = cx
            .services
            .playback
            .now_playing()
            .and_then(|state| crate::pip::aspect(&state.source))
        else {
            return;
        };
        egui::Popup::close_all(cx.ctx);
        self.sheet = None;
        self.set_info(false, cx.ctx);
        self.pip.enter(cx.ctx, aspect);
        self.controls_visible = false;
    }

    /// What the system's picture asked for since the last frame (Android): play/pause, or a skip
    /// back or forward. Closing it pauses without waiting for a frame (`android.rs`).
    pub(super) fn pip_buttons(&mut self, cx: &mut PageCx) {
        let actions = crate::pip::take_actions();
        for _ in 0..actions.toggles {
            cx.services.control(UiCommand::TogglePause);
        }
        if actions.seeks != 0 {
            let step = cx.services.playback.seek_step();
            cx.services.control(UiCommand::SeekBy(step * f64::from(actions.seeks)));
        }
    }

    /// The picture's controls and pointer, over the video in `window` (see the module docs).
    /// `response` is the video's.
    pub(super) fn pip_overlay(
        &mut self,
        ui: &mut egui::Ui,
        view: Option<&View>,
        cx: &mut PageCx,
        window: Rect,
        response: Option<Response>,
    ) {
        self.sheet = None;
        if super::touch::on(ui.ctx()) {
            // The system's window has the controls.
            self.controls_visible = false;
            return;
        }
        let ctx = ui.ctx().clone();
        let paused = view.is_some_and(|view| view.paused);
        let hover = ui.input(|input| input.pointer.hover_pos());
        if hover.is_none() && !ui.input(|input| input.pointer.any_down()) {
            // The controls are for the pointer over the picture, paused or not.
            self.controls_visible = false;
        }
        // The edges resize the window, before the video or a button can take the press.
        let edge = hover.and_then(|pos| edge_at(window, pos));
        if let Some(direction) = edge {
            ctx.set_cursor_icon(resize_cursor(direction));
            if ui.input(|input| input.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
            }
        }

        let now = ui.input(|input| input.time);
        let alpha = self.controls_fade.alpha(&ctx, now, motion::FADE, motion::FADE_OUT);
        if alpha > 0. {
            motion::faded(ui, alpha, |ui| self.pip_controls(ui, view, cx, window));
        }

        if let Some(response) = response
            && edge.is_none()
        {
            if response.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            } else if response.double_clicked() {
                // The first click paused or played: put that back, as the full player's double
                // click does.
                cx.services.control(UiCommand::SetPause(self.paused_before_click));
                self.pip.leave();
                self.show_controls();
            } else if response.clicked() {
                self.paused_before_click = paused;
                cx.services.control(UiCommand::TogglePause);
                self.show_controls();
            }
        }
        self.scroll_volume(ui, false, cx);
        if self.hide_controls.fire(&ctx) && !paused {
            self.controls_visible = false;
        }
        if !self.controls_visible {
            ctx.set_cursor_icon(CursorIcon::None);
        }
    }

    /// Play/pause in the middle, the way back and Stop at the top right, and the progress line.
    fn pip_controls(&mut self, ui: &mut egui::Ui, view: Option<&View>, cx: &mut PageCx, window: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(window, 0., over_video::VEIL);
        let top = Rect::from_min_size(window.min, vec2(window.width(), CONTROL + 2. * PAD + 16.));
        gradient(&painter, top, over_video::SCRIM, over_video::CLEAR);
        if let Some(view) = view {
            let (icon, tip) = if view.paused {
                (ICON_PLAY_ARROW, tr!("player-play"))
            } else {
                (ICON_PAUSE, tr!("player-pause"))
            };
            if control(icon, PLAY_CONTROL, &tip)
                .show_at(ui, window.center(), Id::unique("pip_play"))
                .clicked()
            {
                cx.services.control(UiCommand::TogglePause);
                self.show_controls();
            }
            if let Some(duration) = view.duration.filter(|duration| !duration.is_zero()) {
                let played = (view.position.as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.);
                let track = Rect::from_min_max(pos2(window.left(), window.bottom() - PROGRESS_H), window.max);
                painter.rect_filled(track, 0., over_video::SEEK_TRACK);
                let done = Rect::from_min_size(track.min, vec2(track.width() * played, PROGRESS_H));
                painter.rect_filled(done, 0., over_video::BRAND);
            }
        }
        let center = |index: f32| {
            pos2(
                window.right() - PAD - CONTROL / 2. - index * (CONTROL + PAD / 2.),
                window.top() + PAD + CONTROL / 2.,
            )
        };
        let stop = tr!("player-pip-stop");
        if control(ICON_CLOSE, CONTROL, &stop)
            .show_at(ui, center(0.), Id::unique("pip_stop"))
            .clicked()
        {
            cx.services.control(UiCommand::Stop);
        }
        let leave = tr!("player-pip-leave");
        if control(ICON_OPEN_IN_FULL, CONTROL, &leave)
            .show_at(ui, center(1.), Id::unique("pip_leave"))
            .clicked()
        {
            self.pip.leave();
            self.show_controls();
        }
    }
}

/// Which way the window resizes from `pos`, when it's within [`EDGE`] of `window`'s edge.
fn edge_at(window: Rect, pos: egui::Pos2) -> Option<ResizeDirection> {
    if !window.contains(pos) {
        return None;
    }
    let near = Vec2::splat(EDGE);
    let left = pos.x < window.left() + near.x;
    let right = pos.x > window.right() - near.x;
    let top = pos.y < window.top() + near.y;
    let bottom = pos.y > window.bottom() - near.y;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return None,
    })
}

fn resize_cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    }
}

#[cfg(test)]
mod tests {
    use egui::{Rect, ResizeDirection, pos2, vec2};

    use super::edge_at;

    #[test]
    fn the_edges_resize_and_the_middle_does_not() {
        let window = Rect::from_min_size(pos2(0., 0.), vec2(400., 225.));
        assert_eq!(edge_at(window, pos2(200., 100.)), None);
        assert_eq!(edge_at(window, pos2(2., 100.)), Some(ResizeDirection::West));
        assert_eq!(edge_at(window, pos2(398., 223.)), Some(ResizeDirection::SouthEast));
        assert_eq!(edge_at(window, pos2(200., 1.)), Some(ResizeDirection::North));
        assert_eq!(edge_at(window, pos2(500., 1.)), None);
    }
}
