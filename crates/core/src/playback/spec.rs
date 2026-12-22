//! Resolved, engine-independent playback offers.
//!
//! `PlaySpec::resolve` is pure: negotiation, request construction, proxy wrapping, fencing,
//! localization, video surfaces, and player mutations stay at their existing edges. URLs are
//! unwrapped when resolution returns; a shell may apply its proxy policy before engine handoff.

use std::time::Duration;

use jellyfin::{
    PlayMethod,
    models::{MediaSourceInfo, MediaStream},
};
use url::Url;

use super::{LanguageOverrides, Picture, PlayOptions, StreamInfo, SubtitleChoice};

/// An already-selected offer and the automatic language picks made during negotiation.
#[derive(Debug)]
pub struct PlayOffer {
    pub source: MediaSourceInfo,
    /// Main stream URL before the shell applies its proxy policy.
    pub url: Url,
    pub method: PlayMethod,
    pub play_session_id: Option<String>,
    /// External subtitle streams and their unwrapped URLs, in engine file order.
    pub subtitle_files: Vec<(MediaStream, Url)>,
    pub from_disk: bool,
    pub language_audio: Option<i32>,
    pub language_subtitle: Option<i32>,
}

/// The resolved "what to open", with no player, proxy, UI, or localized error types.
#[derive(Debug, Clone)]
pub struct PlaySpec {
    pub source: MediaSourceInfo,
    pub url: Url,
    pub method: PlayMethod,
    pub play_session_id: Option<String>,
    pub start: Option<Duration>,
    /// Resolved Jellyfin audio stream index.
    pub audio: Option<i32>,
    pub subtitle: SubtitleChoice,
    pub subtitle_files: Vec<(MediaStream, Url)>,
    pub stream: StreamInfo,
    pub picture: Picture,
    pub from_disk: bool,
}

impl PlaySpec {
    /// Resolves explicit options, automatic language picks, and server defaults into one offer.
    /// This performs no I/O and does not wrap URLs or mutate a player.
    pub fn resolve(offer: PlayOffer, options: &PlayOptions) -> Self {
        let PlayOffer {
            source,
            url,
            method,
            play_session_id,
            subtitle_files,
            from_disk,
            language_audio,
            language_subtitle,
        } = offer;
        // The device's language defaults fill in automatic choices first. The server then supplies
        // its defaults, including its subtitle mode. A transcode names its audio track in the URL.
        let audio = options.audio_stream_index.or(language_audio).or_else(|| match method {
            PlayMethod::Transcode => query_param(&url, "AudioStreamIndex").and_then(|i| i.parse().ok()),
            PlayMethod::DirectPlay => source.default_audio_stream_index,
        });
        let subtitle = match (
            options.subtitle,
            language_subtitle.or(source.default_subtitle_stream_index),
        ) {
            (SubtitleChoice::Auto, Some(-1)) => SubtitleChoice::Off,
            (SubtitleChoice::Auto, Some(index)) => SubtitleChoice::Stream(index),
            (choice, _) => choice,
        };
        let stream = StreamInfo {
            method,
            from_disk,
            language_overrides: LanguageOverrides {
                audio: options.language_overrides.audio || language_audio.is_some(),
                subtitle: options.language_overrides.subtitle || language_subtitle.is_some(),
            },
            subtitle_files: subtitle_files.iter().map(|(stream, _)| stream.index).collect(),
            burned_subtitle: (method == PlayMethod::Transcode)
                .then(|| {
                    source
                        .media_streams
                        .iter()
                        .find(|s| s.delivery_method.as_deref() == Some("Encode"))
                })
                .flatten()
                .map(|s| s.index),
            transcode_reasons: (method == PlayMethod::Transcode)
                .then(|| query_param(&url, "TranscodeReasons"))
                .flatten()
                .map(|reasons| {
                    reasons
                        .split(',')
                        .filter(|r| !r.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            transcode_video_codec: (method == PlayMethod::Transcode)
                .then(|| first_codec(&url, "VideoCodec"))
                .flatten(),
            transcode_audio_codec: (method == PlayMethod::Transcode)
                .then(|| first_codec(&url, "AudioCodec"))
                .flatten(),
        };
        let picture = Picture::starting(options.picture.as_ref(), &source, &stream, subtitle);
        Self {
            source,
            url,
            method,
            play_session_id,
            start: options.start,
            audio,
            subtitle,
            subtitle_files,
            stream,
            picture,
            from_disk,
        }
    }
}

/// The first of a transcoding URL's comma-separated codecs (`VideoCodec=h264`).
fn first_codec(url: &Url, name: &str) -> Option<String> {
    query_param(url, name)?
        .split(',')
        .next()
        .filter(|codec| !codec.is_empty())
        .map(str::to_owned)
}

/// A decoded query parameter, owned so callers can parse or split it without borrowing the URL.
pub fn query_param(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

#[cfg(test)]
mod tests {
    use jellyfin::{
        PlayMethod,
        models::{MediaSourceInfo, MediaStream},
    };
    use serde_json::json;
    use url::Url;

    use super::{PlayOffer, PlaySpec, query_param};
    use crate::playback::{Aspect, LanguageOverrides, Picture, PlayOptions, SubtitleChoice};

    fn stream(index: i32, kind: &str, delivery: Option<&str>) -> MediaStream {
        serde_json::from_value(json!({
            "Index": index,
            "Type": kind,
            "DeliveryMethod": delivery,
        }))
        .unwrap()
    }

    fn source(streams: Vec<MediaStream>, default_audio: Option<i32>, default_subtitle: Option<i32>) -> MediaSourceInfo {
        let source: MediaSourceInfo = serde_json::from_value(json!({
            "Id": "source",
            "DefaultAudioStreamIndex": default_audio,
            "DefaultSubtitleStreamIndex": default_subtitle,
        }))
        .unwrap();
        MediaSourceInfo {
            media_streams: streams,
            ..source
        }
    }

    fn offer(source: MediaSourceInfo, url: &str, method: PlayMethod) -> PlayOffer {
        PlayOffer {
            source,
            url: Url::parse(url).unwrap(),
            method,
            play_session_id: Some("session".into()),
            subtitle_files: Vec::new(),
            from_disk: false,
            language_audio: None,
            language_subtitle: None,
        }
    }

    #[test]
    fn direct_resolution_preserves_explicit_choices_and_carried_picture() {
        let mut video = stream(0, "Video", None);
        video.is_interlaced = true;
        let source = source(
            vec![video, stream(1, "Audio", None), stream(3, "Audio", None)],
            Some(1),
            Some(8),
        );
        let mut offer = offer(
            source,
            "https://server/videos/item?VideoCodec=ignored",
            PlayMethod::DirectPlay,
        );
        offer.from_disk = true;
        offer.language_audio = Some(2);
        offer.language_subtitle = Some(5);
        offer.subtitle_files = vec![
            (stream(4, "Subtitle", None), Url::parse("file:///four.srt").unwrap()),
            (stream(6, "Subtitle", None), Url::parse("file:///six.srt").unwrap()),
        ];
        let options = PlayOptions {
            start: Some(std::time::Duration::from_secs(12)),
            audio_stream_index: Some(3),
            subtitle: SubtitleChoice::Stream(4),
            picture: Some(Picture {
                source_id: "source".into(),
                aspect: Aspect::Fill,
                ..Picture::default()
            }),
            ..PlayOptions::default()
        };

        let spec = PlaySpec::resolve(offer, &options);
        assert_eq!(spec.start, Some(std::time::Duration::from_secs(12)));
        assert_eq!(spec.audio, Some(3), "the explicit pick beats the language pick");
        assert_eq!(spec.subtitle, SubtitleChoice::Stream(4));
        assert!(spec.from_disk && spec.stream.from_disk);
        assert_eq!(spec.stream.subtitle_files, [4, 6]);
        assert!(spec.stream.language_overrides.audio);
        assert!(spec.stream.language_overrides.subtitle);
        assert_eq!(spec.stream.burned_subtitle, None);
        assert!(spec.stream.transcode_reasons.is_empty());
        assert_eq!(spec.stream.transcode_video_codec, None);
        assert_eq!(spec.picture.aspect, Aspect::Fill);
        assert!(spec.picture.deinterlace, "direct interlaced video defaults on");
        assert_eq!(spec.picture.source_id, "source");
    }

    #[test]
    fn transcode_resolution_reads_url_defaults_reasons_and_first_codecs() {
        let source = source(vec![stream(10, "Subtitle", Some("Encode"))], Some(7), Some(8));
        let offer = offer(
            source,
            "https://server/videos/master.m3u8?AudioStreamIndex=9&TranscodeReasons=VideoCodecNotSupported,,AudioCodecNotSupported&VideoCodec=h264,hevc&AudioCodec=aac,mp3",
            PlayMethod::Transcode,
        );

        let spec = PlaySpec::resolve(offer, &PlayOptions::default());
        assert_eq!(spec.audio, Some(9), "the transcode URL beats the source default");
        assert_eq!(spec.subtitle, SubtitleChoice::Stream(8));
        assert_eq!(spec.play_session_id.as_deref(), Some("session"));
        assert_eq!(spec.method, PlayMethod::Transcode);
        assert_eq!(spec.stream.burned_subtitle, Some(10));
        assert_eq!(
            spec.stream.transcode_reasons,
            ["VideoCodecNotSupported", "AudioCodecNotSupported"]
        );
        assert_eq!(spec.stream.transcode_video_codec.as_deref(), Some("h264"));
        assert_eq!(spec.stream.transcode_audio_codec.as_deref(), Some("aac"));
        assert!(!spec.stream.language_overrides.audio);
        assert!(!spec.stream.language_overrides.subtitle);
        assert!(!spec.picture.deinterlace, "a transcode is already progressive");
    }

    #[test]
    fn automatic_off_and_language_override_flags_share_the_same_resolution() {
        let source = source(vec![stream(7, "Audio", None)], Some(7), Some(8));
        let mut offer = offer(source, "https://server/videos/item", PlayMethod::DirectPlay);
        offer.language_subtitle = Some(-1);
        let options = PlayOptions {
            language_overrides: LanguageOverrides {
                audio: true,
                subtitle: false,
            },
            ..PlayOptions::default()
        };

        let spec = PlaySpec::resolve(offer, &options);
        assert_eq!(spec.audio, Some(7));
        assert_eq!(
            spec.subtitle,
            SubtitleChoice::Off,
            "the language -1 beats the server default"
        );
        assert!(
            spec.stream.language_overrides.audio,
            "the carried option remains marked"
        );
        assert!(
            spec.stream.language_overrides.subtitle,
            "the device pick remains marked"
        );
        assert_eq!(query_param(&spec.url, "missing"), None);
    }
}
