//! Stream setup data shared by playback shells.

use jellyfin::PlayMethod;

/// How the session's stream was set up, for switching tracks.
#[derive(Debug, Clone, Default)]
pub struct StreamInfo {
    pub method: PlayMethod,
    pub from_disk: bool,
    /// External subtitle stream indexes, in engine track order after the tracks embedded in the
    /// stream.
    pub subtitle_files: Vec<i32>,
    /// A subtitle the transcoder burns into the video.
    pub burned_subtitle: Option<i32>,
    /// Why the server transcodes (`TranscodeReasons` of its URL, e.g. `VideoCodecNotSupported`).
    pub transcode_reasons: Vec<String>,
    /// The codecs the transcode produces (`VideoCodec` and `AudioCodec` of its URL).
    pub transcode_video_codec: Option<String>,
    pub transcode_audio_codec: Option<String>,
    /// Tracks picked by a device default are kept out of Jellyfin's remembered selections.
    pub language_overrides: LanguageOverrides,
}

/// Which automatic track choices came from a device default rather than an explicit user pick.
#[derive(Debug, Clone, Copy, Default)]
pub struct LanguageOverrides {
    pub audio: bool,
    pub subtitle: bool,
}

#[cfg(test)]
mod tests {
    use jellyfin::PlayMethod;

    use super::StreamInfo;

    #[test]
    fn a_default_stream_is_direct_play_with_no_overrides() {
        let stream = StreamInfo::default();
        assert_eq!(stream.method, PlayMethod::DirectPlay);
        assert!(!stream.from_disk);
        assert!(stream.subtitle_files.is_empty());
        assert_eq!(stream.burned_subtitle, None);
        assert!(stream.transcode_reasons.is_empty());
        assert_eq!(stream.transcode_video_codec, None);
        assert_eq!(stream.transcode_audio_codec, None);
        assert!(!stream.language_overrides.audio);
        assert!(!stream.language_overrides.subtitle);
    }
}
