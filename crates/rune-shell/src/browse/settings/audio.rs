//! Audio: the output device, channel layout, passthrough formats, exclusive mode and volume
//! boost.

use rune::El;
use tabbyfin_core::Channels;
use tabbyfin_core::config::platform_caps;
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use super::model::*;
use super::rows;
use super::{Requests, SettingsPage, with_page};
use crate::theme::Look;

/// The audio devices mpv found, or the load still looking.
pub(super) enum Devices {
    Loading(Task<player::Result<Vec<player::AudioDevice>>>),
    /// Empty when mpv couldn't say.
    Ready(Vec<player::AudioDevice>),
}

impl Devices {
    pub(super) fn start(requests: &Requests) -> Self {
        if cfg!(test) {
            Devices::Ready(Vec::new())
        } else {
            Devices::Loading(requests.spawn(player::list_audio_devices()))
        }
    }

    pub(super) fn loading(&self) -> bool {
        matches!(self, Devices::Loading(_))
    }

    pub(super) fn poll(&mut self) -> bool {
        let Devices::Loading(task) = self else {
            return false;
        };
        let Some(result) = task.poll() else {
            return false;
        };
        *self = match result {
            Ok(devices) => Devices::Ready(devices),
            Err(err) => {
                tracing::warn!("couldn't list the audio devices: {err}");
                Devices::Ready(Vec::new())
            }
        };
        true
    }
}

impl SettingsPage {
    pub(super) fn audio_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();

        // Automatic first, then what mpv found; a saved device that's gone stays listed.
        let saved = self.config.audio_device.clone();
        let mut devices: Vec<(Option<String>, String)> = vec![(None, tr!("settings-audio-device-auto"))];
        if let Devices::Ready(list) = &self.devices {
            devices.extend(
                list.iter()
                    .map(|device| (Some(device.name.clone()), device.description.clone())),
            );
            if let Some(name) = saved.as_deref()
                && !list.iter().any(|device| device.name == name)
            {
                devices.push((Some(name.to_owned()), tr!("settings-audio-device-missing", name = name)));
            }
        } else if let Some(name) = saved.as_deref() {
            devices.push((Some(name.to_owned()), name.to_owned()));
        }
        let device = audio_device_row();
        if search.shows(&device) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &device,
                at,
                devices,
                saved,
                Some(None),
                |state, value| {
                    let device = value.flatten();
                    with_page(state, |page, _| page.save(|config| config.audio_device = device));
                },
            ));
        }

        let channels = [
            (Channels::Auto, tr!("settings-audio-channels-auto")),
            (Channels::Stereo, tr!("settings-audio-channels-stereo")),
            (Channels::Surround5_1, "5.1".to_owned()),
            (Channels::Surround7_1, "7.1".to_owned()),
        ]
        .to_vec();
        let channel_row = audio_channels_row();
        if search.shows(&channel_row) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &channel_row,
                at,
                channels,
                self.config.audio_channels.unwrap_or_default(),
                Some(Channels::Auto),
                |state, value| {
                    with_page(state, |page, _| page.save(|config| config.audio_channels = value));
                },
            ));
        }

        let flags: [(&'static str, bool); 7] = [
            ("ac3", self.config.passthrough_ac3.unwrap_or(false)),
            ("eac3", self.config.passthrough_eac3.unwrap_or(false)),
            ("dts", self.config.passthrough_dts.unwrap_or(false)),
            ("dts_hd", self.config.passthrough_dts_hd.unwrap_or(false)),
            ("truehd", self.config.passthrough_truehd.unwrap_or(false)),
            ("exclusive", self.config.audio_exclusive.unwrap_or(false)),
            ("boost", self.config.volume_boost.unwrap_or(false)),
        ];
        for (name, current) in flags {
            if name == "boost" && !platform_caps().volume_boost_allowed {
                continue;
            }
            let (setting, apply): (Row, fn(&mut tabbyfin_core::config::Config, Option<bool>)) = match name {
                "ac3" => (passthrough_ac3_row(), |config, value| config.passthrough_ac3 = value),
                "eac3" => (passthrough_eac3_row(), |config, value| config.passthrough_eac3 = value),
                "dts" => (passthrough_dts_row(), |config, value| config.passthrough_dts = value),
                "dts_hd" => (passthrough_dts_hd_row(), |config, value| {
                    config.passthrough_dts_hd = value
                }),
                "truehd" => (passthrough_truehd_row(), |config, value| {
                    config.passthrough_truehd = value
                }),
                "exclusive" => (audio_exclusive_row(), |config, value| config.audio_exclusive = value),
                _ => (volume_boost_row(), |config, value| config.volume_boost = value),
            };
            if !search.shows(&setting) {
                continue;
            }
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &setting,
                at,
                current,
                Some(false),
                move |state, value| {
                    with_page(state, |page, _| page.save(|config| apply(config, value)));
                },
            ));
        }
        out
    }
}
