//! Playback: autoplay, seek step, default speed, streaming and cast bitrate caps, and the
//! codec preferences for transcoding.

use rune::El;
use tabbyfin_core::config::Config;
use tabbyfin_core::playback::{Adjustments, DEFAULT_SEEK_STEP, SEEK_STEPS, seek_step_or_default};
use tabbyfin_i18n::{decimal, tr};

use super::model::*;
use super::rows;
use super::{SettingsPage, with_page};
use crate::theme::Look;

/// A playback speed as the player writes it: "1.5×", with the language's decimal mark.
fn speed_text(speed: f64) -> String {
    format!("{}×", decimal(speed.to_string()))
}

impl SettingsPage {
    pub(super) fn playback_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();

        let autoplay = autoplay_row();
        if search.shows(&autoplay) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &autoplay,
                at,
                self.config.autoplay_next_episode.unwrap_or(true),
                Some(true),
                |state, value| {
                    with_page(state, |page, _| {
                        page.save(|config| config.autoplay_next_episode = value)
                    });
                },
            ));
        }

        let steps: Vec<(u32, String)> = SEEK_STEPS
            .iter()
            .map(|&seconds| (seconds, format!("{seconds} s")))
            .collect();
        let seek_step = seek_step_row();
        if search.shows(&seek_step) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &seek_step,
                at,
                steps,
                seek_step_or_default(self.config.seek_step),
                Some(DEFAULT_SEEK_STEP),
                |state, value| {
                    let seconds = value.filter(|&seconds| seconds != DEFAULT_SEEK_STEP);
                    with_page(state, |page, services| {
                        page.save(|config| config.seek_step = seconds);
                        services.playback.set_seek_step(seconds);
                    });
                },
            ));
        }

        let speeds: Vec<(f64, String)> = Adjustments::SPEEDS
            .iter()
            .map(|&speed| (speed, speed_text(speed)))
            .collect();
        let default_speed = default_speed_row();
        if search.shows(&default_speed) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &default_speed,
                at,
                speeds,
                self.config.default_speed.unwrap_or(1.),
                Some(1.),
                |state, value| {
                    let speed = value.filter(|&speed| speed != 1.);
                    with_page(state, |page, services| {
                        page.save(|config| config.default_speed = speed);
                        services.playback.set_default_speed(speed.unwrap_or(1.));
                    });
                },
            ));
        }

        let mut bitrates: Vec<(i32, String)> = vec![(AUTOMATIC, tr!("settings-bitrate-auto-measured"))];
        bitrates.extend(BITRATES_MBPS.iter().map(|&mbps| match mbps {
            0 => (mbps, tr!("settings-bitrate-unlimited")),
            mbps => (mbps, format!("{mbps} Mbit/s")),
        }));
        let bitrate = bitrate_row();
        if search.shows(&bitrate) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &bitrate,
                at,
                bitrates,
                bitrate_choice(&self.config),
                Some(bitrate_choice(&Config::default())),
                |state, value| {
                    with_page(state, |page, _| match value {
                        Some(mbps) => page.save(|config| apply_bitrate(config, mbps)),
                        None => page.save(|config| {
                            config.automatic_bitrate = None;
                            config.max_streaming_bitrate = None;
                        }),
                    });
                },
            ));
        }

        let cast_bitrates: Vec<(i32, String)> = BITRATES_MBPS
            .iter()
            .map(|&mbps| match mbps {
                0 => (mbps, tr!("settings-bitrate-auto")),
                mbps => (mbps, format!("{mbps} Mbit/s")),
            })
            .collect();
        let cast_bitrate = cast_bitrate_row();
        if search.shows(&cast_bitrate) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &cast_bitrate,
                at,
                cast_bitrates,
                self.config.cast_max_bitrate.map_or(0, |bps| (bps / 1_000_000) as i32),
                Some(0),
                |state, value| {
                    let bitrate = match value {
                        Some(mbps) if mbps > 0 => Some(mbps as u64 * 1_000_000),
                        _ => None,
                    };
                    with_page(state, |page, services| {
                        if page.save(|config| config.cast_max_bitrate = bitrate) {
                            services.cast.set_max_bitrate(bitrate);
                        }
                    });
                },
            ));
        }

        let hevc = hevc_row();
        if search.shows(&hevc) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &hevc,
                at,
                self.config.prefer_hevc.unwrap_or(false),
                Some(false),
                |state, value| {
                    with_page(state, |page, _| page.save(|config| config.prefer_hevc = value));
                },
            ));
        }

        let av1 = av1_row();
        if search.shows(&av1) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &av1,
                at,
                self.config.prefer_av1.unwrap_or(false),
                Some(false),
                |state, value| {
                    with_page(state, |page, _| page.save(|config| config.prefer_av1 = value));
                },
            ));
        }
        out
    }
}
