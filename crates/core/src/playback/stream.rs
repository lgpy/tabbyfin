//! Stream setup data shared by playback shells.

use jellyfin::{
    PlayMethod,
    models::{MediaSourceInfo, MediaStreamType},
};

/// How the session's stream was set up, for switching tracks.
#[derive(Debug, Clone, Default)]
pub struct StreamInfo {
    pub method: PlayMethod,
    pub from_disk: bool,
    /// The server converts it because the device failed to decode the file (`PlayOptions::convert`).
    pub converted: bool,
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

/// How the negotiated stream reaches the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryMethod {
    DirectPlay,
    DirectStream,
    Transcode,
}

impl DeliveryMethod {
    /// Direct play when the server can serve the file as is; direct stream when it only has to
    /// remux it.
    pub fn of(source: &MediaSourceInfo, stream: &StreamInfo) -> Self {
        if stream.method == PlayMethod::Transcode {
            DeliveryMethod::Transcode
        } else if !source.supports_direct_play && source.supports_direct_stream {
            DeliveryMethod::DirectStream
        } else {
            DeliveryMethod::DirectPlay
        }
    }
}

/// Which automatic track choices came from a device default rather than an explicit user pick.
#[derive(Debug, Clone, Copy, Default)]
pub struct LanguageOverrides {
    pub audio: bool,
    pub subtitle: bool,
}

/// Whether a session starts with deinterlacing on: when the server says the video stream is
/// interlaced and direct play receives it as it is. A transcode comes out of the server's encoder
/// already progressive.
pub fn deinterlaces_by_default(source: &MediaSourceInfo, method: PlayMethod) -> bool {
    method == PlayMethod::DirectPlay
        && source
            .media_streams
            .iter()
            .any(|stream| stream.kind == MediaStreamType::Video && stream.is_interlaced)
}

#[cfg(test)]
mod tests {
    use jellyfin::{PlayMethod, models::MediaSourceInfo};
    use serde_json::json;

    use super::{DeliveryMethod, StreamInfo, deinterlaces_by_default};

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

    #[test]
    fn delivery_method_honors_transcode_and_source_capabilities() {
        let source = |direct_play, direct_stream| -> MediaSourceInfo {
            serde_json::from_value(json!({
                "Id": "s",
                "SupportsDirectPlay": direct_play,
                "SupportsDirectStream": direct_stream,
            }))
            .unwrap()
        };
        let direct = StreamInfo::default();
        assert_eq!(
            DeliveryMethod::of(&source(true, false), &direct),
            DeliveryMethod::DirectPlay
        );
        assert_eq!(
            DeliveryMethod::of(&source(false, true), &direct),
            DeliveryMethod::DirectStream
        );
        assert_eq!(
            DeliveryMethod::of(&source(true, true), &direct),
            DeliveryMethod::DirectPlay
        );
        // The existing fallback when the source advertises neither capability.
        assert_eq!(
            DeliveryMethod::of(&source(false, false), &direct),
            DeliveryMethod::DirectPlay
        );

        let transcode = StreamInfo {
            method: PlayMethod::Transcode,
            ..StreamInfo::default()
        };
        for (direct_play, direct_stream) in [(true, true), (false, true), (false, false)] {
            assert_eq!(
                DeliveryMethod::of(&source(direct_play, direct_stream), &transcode),
                DeliveryMethod::Transcode
            );
        }
    }

    #[test]
    fn deinterlacing_starts_on_for_an_interlaced_stream_played_as_it_is() {
        let source = |interlaced: bool| -> MediaSourceInfo {
            serde_json::from_value(json!({
                "Id": "s",
                "MediaStreams": [{ "Index": 0, "Type": "Video", "IsInterlaced": interlaced }],
            }))
            .unwrap()
        };
        assert!(deinterlaces_by_default(&source(true), PlayMethod::DirectPlay));
        assert!(!deinterlaces_by_default(&source(false), PlayMethod::DirectPlay));
        // A transcode is already progressive.
        assert!(!deinterlaces_by_default(&source(true), PlayMethod::Transcode));
        // The server leaves the field out of a stream it didn't probe.
        let unknown: MediaSourceInfo = serde_json::from_value(json!({
            "Id": "s",
            "MediaStreams": [{ "Index": 0, "Type": "Video", "IsInterlaced": null }],
        }))
        .unwrap();
        assert!(!deinterlaces_by_default(&unknown, PlayMethod::DirectPlay));
    }
}
