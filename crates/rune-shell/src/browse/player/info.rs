//! The playback info overlay: what the server negotiated and what the player reports, shown in
//! the top left while the controls are up and asked for once a second.

use rune::{El, col, row};
use tabbyfin_engine::info::{self, OutputPath};
use tabbyfin_engine::playback::{NowPlaying, UiCommand};
use tabbyfin_i18n::tr;

use super::PlayerPage;
use super::controls::{PADDING, TOP_H};
use crate::browse::Work;
use crate::scene::Scene;
use crate::theme;
use crate::ui::phrase;

/// How often the overlay asks the player for its numbers, and how wide one column is.
const INFO_EVERY: f64 = 1.;
const INFO_W: f32 = 360.;

impl PlayerPage {
    /// The overlay, top left, under the top bar while the controls show. It lets clicks through
    /// to the picture.
    pub(super) fn info_panel(&self, scene: Scene, playing: &NowPlaying) -> Option<El> {
        if !self.info_shown {
            return None;
        }
        let path = self.video.as_ref().map(|(_, video)| {
            if video.on_gpu() {
                OutputPath::Gpu
            } else {
                OutputPath::Software
            }
        });
        let rows = info::rows(playing, path);
        let look = scene.look;
        let top = if self.controls_until.is_some() { TOP_H } else { 0. } + PADDING;
        let row_height = look.line(theme::SM).max(22.) + 2.;
        let room = (scene.height - top - PADDING - 60.).max(row_height);
        let columns = ((rows.len() as f32 * row_height / room).ceil() as usize).clamp(1, 3);
        let per_column = rows.len().div_ceil(columns).max(1);
        let gap = 16.;
        let col_w = ((scene.width - 2. * PADDING - gap * (columns - 1) as f32) / columns as f32).clamp(140., INFO_W);
        let label_w = (col_w * 0.42).clamp(64., 128.);
        let mut grid = row().w_full().gap(gap).items_start();
        for column in 0..columns {
            let mut lines = col().w(col_w).gap(2.);
            for line in 0..per_column {
                let Some(entry) = rows.get(line + column * per_column) else {
                    continue;
                };
                lines = lines.child(
                    row()
                        .w_full()
                        .gap(8.)
                        .items_center()
                        .child(
                            phrase(look, theme::XS, look.ink_muted, entry.label.clone())
                                .w(label_w)
                                .truncate(),
                        )
                        .child(phrase(look, theme::XS, look.ink, entry.value.clone()).truncate()),
                );
            }
            grid = grid.child(lines);
        }
        Some(
            col()
                .key("player-info")
                .pin(Some(PADDING), Some(top), None, None)
                .gap(4.)
                .padding(12.)
                .radius(12.)
                .fill(look.surface)
                .border(1., look.surface_border)
                .inert()
                .child(phrase(look, theme::XS, look.ink_muted, tr!("player-info-title")).key("player-info-title"))
                .child(grid),
        )
    }

    /// While the overlay shows, asks the player for its numbers once a second.
    pub(super) fn poll_info(&mut self, work: &mut Work) {
        if !self.info_shown {
            return;
        }
        if work.clock >= self.info_poll_at {
            if let Some(state) = work.services.playback.now_playing() {
                state.send(UiCommand::PollInfo);
            }
            self.info_poll_at = work.clock + INFO_EVERY;
        }
        work.tx.wake_at(self.info_poll_at);
    }

    /// Shows or hides the overlay, asking the player at once when it appears.
    pub(super) fn set_info(&mut self, shown: bool) {
        self.info_shown = shown;
        self.info_poll_at = 0.;
    }
}
