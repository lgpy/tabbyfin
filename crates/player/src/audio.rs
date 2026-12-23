//! Translation from shared audio choices to mpv options, and mpv's list of audio devices.
//!
//! The properties are set before a file loads (all of them can also change while one plays).
//! Names and values are from mpv's manual: `audio-device`, `audio-channels`, `audio-spdif`,
//! `audio-exclusive`, `af` and `volume-max`.

use serde_json::Value;
use tabbyfin_core::{AudioDevice, AudioSettings, Channels, MAX_VOLUME, Passthrough};

use crate::{Error, Player, Result};

/// The entries of `audio-device-list`'s JSON, without mpv's own `auto` entry (the app's
/// "Automatic" is that).
pub(crate) fn parse_devices(json: &str) -> Result<Vec<AudioDevice>> {
    let bad = |message: &str| Error::Command {
        command: "get audio-device-list".into(),
        message: message.into(),
    };
    let list: Value = serde_json::from_str(json).map_err(|err| bad(&err.to_string()))?;
    let entries = list.as_array().ok_or_else(|| bad("not a list"))?;
    Ok(entries
        .iter()
        .filter_map(|entry| {
            let name = entry.get("name")?.as_str()?;
            let description = entry.get("description").and_then(Value::as_str).unwrap_or(name);
            (name != "auto").then(|| AudioDevice {
                name: name.to_owned(),
                description: description.to_owned(),
            })
        })
        .collect())
}

/// The `audio-channels` value.
pub fn channels_mpv(channels: Channels) -> &'static str {
    match channels {
        Channels::Auto => "auto-safe",
        Channels::Stereo => "stereo",
        Channels::Surround5_1 => "5.1",
        Channels::Surround7_1 => "7.1",
    }
}

/// The `audio-spdif` value: mpv's codec names, comma separated; empty for none.
pub fn passthrough_mpv(passthrough: Passthrough) -> String {
    [
        (passthrough.ac3, "ac3"),
        (passthrough.eac3, "eac3"),
        (passthrough.dts, "dts"),
        (passthrough.dts_hd, "dts-hd"),
        (passthrough.truehd, "truehd"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect::<Vec<_>>()
    .join(",")
}

/// One semantic audio mutation; raw mpv property names and values stay in this crate.
#[derive(Debug, Clone, PartialEq)]
pub enum AudioStep {
    /// An adapter-specific output device identifier.
    Device(String),
    /// The requested channel layout.
    Channels(Channels),
    /// The formats to pass through to the receiver.
    Passthrough(Passthrough),
    /// Whether exclusive output is requested.
    Exclusive(bool),
    /// The volume ceiling in percent.
    VolumeMax(f64),
}

impl AudioStep {
    fn property(&self) -> (&'static str, String) {
        match self {
            Self::Device(device) => ("audio-device", device.clone()),
            Self::Channels(channels) => ("audio-channels", channels_mpv(*channels).to_owned()),
            Self::Passthrough(passthrough) => ("audio-spdif", passthrough_mpv(*passthrough)),
            Self::Exclusive(exclusive) => ("audio-exclusive", if *exclusive { "yes" } else { "no" }.to_owned()),
            Self::VolumeMax(max) => ("volume-max", max.to_string()),
        }
    }
}

fn audio_steps(settings: &AudioSettings) -> Vec<AudioStep> {
    let mut steps = Vec::with_capacity(5);
    if let Some(device) = &settings.device {
        steps.push(AudioStep::Device(device.clone()));
    }
    steps.extend([
        AudioStep::Channels(settings.channels),
        AudioStep::Passthrough(settings.passthrough),
        AudioStep::Exclusive(settings.exclusive),
        AudioStep::VolumeMax(MAX_VOLUME),
    ]);
    steps
}

/// The mpv properties to set, in order, before a file loads. `audio-device` is left out for
/// automatic, which is mpv's own default.
pub fn audio_properties(settings: &AudioSettings) -> Vec<(&'static str, String)> {
    audio_steps(settings).iter().map(AudioStep::property).collect()
}

/// Resolved audio settings and their ordered semantic mutations.
pub struct AudioPlan {
    pub steps: Vec<AudioStep>,
    settings: AudioSettings,
}

/// Resolves device availability without mutating the player. Android keeps its existing no-op.
pub async fn audio_plan(player: &Player, mut settings: AudioSettings) -> AudioPlan {
    if cfg!(target_os = "android") {
        return AudioPlan {
            steps: Vec::new(),
            settings,
        };
    }
    if let Some(device) = settings.device.clone() {
        let present = match player.audio_devices().await {
            Ok(devices) => devices.iter().any(|d| d.name == device),
            Err(err) => {
                tracing::debug!("couldn't list the audio devices: {err}");
                false
            }
        };
        if !present {
            tracing::warn!(%device, "the chosen audio device isn't there; using the automatic one");
            settings.device = None;
        }
    }
    let steps = audio_steps(&settings);
    AudioPlan { steps, settings }
}

/// Executes one semantic step, logging and skipping a rejected option as before.
pub async fn apply_audio_step(player: &Player, step: &AudioStep) {
    let (name, value) = step.property();
    if let Err(err) = player.set_property(name, value.as_str()).await {
        tracing::warn!("mpv didn't take {name}={value}: {err}");
    }
}

/// Sets the audio output's mpv options from the settings, which only the desktop's mpv has
/// (Android's mpv is `ao=aaudio` and its own default player is Media3). A device that's no
/// longer there is left out, so playback goes to the automatic one; a rejected option is logged
/// and skipped rather than failing the playback. Returns what was applied.
pub async fn apply_audio(player: &Player, settings: AudioSettings) -> AudioSettings {
    let plan = audio_plan(player, settings).await;
    for step in &plan.steps {
        apply_audio_step(player, step).await;
    }
    plan.settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_changes_nothing_in_mpv() {
        // mpv's own defaults: auto-safe, no passthrough, shared mode, no device (`auto`), and a
        // wider volume range.
        let properties = audio_properties(&AudioSettings::default());
        assert_eq!(
            properties,
            [
                ("audio-channels", "auto-safe".to_owned()),
                ("audio-spdif", String::new()),
                ("audio-exclusive", "no".to_owned()),
                ("volume-max", "150".to_owned()),
            ]
        );
    }

    #[test]
    fn semantic_steps_preserve_property_order_and_values() {
        let passthrough = Passthrough {
            ac3: true,
            dts_hd: true,
            truehd: true,
            ..Passthrough::default()
        };
        let settings = AudioSettings {
            device: Some("wasapi/{abc}".into()),
            channels: Channels::Surround7_1,
            passthrough,
            exclusive: true,
        };
        let steps = audio_steps(&settings);
        assert_eq!(
            steps,
            vec![
                AudioStep::Device("wasapi/{abc}".into()),
                AudioStep::Channels(Channels::Surround7_1),
                AudioStep::Passthrough(passthrough),
                AudioStep::Exclusive(true),
                AudioStep::VolumeMax(MAX_VOLUME),
            ]
        );
        let properties: Vec<_> = steps.iter().map(AudioStep::property).collect();
        assert_eq!(properties, audio_properties(&settings));
    }

    #[test]
    fn each_setting_becomes_its_option() {
        let settings = AudioSettings {
            device: Some("wasapi/{abc}".into()),
            channels: Channels::Surround7_1,
            passthrough: Passthrough {
                ac3: true,
                dts_hd: true,
                truehd: true,
                ..Passthrough::default()
            },
            exclusive: true,
        };
        let properties = audio_properties(&settings);
        assert_eq!(properties[0], ("audio-device", "wasapi/{abc}".to_owned()));
        assert_eq!(properties[1], ("audio-channels", "7.1".to_owned()));
        assert_eq!(properties[2], ("audio-spdif", "ac3,dts-hd,truehd".to_owned()));
        assert_eq!(properties[3], ("audio-exclusive", "yes".to_owned()));
        for (channels, value) in [
            (Channels::Auto, "auto-safe"),
            (Channels::Stereo, "stereo"),
            (Channels::Surround5_1, "5.1"),
        ] {
            assert_eq!(channels_mpv(channels), value);
        }
        let all = Passthrough {
            ac3: true,
            eac3: true,
            dts: true,
            dts_hd: true,
            truehd: true,
        };
        assert_eq!(passthrough_mpv(all), "ac3,eac3,dts,dts-hd,truehd");
        let config_subset = Passthrough {
            eac3: true,
            truehd: true,
            ..Passthrough::default()
        };
        assert_eq!(passthrough_mpv(config_subset), "eac3,truehd");
    }

    #[test]
    fn devices_come_from_the_json_without_the_auto_entry() {
        let json = r#"[
            {"name": "auto", "description": "Autoselect device"},
            {"name": "wasapi/{1}", "description": "Speakers (Realtek)"},
            {"name": "wasapi/{2}"}
        ]"#;
        let devices = parse_devices(json).unwrap();
        assert_eq!(
            devices,
            [
                AudioDevice {
                    name: "wasapi/{1}".into(),
                    description: "Speakers (Realtek)".into()
                },
                AudioDevice {
                    name: "wasapi/{2}".into(),
                    description: "wasapi/{2}".into()
                },
            ]
        );
        assert!(parse_devices("{}").is_err());
        assert!(parse_devices("nope").is_err());
    }
}
