//! Audio output choices shared by the shells and their player adapters.
//!
//! These are domain values, not mpv options. Each engine adapter translates them to its own
//! property names and values; the serialized channel names are part of the existing config format.

use serde::{Deserialize, Serialize};

/// An audio output found by a player adapter. `name` is the adapter's device identifier and
/// `description` is what the shell shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub name: String,
    pub description: String,
}

/// The channel layout sent to the device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Channels {
    /// The system's preferred layout, stereo where the device can't say. The serialized name is
    /// kept as `auto` for compatibility with existing config files.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "stereo")]
    Stereo,
    #[serde(rename = "5.1")]
    Surround5_1,
    #[serde(rename = "7.1")]
    Surround7_1,
}

impl Channels {
    pub const ALL: [Channels; 4] = [
        Channels::Auto,
        Channels::Stereo,
        Channels::Surround5_1,
        Channels::Surround7_1,
    ];
}

/// The formats sent to the receiver as they are, instead of decoded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Passthrough {
    pub ac3: bool,
    pub eac3: bool,
    pub dts: bool,
    pub dts_hd: bool,
    pub truehd: bool,
}

impl Passthrough {
    pub fn any(self) -> bool {
        self.ac3 || self.eac3 || self.dts || self.dts_hd || self.truehd
    }
}

/// What the app asks of the audio output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioSettings {
    /// A player adapter's device identifier; `None` is automatic.
    pub device: Option<String>,
    pub channels: Channels,
    pub passthrough: Passthrough,
    /// Only the selected app gets the device, where the output has such a mode.
    pub exclusive: bool,
}

/// The percentage the volume can reach. The server and remote control keep to 0–100.
pub const MAX_VOLUME: f64 = 150.;

#[cfg(test)]
mod tests {
    use super::Channels;

    #[test]
    fn channels_are_saved_by_their_layout() {
        for (channels, text) in [
            (Channels::Auto, "\"auto\""),
            (Channels::Stereo, "\"stereo\""),
            (Channels::Surround5_1, "\"5.1\""),
            (Channels::Surround7_1, "\"7.1\""),
        ] {
            assert_eq!(serde_json::to_string(&channels).unwrap(), text);
            assert_eq!(serde_json::from_str::<Channels>(text).unwrap(), channels);
        }
    }
}
