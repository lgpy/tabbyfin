//! Resolved, engine-independent playback offers.
//!
//! `PlaySpec::resolve` is pure: negotiation, request construction, proxy wrapping, fencing,
//! localization, video surfaces, and player mutations stay at their existing edges. URLs are
//! unwrapped when resolution returns; a shell may apply its proxy policy before engine handoff.

use std::time::Duration;

use jellyfin::{
    PlayMethod, PlaybackInfoResponse,
    models::{MediaSourceInfo, MediaStream, MediaStreamType},
};
use url::Url;

use super::{LanguageOverrides, Picture, PlayOptions, StreamInfo, SubtitleChoice};
use crate::CoreError;
use crate::track_languages::{MediaLanguage, Preference, TrackLanguages};
use crate::tracks::track_number;

/// Selects the requested version from a server offer, or returns a structured refusal.
pub fn playback_source(
    info: PlaybackInfoResponse,
    source_id: Option<&str>,
) -> Result<(MediaSourceInfo, Option<String>), CoreError> {
    if let Some(code) = info.error_code {
        return Err(CoreError::new("server-refused", "player-server-refused").with_arg("code", code));
    }
    let source = info
        .media_sources
        .into_iter()
        .find(|source| source_id.is_none_or(|id| source.id == id))
        .ok_or_else(|| CoreError::new("no-media", "player-no-media"))?;
    Ok((source, info.play_session_id))
}

/// A selected source and its unwrapped stream URL, before track resolution and proxying.
#[derive(Debug, Clone)]
pub struct NegotiatedStream {
    pub source: MediaSourceInfo,
    pub url: Url,
    pub method: PlayMethod,
    pub play_session_id: Option<String>,
}

impl NegotiatedStream {
    pub fn from_source(
        client: &jellyfin::Client,
        item_id: &str,
        source: MediaSourceInfo,
        play_session_id: Option<String>,
    ) -> Result<Self, CoreError> {
        let (url, method) = stream_url(client, item_id, &source, play_session_id.as_deref())?;
        Ok(Self {
            source,
            url,
            method,
            play_session_id,
        })
    }
}

/// The original file when the server allows direct play, else its HLS transcode.
fn stream_url(
    client: &jellyfin::Client,
    item_id: &str,
    source: &MediaSourceInfo,
    play_session_id: Option<&str>,
) -> Result<(Url, PlayMethod), CoreError> {
    if source.supports_direct_play || source.supports_direct_stream {
        return Ok((
            client.stream_url(item_id, &source.id, play_session_id),
            PlayMethod::DirectPlay,
        ));
    }
    let relative = source
        .transcoding_url
        .as_deref()
        .ok_or_else(|| CoreError::new("not-streamable", "player-not-streamable"))?;
    let url = client.transcode_url(relative).map_err(|err| {
        tracing::warn!("the server's transcode can't be played: {err}");
        CoreError::new("not-streamable", "player-not-streamable")
    })?;
    let reasons = query_param(&url, "TranscodeReasons").unwrap_or_default();
    tracing::info!(%reasons, "the server is transcoding");
    Ok((url, PlayMethod::Transcode))
}

/// Automatic audio/subtitle picks made from the device's language defaults.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LanguageTracks {
    /// Jellyfin audio stream index.
    pub audio: Option<i32>,
    /// Jellyfin subtitle stream index; `-1` is the server's Off choice.
    pub subtitle: Option<i32>,
}

impl LanguageTracks {
    /// Selects automatic tracks, leaving explicit user choices to `PlayOptions` itself.
    pub fn select(
        settings: &TrackLanguages,
        media: Option<&MediaLanguage>,
        source: &MediaSourceInfo,
        options: &PlayOptions,
        available: impl Fn(&MediaStream) -> bool,
    ) -> Self {
        let Some(media) = media else { return Self::default() };
        let defaults = settings.defaults(media.kind);
        let select = |automatic, kind, preference: Option<&Preference>| {
            if automatic {
                media.select(source, kind, preference?, &available)
            } else {
                None
            }
        };
        Self {
            audio: select(
                options.audio_stream_index.is_none(),
                MediaStreamType::Audio,
                defaults.audio.as_ref(),
            ),
            subtitle: select(
                options.subtitle == SubtitleChoice::Auto,
                MediaStreamType::Subtitle,
                defaults.subtitles.as_ref(),
            ),
        }
    }

    /// The second negotiation must actually deliver each requested track. The first offer
    /// still works for one a server declines or can only deliver as a different format, so the
    /// two are checked apart.
    pub fn delivered(&self, source: &MediaSourceInfo, url: &Url, method: PlayMethod) -> Self {
        let audio = self.audio.filter(|&index| match method {
            PlayMethod::DirectPlay => track_number(source, MediaStreamType::Audio, index).is_some(),
            PlayMethod::Transcode => {
                query_param(url, "AudioStreamIndex")
                    .and_then(|index| index.parse().ok())
                    .or(source.default_audio_stream_index)
                    == Some(index)
            }
        });
        let subtitle = self.subtitle.filter(|&index| {
            if index == -1 {
                return method == PlayMethod::DirectPlay
                    || !source
                        .media_streams
                        .iter()
                        .any(|stream| stream.delivery_method.as_deref() == Some("Encode"));
            }
            source.media_streams.iter().any(|stream| {
                stream.kind == MediaStreamType::Subtitle
                    && stream.index == index
                    && match method {
                        PlayMethod::DirectPlay => true,
                        PlayMethod::Transcode => match stream.delivery_method.as_deref() {
                            Some("External") => stream.delivery_url.is_some(),
                            Some("Encode") => true,
                            _ => false,
                        },
                    }
            })
        });
        Self { audio, subtitle }
    }
}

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
            converted: options.convert,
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
        Client, ClientInfo, PlayMethod, PlaybackInfoResponse,
        models::{BaseItemDto, MediaSourceInfo, MediaStream, MediaStreamType},
    };
    use serde_json::json;
    use url::Url;

    use super::{LanguageTracks, NegotiatedStream, PlayOffer, PlaySpec, playback_source, query_param};
    use crate::playback::{Aspect, LanguageOverrides, Picture, PlayOptions, SubtitleChoice};
    use crate::track_languages::{MediaLanguage, Preference, TrackLanguages};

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

    fn client() -> Client {
        Client::new(
            "https://example.com/jellyfin",
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "play-spec".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .unwrap()
    }

    #[test]
    fn source_selection_preserves_the_session_and_structures_refusals() {
        let info: PlaybackInfoResponse = serde_json::from_value(json!({
            "PlaySessionId": "session",
            "MediaSources": [{"Id": "other"}, {"Id": "wanted"}],
        }))
        .unwrap();
        let (selected, session) = playback_source(info, Some("wanted")).unwrap();
        assert_eq!(selected.id, "wanted");
        assert_eq!(session.as_deref(), Some("session"));

        let refused: PlaybackInfoResponse = serde_json::from_value(json!({
            "ErrorCode": "NotAllowed",
            "MediaSources": [],
        }))
        .unwrap();
        let error = playback_source(refused, None).unwrap_err();
        assert_eq!(error.code, "server-refused");
        assert_eq!(error.message_id, "player-server-refused");
        assert_eq!(error.args.get("code").map(String::as_str), Some("NotAllowed"));
        assert_eq!(error.args.len(), 1);

        let empty: PlaybackInfoResponse = serde_json::from_value(json!({"MediaSources": []})).unwrap();
        let error = playback_source(empty, None).unwrap_err();
        assert_eq!(error.code, "no-media");
        assert_eq!(error.message_id, "player-no-media");
        assert!(error.args.is_empty());
    }

    #[test]
    fn stream_offers_build_direct_and_transcode_urls_without_tokens() {
        let client = client();
        let mut direct = source(Vec::new(), None, None);
        direct.supports_direct_play = true;
        let direct = NegotiatedStream::from_source(&client, "item", direct, Some("session".into())).unwrap();
        assert_eq!(direct.method, PlayMethod::DirectPlay);
        assert!(direct.url.path().ends_with("/Videos/item/stream"));
        assert_eq!(query_param(&direct.url, "static").as_deref(), Some("true"));
        assert_eq!(query_param(&direct.url, "mediaSourceId").as_deref(), Some("source"));
        assert_eq!(query_param(&direct.url, "playSessionId").as_deref(), Some("session"));
        assert_eq!(direct.play_session_id.as_deref(), Some("session"));

        let mut transcode = source(Vec::new(), None, None);
        transcode.transcoding_url = Some(
            "/Videos/item/master.m3u8?ApiKey=secret&VideoCodec=h264&TranscodeReasons=VideoCodecNotSupported".into(),
        );
        let transcode = NegotiatedStream::from_source(&client, "item", transcode, None).unwrap();
        assert_eq!(transcode.method, PlayMethod::Transcode);
        assert!(transcode.url.path().ends_with("/Videos/item/master.m3u8"));
        assert_eq!(query_param(&transcode.url, "ApiKey"), None);
        assert_eq!(query_param(&transcode.url, "VideoCodec").as_deref(), Some("h264"));
        assert!(
            !transcode.url.as_str().contains("secret"),
            "the API key stays out of the URL"
        );

        let mut missing = source(Vec::new(), None, None);
        missing.transcoding_url = None;
        let mut foreign = source(Vec::new(), None, None);
        foreign.transcoding_url = Some("https://evil.example/master.m3u8?ApiKey=secret".into());
        for source in [missing, foreign] {
            let error = NegotiatedStream::from_source(&client, "item", source, None).unwrap_err();
            assert_eq!(error.code, "not-streamable");
            assert_eq!(error.message_id, "player-not-streamable");
            assert!(error.args.is_empty(), "URL and source details stay out of the error");
        }
    }

    #[test]
    fn language_selection_honors_preferences_availability_and_explicit_choices() {
        let movie: BaseItemDto = serde_json::from_value(json!({"Id": "movie", "Type": "Movie"})).unwrap();
        let media = MediaLanguage::from_items(&movie, None).unwrap();
        let mut settings = TrackLanguages::default();
        settings.movie.audio = Some(Preference::Language("en".into()));
        settings.movie.subtitles = Some(Preference::Language("fr".into()));
        let mut english = stream(1, "Audio", None);
        english.language = Some("eng".into());
        let mut japanese = stream(2, "Audio", None);
        japanese.language = Some("jpn".into());
        let mut french = stream(3, "Subtitle", Some("External"));
        french.language = Some("fre".into());
        let source = source(vec![english, japanese, french], Some(1), Some(-1));

        let selected = LanguageTracks::select(&settings, Some(&media), &source, &PlayOptions::default(), |_| true);
        assert_eq!(
            selected,
            LanguageTracks {
                audio: Some(1),
                subtitle: Some(3),
            }
        );
        let unavailable = LanguageTracks::select(&settings, Some(&media), &source, &PlayOptions::default(), |stream| {
            stream.kind != MediaStreamType::Subtitle
        });
        assert_eq!(unavailable.audio, Some(1));
        assert_eq!(unavailable.subtitle, None);

        let explicit = PlayOptions {
            audio_stream_index: Some(2),
            subtitle: SubtitleChoice::Stream(3),
            ..PlayOptions::default()
        };
        assert_eq!(
            LanguageTracks::select(&settings, Some(&media), &source, &explicit, |_| true),
            LanguageTracks::default(),
            "explicit choices are not duplicated as automatic language picks"
        );
    }

    #[test]
    fn delivered_tracks_follow_the_method_and_actual_transcode_delivery() {
        let external = stream(3, "Subtitle", Some("External"));
        let source = source(
            vec![
                stream(2, "Audio", None),
                external,
                stream(4, "Subtitle", Some("Encode")),
            ],
            Some(2),
            Some(-1),
        );
        let tracks = LanguageTracks {
            audio: Some(2),
            subtitle: Some(3),
        };
        let direct = Url::parse("https://example.com/videos/item").unwrap();
        assert_eq!(tracks.delivered(&source, &direct, PlayMethod::DirectPlay), tracks);

        let transcode = Url::parse("https://example.com/videos/master.m3u8").unwrap();
        assert_eq!(
            tracks.delivered(&source, &transcode, PlayMethod::Transcode),
            LanguageTracks {
                audio: Some(2),
                subtitle: None,
            },
            "the source default delivers audio, but an External subtitle without a URL does not"
        );
        let wrong_audio = Url::parse("https://example.com/videos/master.m3u8?AudioStreamIndex=1").unwrap();
        assert_eq!(
            tracks.delivered(&source, &wrong_audio, PlayMethod::Transcode),
            LanguageTracks::default()
        );

        let off = LanguageTracks {
            audio: None,
            subtitle: Some(-1),
        };
        assert_eq!(
            off.delivered(&source, &direct, PlayMethod::DirectPlay).subtitle,
            Some(-1)
        );
        assert_eq!(
            off.delivered(&source, &transcode, PlayMethod::Transcode).subtitle,
            None,
            "a transcode with an encoded subtitle cannot deliver Off as a separate track"
        );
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
