//! The informational properties mpv reports for the playing stream.

/// The mpv properties [`Stats::parse`] reads, in order.
pub const STATS_PROPERTIES: [&str; 11] = [
    "hwdec-current",
    "video-params/w",
    "video-params/h",
    "container-fps",
    "video-bitrate",
    "audio-bitrate",
    "video-params/gamma",
    "audio-params/hr-channels",
    "frame-drop-count",
    "decoder-frame-drop-count",
    "demuxer-cache-duration",
];

/// What mpv reported at the last poll.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    /// The hardware decoder in use; `no` or empty for software decoding.
    pub hwdec: Option<String>,
    pub size: Option<(u32, u32)>,
    pub fps: Option<f64>,
    /// Bits per second.
    pub video_bitrate: Option<f64>,
    pub audio_bitrate: Option<f64>,
    /// The video's transfer function: `pq` and `hlg` are HDR.
    pub gamma: Option<String>,
    /// The audio's layout in words, e.g. `5.1(side)`.
    pub channels: Option<String>,
    /// Frames dropped by the decoder and the video output together.
    pub dropped: Option<u64>,
    /// Seconds of video read ahead.
    pub buffered: Option<f64>,
}

impl Stats {
    /// From the values of [`STATS_PROPERTIES`], in order.
    pub fn parse(values: &[Option<String>]) -> Self {
        let text = |i: usize| values.get(i).cloned().flatten().filter(|v| !v.is_empty());
        let number = |i: usize| text(i).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        let whole = |i: usize| number(i).map(|v| v.max(0.) as u64);
        let size = whole(1).zip(whole(2)).filter(|&(w, h)| w > 0 && h > 0);
        let drops = [whole(8), whole(9)];
        Stats {
            hwdec: text(0),
            size: size.map(|(w, h)| (w as u32, h as u32)),
            fps: number(3).filter(|&fps| fps > 0.),
            video_bitrate: number(4).filter(|&bits| bits > 0.),
            audio_bitrate: number(5).filter(|&bits| bits > 0.),
            gamma: text(6),
            channels: text(7),
            dropped: drops.iter().any(Option::is_some).then(|| drops.iter().flatten().sum()),
            buffered: number(10).map(|seconds| seconds.max(0.)),
        }
    }

    /// Whether mpv answered with anything at all.
    pub fn any(&self) -> bool {
        *self != Stats::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{STATS_PROPERTIES, Stats};

    fn values(pairs: &[(&str, &str)]) -> Vec<Option<String>> {
        STATS_PROPERTIES
            .iter()
            .map(|name| {
                pairs
                    .iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| (*value).to_owned())
            })
            .collect()
    }

    #[test]
    fn mpvs_text_becomes_numbers() {
        let stats = Stats::parse(&values(&[
            ("hwdec-current", "d3d11va"),
            ("video-params/w", "1920"),
            ("video-params/h", "1080"),
            ("container-fps", "23.976024"),
            ("video-bitrate", "7636775"),
            ("video-params/gamma", "pq"),
            ("frame-drop-count", "2"),
            ("decoder-frame-drop-count", "3"),
            ("demuxer-cache-duration", "12.25"),
        ]));
        assert_eq!(stats.hwdec.as_deref(), Some("d3d11va"));
        assert_eq!(stats.size, Some((1920, 1080)));
        assert_eq!(stats.dropped, Some(5));
        assert_eq!(stats.buffered, Some(12.25));
        assert_eq!(stats.audio_bitrate, None);
        // Nothing playing yet: nothing known.
        assert!(!Stats::parse(&values(&[])).any());
        assert_eq!(Stats::parse(&values(&[("video-params/w", "1920")])).size, None);
    }

    #[test]
    fn invalid_numbers_are_ignored_and_negative_values_clamp() {
        let stats = Stats::parse(&values(&[
            ("video-params/w", "-1920"),
            ("video-params/h", "1080"),
            ("container-fps", "NaN"),
            ("video-bitrate", "inf"),
            ("audio-bitrate", "-5"),
            ("frame-drop-count", "-2"),
            ("decoder-frame-drop-count", "not a number"),
            ("demuxer-cache-duration", "-3.5"),
        ]));
        assert_eq!(stats.size, None);
        assert_eq!(stats.fps, None);
        assert_eq!(stats.video_bitrate, None);
        assert_eq!(stats.audio_bitrate, None);
        assert_eq!(stats.dropped, Some(0));
        assert_eq!(stats.buffered, Some(0.));
    }
}
