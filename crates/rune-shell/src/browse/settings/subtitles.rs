//! Subtitles: the note about text subtitles, then colour, style, size and position.

use rune::El;
use tabbyfin_core::config::{SubtitleColor, SubtitleStyle};
use tabbyfin_core::playback::Adjustments;
use tabbyfin_i18n::tr;

use super::model::*;
use super::rows;
use super::{SettingsPage, with_page};
use crate::theme::Look;

/// Subtitle sizes offered here; the player's menu sets any size in 10 % steps.
const SUBTITLE_SCALES: [f64; 6] = [0.75, 1., 1.25, 1.5, 1.75, 2.];
/// Subtitle positions offered here, as mpv's `sub-pos`: the bottom, then higher up.
const SUBTITLE_POSITIONS: [u8; 10] = [100, 95, 90, 85, 80, 70, 60, 50, 40, 30];

fn subtitle_colors() -> [(SubtitleColor, String); 2] {
    [
        (SubtitleColor::White, tr!("settings-color-white")),
        (SubtitleColor::Yellow, tr!("settings-color-yellow")),
    ]
}

fn subtitle_styles() -> [(SubtitleStyle, String); 2] {
    [
        (SubtitleStyle::Outline, tr!("settings-style-outline")),
        (SubtitleStyle::Box, tr!("settings-style-box")),
    ]
}

fn subtitle_scales(current: f64) -> Vec<f64> {
    let mut scales = SUBTITLE_SCALES.to_vec();
    if !scales.contains(&current) {
        scales.push(current);
        scales.sort_by(f64::total_cmp);
    }
    scales
}

fn subtitle_positions(current: u8) -> Vec<u8> {
    let mut positions = SUBTITLE_POSITIONS.to_vec();
    if !positions.contains(&current) {
        positions.push(current);
        positions.sort_by(|a, b| b.cmp(a));
    }
    positions
}

/// A position as the picker names it: the bottom, or how far up from it.
fn subtitle_position_label(position: u8) -> String {
    match Adjustments::BOTTOM.saturating_sub(position) {
        0 => tr!("settings-subtitle-position-bottom"),
        percent => tr!("settings-subtitle-position-raised", percent = percent),
    }
}

impl SettingsPage {
    pub(super) fn subtitles_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();

        let note = subtitles_note_row();
        if search.shows(&note) {
            out.push(rows::note(look, &note));
        }

        let color = subtitle_color_row();
        if search.shows(&color) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &color,
                at,
                subtitle_colors().to_vec(),
                self.config.subtitle_color.unwrap_or_default(),
                Some(SubtitleColor::default()),
                |state, value| {
                    with_page(state, |page, _| page.save(|config| config.subtitle_color = value));
                },
            ));
        }

        let style = subtitle_style_row();
        if search.shows(&style) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &style,
                at,
                subtitle_styles().to_vec(),
                self.config.subtitle_style.unwrap_or_default(),
                Some(SubtitleStyle::default()),
                |state, value| {
                    with_page(state, |page, _| page.save(|config| config.subtitle_style = value));
                },
            ));
        }

        let current = self.config.subtitle_scale.unwrap_or(1.);
        let scales: Vec<(f64, String)> = subtitle_scales(current)
            .into_iter()
            .map(|scale| (scale, format!("{:.0} %", scale * 100.)))
            .collect();
        let size = subtitle_size_row();
        if search.shows(&size) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &size,
                at,
                scales,
                current,
                Some(1.),
                |state, value| {
                    let scale = value.unwrap_or(1.);
                    with_page(state, |page, services| {
                        if page.save(|config| config.subtitle_scale = Some(scale).filter(|&scale| scale != 1.)) {
                            services.playback.set_subtitle_scale(scale);
                        }
                    });
                },
            ));
        }

        let current = self.config.subtitle_position.unwrap_or(Adjustments::BOTTOM);
        let positions: Vec<(u8, String)> = subtitle_positions(current)
            .into_iter()
            .map(|position| (position, subtitle_position_label(position)))
            .collect();
        let position = subtitle_position_row();
        if search.shows(&position) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &position,
                at,
                positions,
                current,
                Some(Adjustments::BOTTOM),
                |state, value| {
                    let position = value.unwrap_or(Adjustments::BOTTOM);
                    with_page(state, |page, services| {
                        page.save(|config| {
                            config.subtitle_position = Some(position).filter(|&p| p != Adjustments::BOTTOM);
                        });
                        services.playback.set_subtitle_position(position);
                    });
                },
            ));
        }
        out
    }
}
