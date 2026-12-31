//! Headless playback-spec negotiation harness.
//!
//! This is a state/input/element harness, not a production player or playback controller. The
//! shell supplies the server's playback-info offer, the device's language defaults, and the play
//! options as fixtures; the fixture keys S/L/N/D/R run the core's engine-independent negotiation —
//! `playback_source`, `LanguageTracks::select`, `NegotiatedStream::from_source`,
//! `LanguageTracks::delivered`, the external subtitle files, and `PlaySpec::resolve` — against a
//! local fake `jellyfin::Client` that only builds URLs, and the view projects each step's result
//! into elements. No request leaves the process. S/L/N/D/R are fixture inputs, not proposed
//! production bindings.
//!
//! UNRUN boundaries, explicit:
//! - no real mpv or Media3 engine open, no player process, no raw mpv commands;
//! - no windowed Rune run and no GPU: the headless runtime only;
//! - no real Jellyfin server: the offer is injected as a fixture and the client never sends a
//!   request (no `playback_info` call, and no second-negotiation retry — delivery is checked
//!   against the first offer's URL, which is what the app's retry would confirm);
//! - no Android, no loopback stream proxy, no progress reporting, no from-disk playback.

use jellyfin::{
    Client, ClientInfo, PlayMethod, PlaybackInfoResponse,
    models::{MediaSourceInfo, MediaStreamType},
};
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::CoreError;
use tabbyfin_core::playback::{
    LanguageTracks, NegotiatedStream, PlayOffer, PlayOptions, PlaySpec, SubtitleChoice, playback_source, query_param,
};
use tabbyfin_core::track_languages::{MediaLanguage, TrackLanguages};

/// The item the fixtures negotiate for, as in core's own spec tests.
const ITEM: &str = "item";

/// A local fake client: it only builds URLs, and no request is ever made with it.
fn client() -> Client {
    Client::new(
        "https://example.com/jellyfin",
        ClientInfo {
            client: "Tabbyfin".into(),
            device: "rune-harness".into(),
            device_id: "playback-spec".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        },
    )
    .expect("a valid harness server URL")
}

/// Shell-supplied fixtures and the core-owned negotiation results projected from them.
#[derive(Default)]
pub struct State {
    /// The server's playback-info offer, injected by the tests like core's own fixtures.
    pub info: Option<PlaybackInfoResponse>,
    /// The requested version, if any.
    pub source_id: Option<String>,
    /// The device's language defaults and the item's media language.
    pub settings: TrackLanguages,
    pub media: Option<MediaLanguage>,
    /// The explicit play options.
    pub options: PlayOptions,
    /// Results of each negotiation step, projected into elements by the view.
    source: Option<MediaSourceInfo>,
    session: Option<String>,
    stream: Option<NegotiatedStream>,
    language: Option<LanguageTracks>,
    delivered: Option<LanguageTracks>,
    spec: Option<PlaySpec>,
    error: Option<CoreError>,
    action: Option<String>,
}

impl State {
    /// S: picks the requested version out of the shell-supplied offer.
    fn select(&mut self) -> bool {
        self.source = None;
        self.session = None;
        self.stream = None;
        self.language = None;
        self.delivered = None;
        self.spec = None;
        self.error = None;
        let Some(info) = self.info.clone() else {
            self.action = Some("no-offer".into());
            return false;
        };
        match playback_source(info, self.source_id.as_deref()) {
            Ok((source, session)) => {
                self.source = Some(source);
                self.session = session;
                self.action = Some("selected".into());
                true
            }
            Err(err) => {
                self.action = Some(format!("refused-{}", err.code));
                self.error = Some(err);
                false
            }
        }
    }

    /// L: automatic language picks over the selected source, leaving explicit choices to the
    /// options themselves.
    fn pick(&mut self) -> bool {
        self.delivered = None;
        self.spec = None;
        let Some(source) = &self.source else {
            self.action = Some("no-source".into());
            return false;
        };
        self.language = Some(LanguageTracks::select(
            &self.settings,
            self.media.as_ref(),
            source,
            &self.options,
            |_| true,
        ));
        self.action = Some("picked".into());
        true
    }

    /// N: builds the stream URL and method off the local fake client.
    fn negotiate(&mut self) -> bool {
        self.delivered = None;
        self.spec = None;
        self.error = None;
        let Some(source) = self.source.clone() else {
            self.action = Some("no-source".into());
            return false;
        };
        match NegotiatedStream::from_source(&client(), ITEM, source, self.session.clone()) {
            Ok(stream) => {
                self.stream = Some(stream);
                self.action = Some("negotiated".into());
                true
            }
            Err(err) => {
                self.stream = None;
                self.action = Some(format!("refused-{}", err.code));
                self.error = Some(err);
                false
            }
        }
    }

    /// D: checks the negotiated stream actually delivers the language picks.
    fn check(&mut self) -> bool {
        self.spec = None;
        let (Some(language), Some(stream)) = (self.language, &self.stream) else {
            self.action = Some("no-picks".into());
            return false;
        };
        self.delivered = Some(language.delivered(&stream.source, &stream.url, stream.method));
        self.action = Some("checked".into());
        true
    }

    /// R: collects the external subtitle files and resolves the offer into a play spec. The
    /// language tracks of the offer are the delivered picks, the headless stand-in for the
    /// tracks the app's second negotiation would settle on.
    fn resolve(&mut self) -> bool {
        let Some(stream) = self.stream.clone() else {
            self.action = Some("no-stream".into());
            return false;
        };
        let client = client();
        let subtitle_files: Vec<_> = stream
            .source
            .media_streams
            .iter()
            .filter(|s| s.kind == MediaStreamType::Subtitle)
            .filter_map(|s| {
                let url = match stream.method {
                    PlayMethod::DirectPlay if s.is_external_file() => client.subtitle_url(ITEM, &stream.source.id, s),
                    PlayMethod::Transcode if s.delivery_method.as_deref() == Some("External") => {
                        match client.transcode_url(s.delivery_url.as_deref()?) {
                            Ok(url) => url,
                            Err(_) => return None,
                        }
                    }
                    _ => return None,
                };
                Some((s.clone(), url))
            })
            .collect();
        let language = self.delivered.unwrap_or_default();
        let offer = PlayOffer {
            source: stream.source.clone(),
            url: stream.url.clone(),
            method: stream.method,
            play_session_id: stream.play_session_id.clone(),
            subtitle_files,
            from_disk: false,
            language_audio: language.audio,
            language_subtitle: language.subtitle,
        };
        self.spec = Some(PlaySpec::resolve(offer, &self.options));
        self.action = Some("resolved".into());
        true
    }
}

/// S/L/N/D/R are only fixture mappings around the shared negotiation.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    let step: fn(&mut State) -> bool = match &event.key {
        Key::Text(key) if key == "s" => State::select,
        Key::Text(key) if key == "l" => State::pick,
        Key::Text(key) if key == "n" => State::negotiate,
        Key::Text(key) if key == "d" => State::check,
        Key::Text(key) if key == "r" => State::resolve,
        _ => return false,
    };
    step(state);
    true
}

/// Projects one optional track index the way the tests assert it.
fn track_key(label: &str, kind: &str, index: Option<i32>) -> String {
    match index {
        Some(index) => format!("{label}-{kind}-{index}"),
        None => format!("{label}-{kind}-none"),
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    if let Some(error) = &state.error {
        page = page.child(text(error.code.as_str()).key(format!("error-{}", error.code)));
    }
    if let Some(source) = &state.source {
        page = page.child(text(source.id.as_str()).key(format!("source-{}", source.id)));
    }
    if let Some(session) = &state.session {
        page = page.child(text(session.as_str()).key(format!("session-{session}")));
    }
    if let Some(stream) = &state.stream {
        let method = match stream.method {
            PlayMethod::DirectPlay => "direct",
            PlayMethod::Transcode => "transcode",
        };
        page = page.child(text(method).key(format!("method-{method}")));
        for name in [
            "static",
            "mediaSourceId",
            "playSessionId",
            "AudioStreamIndex",
            "VideoCodec",
            "AudioCodec",
            "TranscodeReasons",
        ] {
            if let Some(value) = query_param(&stream.url, name) {
                page = page.child(text(value.as_str()).key(format!("param-{name}-{value}")));
            }
        }
    }
    for (label, tracks) in [("lang", state.language), ("delivered", state.delivered)] {
        if let Some(tracks) = tracks {
            for (kind, index) in [("audio", tracks.audio), ("subtitle", tracks.subtitle)] {
                let key = track_key(label, kind, index);
                page = page.child(text(key.as_str()).key(key));
            }
        }
    }
    if let Some(spec) = &state.spec {
        let audio = track_key("spec", "audio", spec.audio);
        page = page.child(text(audio.as_str()).key(audio));
        let subtitle = match spec.subtitle {
            SubtitleChoice::Auto => "auto".to_owned(),
            SubtitleChoice::Off => "off".to_owned(),
            SubtitleChoice::Stream(index) => format!("stream-{index}"),
        };
        page = page.child(text(subtitle.as_str()).key(format!("spec-subtitle-{subtitle}")));
        if spec.stream.language_overrides.audio {
            page = page.child(text("audio").key("override-audio"));
        }
        if spec.stream.language_overrides.subtitle {
            page = page.child(text("subtitle").key("override-subtitle"));
        }
        if let Some(burned) = spec.stream.burned_subtitle {
            let burned = format!("burned-{burned}");
            page = page.child(text(burned.as_str()).key(burned));
        }
        for reason in &spec.stream.transcode_reasons {
            page = page.child(text(reason.as_str()).key(format!("reason-{reason}")));
        }
        if let Some(codec) = &spec.stream.transcode_video_codec {
            page = page.child(text(codec.as_str()).key(format!("video-codec-{codec}")));
        }
        if let Some(codec) = &spec.stream.transcode_audio_codec {
            page = page.child(text(codec.as_str()).key(format!("audio-codec-{codec}")));
        }
        for index in &spec.stream.subtitle_files {
            let file = format!("file-{index}");
            page = page.child(text(file.as_str()).key(file));
        }
        let deinterlace = if spec.picture.deinterlace { "on" } else { "off" };
        page = page.child(text(deinterlace).key(format!("deinterlace-{deinterlace}")));
        if let Some(start) = spec.start {
            let start = format!("start-{}", start.as_secs());
            page = page.child(text(start.as_str()).key(start));
        }
    }
    page
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune playback spec harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::{
        PlaybackInfoResponse,
        models::{BaseItemDto, MediaSourceInfo, MediaStream, MediaStreamType},
    };
    use rune::{Env, Mods};
    use serde_json::json;
    use tabbyfin_core::playback::LanguageOverrides;
    use tabbyfin_core::track_languages::Preference;
    use tabbyfin_core::tracks::track_number;

    use super::*;

    /// The same stream fixture core's spec tests build.
    fn stream(index: i32, kind: &str, delivery: Option<&str>) -> MediaStream {
        serde_json::from_value(json!({
            "Index": index,
            "Type": kind,
            "DeliveryMethod": delivery,
        }))
        .unwrap()
    }

    /// A stream that is a file beside the media, not a track embedded in it.
    fn external_stream(index: i32, kind: &str) -> MediaStream {
        serde_json::from_value(json!({
            "Index": index,
            "Type": kind,
            "IsExternal": true,
        }))
        .unwrap()
    }

    /// The same source fixture core's spec tests build.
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

    /// Wraps a source in the playback-info offer the shell would have fetched.
    fn info(source: MediaSourceInfo) -> PlaybackInfoResponse {
        serde_json::from_value(json!({
            "PlaySessionId": "session",
            "MediaSources": [source],
        }))
        .unwrap()
    }

    fn movie() -> MediaLanguage {
        let movie: BaseItemDto = serde_json::from_value(json!({"Id": "movie", "Type": "Movie"})).unwrap();
        MediaLanguage::from_items(&movie, None).unwrap()
    }

    fn runtime() -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(State::default())
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn press(rt: &mut rune::Runtime<State>, key: &str) {
        rt.key(KeyEvent {
            key: Key::Text(key.to_owned()),
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    #[test]
    fn source_selection_projects_the_version_session_and_structured_refusals() {
        let mut rt = runtime();
        let offer: PlaybackInfoResponse = serde_json::from_value(json!({
            "PlaySessionId": "session",
            "MediaSources": [{"Id": "other"}, {"Id": "wanted"}],
        }))
        .unwrap();
        rt.update(|state, _| {
            state.info = Some(offer);
            state.source_id = Some("wanted".into());
        });
        press(&mut rt, "s");
        assert_eq!(keys(&rt, "action-"), ["action-selected"]);
        assert_eq!(keys(&rt, "source-"), ["source-wanted"]);
        assert_eq!(keys(&rt, "session-"), ["session-session"]);

        let refused: PlaybackInfoResponse = serde_json::from_value(json!({
            "ErrorCode": "NotAllowed",
            "MediaSources": [],
        }))
        .unwrap();
        rt.update(|state, _| state.info = Some(refused));
        press(&mut rt, "s");
        assert_eq!(keys(&rt, "error-"), ["error-server-refused"]);
        let error = rt.state.error.as_ref().unwrap();
        assert_eq!(error.message_id, "player-server-refused");
        assert_eq!(error.args.get("code").map(String::as_str), Some("NotAllowed"));
        assert!(rt.state.source.is_none(), "a refused offer leaves no selected source");

        let empty: PlaybackInfoResponse = serde_json::from_value(json!({"MediaSources": []})).unwrap();
        rt.update(|state, _| state.info = Some(empty));
        press(&mut rt, "s");
        assert_eq!(keys(&rt, "error-"), ["error-no-media"]);
        assert_eq!(rt.state.error.as_ref().unwrap().message_id, "player-no-media");
    }

    #[test]
    fn direct_negotiation_builds_the_stream_url_without_a_token() {
        let mut rt = runtime();
        let mut direct = source(Vec::new(), None, None);
        direct.supports_direct_play = true;
        rt.update(|state, _| state.info = Some(info(direct)));
        press(&mut rt, "s");
        press(&mut rt, "n");
        assert_eq!(keys(&rt, "action-"), ["action-negotiated"]);
        assert_eq!(keys(&rt, "method-"), ["method-direct"]);
        assert_eq!(keys(&rt, "param-static-"), ["param-static-true"]);
        assert_eq!(keys(&rt, "param-mediaSourceId-"), ["param-mediaSourceId-source"]);
        assert_eq!(keys(&rt, "param-playSessionId-"), ["param-playSessionId-session"]);
        let stream = rt.state.stream.as_ref().unwrap();
        assert_eq!(stream.method, PlayMethod::DirectPlay);
        assert!(stream.url.path().ends_with("/Videos/item/stream"));
        assert_eq!(stream.play_session_id.as_deref(), Some("session"));
        assert_eq!(query_param(&stream.url, "ApiKey"), None, "no token ever enters the URL");
    }

    #[test]
    fn transcode_negotiation_strips_the_api_key_and_refuses_the_unstreamable() {
        let mut rt = runtime();
        let mut transcode = source(Vec::new(), None, None);
        transcode.transcoding_url = Some(
            "/Videos/item/master.m3u8?ApiKey=secret&VideoCodec=h264&TranscodeReasons=VideoCodecNotSupported".into(),
        );
        rt.update(|state, _| state.info = Some(info(transcode)));
        press(&mut rt, "s");
        press(&mut rt, "n");
        assert_eq!(keys(&rt, "method-"), ["method-transcode"]);
        assert_eq!(keys(&rt, "param-VideoCodec-"), ["param-VideoCodec-h264"]);
        let stream = rt.state.stream.as_ref().unwrap();
        assert_eq!(stream.method, PlayMethod::Transcode);
        assert!(stream.url.path().ends_with("/Videos/item/master.m3u8"));
        assert_eq!(query_param(&stream.url, "ApiKey"), None);
        assert!(
            !stream.url.as_str().contains("secret"),
            "the API key stays out of the URL"
        );

        // No direct play and no usable transcode URL is refused, whatever the reason.
        for transcoding_url in [None, Some("https://evil.example/master.m3u8?ApiKey=secret".to_owned())] {
            let mut refused = source(Vec::new(), None, None);
            refused.transcoding_url = transcoding_url;
            rt.update(|state, _| state.info = Some(info(refused)));
            press(&mut rt, "s");
            press(&mut rt, "n");
            assert_eq!(keys(&rt, "error-"), ["error-not-streamable"]);
            let error = rt.state.error.as_ref().unwrap();
            assert_eq!(error.message_id, "player-not-streamable");
            assert!(error.args.is_empty(), "URL and source details stay out of the error");
            assert!(rt.state.stream.is_none());
        }
    }

    #[test]
    fn language_picks_select_and_deliver_and_leave_explicit_choices_alone() {
        let mut rt = runtime();
        let mut settings = TrackLanguages::default();
        settings.movie.audio = Some(Preference::Language("en".into()));
        settings.movie.subtitles = Some(Preference::Language("fr".into()));
        let mut english = stream(1, "Audio", None);
        english.language = Some("eng".into());
        let mut japanese = stream(2, "Audio", None);
        japanese.language = Some("jpn".into());
        let mut french = stream(3, "Subtitle", Some("External"));
        french.language = Some("fre".into());
        let mut direct = source(vec![english, japanese, french], Some(1), Some(-1));
        direct.supports_direct_play = true;
        rt.update(|state, _| {
            state.info = Some(info(direct));
            state.settings = settings;
            state.media = Some(movie());
        });
        press(&mut rt, "s");
        press(&mut rt, "l");
        assert_eq!(keys(&rt, "lang-audio-"), ["lang-audio-1"]);
        assert_eq!(keys(&rt, "lang-subtitle-"), ["lang-subtitle-3"]);
        press(&mut rt, "n");
        press(&mut rt, "d");
        assert_eq!(keys(&rt, "delivered-audio-"), ["delivered-audio-1"]);
        assert_eq!(keys(&rt, "delivered-subtitle-"), ["delivered-subtitle-3"]);

        // Explicit choices are left to the options, not duplicated as language picks.
        rt.update(|state, _| {
            state.options = PlayOptions {
                audio_stream_index: Some(2),
                subtitle: SubtitleChoice::Stream(3),
                ..PlayOptions::default()
            };
        });
        press(&mut rt, "l");
        assert_eq!(keys(&rt, "lang-audio-"), ["lang-audio-none"]);
        assert_eq!(keys(&rt, "lang-subtitle-"), ["lang-subtitle-none"]);
    }

    #[test]
    fn delivered_keeps_embedded_tracks_numbered_the_way_track_number_maps_them() {
        // An external audio file is not an embedded track: track_number skips it when numbering.
        let mut external = external_stream(1, "Audio");
        external.language = Some("jpn".into());
        let mut embedded = stream(2, "Audio", None);
        embedded.language = Some("eng".into());
        let source = source(vec![external, embedded], Some(2), None);
        assert_eq!(track_number(&source, MediaStreamType::Audio, 2), Some(1));
        assert_eq!(track_number(&source, MediaStreamType::Audio, 1), None);

        let mut rt = runtime();
        let mut settings = TrackLanguages::default();
        settings.movie.audio = Some(Preference::Language("en".into()));
        let mut direct = source.clone();
        direct.supports_direct_play = true;
        rt.update(|state, _| {
            state.info = Some(info(direct));
            state.settings = settings;
            state.media = Some(movie());
        });
        press(&mut rt, "s");
        press(&mut rt, "l");
        assert_eq!(keys(&rt, "lang-audio-"), ["lang-audio-2"]);
        press(&mut rt, "n");
        press(&mut rt, "d");
        assert_eq!(
            keys(&rt, "delivered-audio-"),
            ["delivered-audio-2"],
            "the embedded track delivers under its Jellyfin index"
        );
    }

    #[test]
    fn delivered_drops_a_pick_that_is_only_an_external_file() {
        let mut external = external_stream(1, "Audio");
        external.language = Some("eng".into());
        let mut embedded = stream(2, "Audio", None);
        embedded.language = Some("jpn".into());
        let mut direct = source(vec![external, embedded], Some(2), None);
        direct.supports_direct_play = true;

        let mut rt = runtime();
        let mut settings = TrackLanguages::default();
        settings.movie.audio = Some(Preference::Language("en".into()));
        rt.update(|state, _| {
            state.info = Some(info(direct));
            state.settings = settings;
            state.media = Some(movie());
        });
        press(&mut rt, "s");
        press(&mut rt, "l");
        assert_eq!(
            keys(&rt, "lang-audio-"),
            ["lang-audio-1"],
            "the language pick can land on the external file"
        );
        press(&mut rt, "n");
        press(&mut rt, "d");
        assert_eq!(
            keys(&rt, "delivered-audio-"),
            ["delivered-audio-none"],
            "an external file is not a track the direct stream delivers, like track_number maps it"
        );
    }

    #[test]
    fn transcode_delivery_checks_the_url_and_the_subtitle_delivery() {
        let streams = || {
            let mut audio = stream(2, "Audio", None);
            audio.language = Some("eng".into());
            let mut external = stream(3, "Subtitle", Some("External"));
            external.language = Some("fre".into());
            vec![audio, external, stream(4, "Subtitle", Some("Encode"))]
        };
        let mut rt = runtime();
        let mut settings = TrackLanguages::default();
        settings.movie.audio = Some(Preference::Language("en".into()));
        settings.movie.subtitles = Some(Preference::Language("fr".into()));
        let mut transcode = source(streams(), Some(2), Some(-1));
        transcode.transcoding_url = Some("/Videos/item/master.m3u8".into());
        rt.update(|state, _| {
            state.info = Some(info(transcode));
            state.settings = settings;
            state.media = Some(movie());
        });
        press(&mut rt, "s");
        press(&mut rt, "l");
        assert_eq!(keys(&rt, "lang-audio-"), ["lang-audio-2"]);
        assert_eq!(keys(&rt, "lang-subtitle-"), ["lang-subtitle-3"]);
        press(&mut rt, "n");
        press(&mut rt, "d");
        assert_eq!(keys(&rt, "method-"), ["method-transcode"]);
        assert_eq!(
            keys(&rt, "delivered-audio-"),
            ["delivered-audio-2"],
            "the source default delivers the audio"
        );
        assert_eq!(
            keys(&rt, "delivered-subtitle-"),
            ["delivered-subtitle-none"],
            "an External subtitle without a URL does not"
        );

        // A transcode URL naming another audio track delivers neither pick.
        let mut wrong = source(streams(), Some(2), Some(-1));
        wrong.transcoding_url = Some("/Videos/item/master.m3u8?AudioStreamIndex=1".into());
        rt.update(|state, _| state.info = Some(info(wrong)));
        press(&mut rt, "s");
        press(&mut rt, "l");
        press(&mut rt, "n");
        press(&mut rt, "d");
        assert_eq!(keys(&rt, "delivered-audio-"), ["delivered-audio-none"]);
        assert_eq!(keys(&rt, "delivered-subtitle-"), ["delivered-subtitle-none"]);
    }

    #[test]
    fn resolve_explicit_choice_beats_the_language_pick_and_the_source_default() {
        let mut rt = runtime();
        let mut settings = TrackLanguages::default();
        settings.movie.audio = Some(Preference::Language("fr".into()));
        let mut video = stream(0, "Video", None);
        video.is_interlaced = true;
        let mut english = stream(1, "Audio", None);
        english.language = Some("eng".into());
        let mut french = stream(2, "Audio", None);
        french.language = Some("fre".into());
        let file = external_stream(4, "Subtitle");
        let mut direct = source(
            vec![video, english, french, stream(3, "Audio", None), file],
            Some(1),
            Some(8),
        );
        direct.supports_direct_play = true;
        rt.update(|state, _| {
            state.info = Some(info(direct));
            state.settings = settings;
            state.media = Some(movie());
        });
        press(&mut rt, "s");
        press(&mut rt, "l");
        assert_eq!(keys(&rt, "lang-audio-"), ["lang-audio-2"]);
        press(&mut rt, "n");
        press(&mut rt, "d");
        assert_eq!(keys(&rt, "delivered-audio-"), ["delivered-audio-2"]);

        // The shell now carries explicit picks: they beat the language pick and the defaults.
        rt.update(|state, _| {
            state.options = PlayOptions {
                start: Some(std::time::Duration::from_secs(12)),
                audio_stream_index: Some(3),
                subtitle: SubtitleChoice::Stream(4),
                ..PlayOptions::default()
            };
        });
        press(&mut rt, "r");
        assert_eq!(keys(&rt, "action-"), ["action-resolved"]);
        assert_eq!(keys(&rt, "spec-audio-"), ["spec-audio-3"], "the explicit pick wins");
        assert_eq!(keys(&rt, "spec-subtitle-"), ["spec-subtitle-stream-4"]);
        assert_eq!(
            keys(&rt, "override-"),
            ["override-audio"],
            "the earlier language pick stays marked"
        );
        assert_eq!(
            keys(&rt, "file-"),
            ["file-4"],
            "the external subtitle rides along as a file"
        );
        assert_eq!(
            keys(&rt, "deinterlace-"),
            ["deinterlace-on"],
            "direct interlaced video defaults on"
        );
        assert_eq!(keys(&rt, "start-"), ["start-12"]);
        let spec = rt.state.spec.as_ref().unwrap();
        assert_eq!(spec.start, Some(std::time::Duration::from_secs(12)));
        assert_eq!(spec.audio, Some(3));
        assert_eq!(spec.subtitle, SubtitleChoice::Stream(4));
        assert!(spec.stream.language_overrides.audio);
        assert!(!spec.stream.language_overrides.subtitle);
        assert_eq!(spec.stream.subtitle_files, [4]);
        assert_eq!(spec.stream.burned_subtitle, None);
        assert!(spec.stream.transcode_reasons.is_empty());
        assert_eq!(spec.stream.transcode_video_codec, None);
    }

    #[test]
    fn resolve_transcode_reads_the_url_defaults_reasons_and_first_codecs() {
        let mut rt = runtime();
        let mut transcode = source(vec![stream(10, "Subtitle", Some("Encode"))], Some(7), Some(8));
        transcode.transcoding_url = Some(
            "/Videos/item/master.m3u8?AudioStreamIndex=9&TranscodeReasons=VideoCodecNotSupported,,AudioCodecNotSupported&VideoCodec=h264,hevc&AudioCodec=aac,mp3"
                .into(),
        );
        rt.update(|state, _| state.info = Some(info(transcode)));
        press(&mut rt, "s");
        press(&mut rt, "n");
        press(&mut rt, "r");
        assert_eq!(
            keys(&rt, "spec-audio-"),
            ["spec-audio-9"],
            "the transcode URL beats the source default"
        );
        assert_eq!(
            keys(&rt, "spec-subtitle-"),
            ["spec-subtitle-stream-8"],
            "the source default supplies the subtitle"
        );
        assert_eq!(keys(&rt, "burned-"), ["burned-10"]);
        assert_eq!(
            keys(&rt, "reason-"),
            ["reason-VideoCodecNotSupported", "reason-AudioCodecNotSupported"]
        );
        assert_eq!(keys(&rt, "video-codec-"), ["video-codec-h264"]);
        assert_eq!(keys(&rt, "audio-codec-"), ["audio-codec-aac"]);
        assert_eq!(
            keys(&rt, "deinterlace-"),
            ["deinterlace-off"],
            "a transcode is already progressive"
        );
        assert!(keys(&rt, "override-").is_empty(), "no language pick was made");
        let spec = rt.state.spec.as_ref().unwrap();
        assert_eq!(spec.method, PlayMethod::Transcode);
        assert_eq!(spec.audio, Some(9));
        assert_eq!(spec.subtitle, SubtitleChoice::Stream(8));
        assert_eq!(spec.play_session_id.as_deref(), Some("session"));
        assert_eq!(
            spec.stream.transcode_reasons,
            ["VideoCodecNotSupported", "AudioCodecNotSupported"]
        );
        assert_eq!(spec.stream.transcode_video_codec.as_deref(), Some("h264"));
        assert_eq!(spec.stream.transcode_audio_codec.as_deref(), Some("aac"));
        assert_eq!(spec.stream.burned_subtitle, Some(10));
    }

    #[test]
    fn resolve_automatic_off_marks_the_device_pick_as_an_override() {
        let mut rt = runtime();
        let mut settings = TrackLanguages::default();
        settings.movie.subtitles = Some(Preference::Off);
        let mut direct = source(vec![stream(7, "Audio", None)], Some(7), Some(8));
        direct.supports_direct_play = true;
        rt.update(|state, _| {
            state.info = Some(info(direct));
            state.settings = settings;
            state.media = Some(movie());
            state.options = PlayOptions {
                language_overrides: LanguageOverrides {
                    audio: true,
                    subtitle: false,
                },
                ..PlayOptions::default()
            };
        });
        press(&mut rt, "s");
        press(&mut rt, "l");
        assert_eq!(keys(&rt, "lang-audio-"), ["lang-audio-none"]);
        assert_eq!(keys(&rt, "lang-subtitle-"), ["lang-subtitle--1"]);
        press(&mut rt, "n");
        press(&mut rt, "d");
        assert_eq!(keys(&rt, "delivered-subtitle-"), ["delivered-subtitle--1"]);
        press(&mut rt, "r");
        assert_eq!(
            keys(&rt, "spec-audio-"),
            ["spec-audio-7"],
            "the source default fills the automatic choice"
        );
        assert_eq!(
            keys(&rt, "spec-subtitle-"),
            ["spec-subtitle-off"],
            "the language -1 beats the server default"
        );
        assert_eq!(keys(&rt, "override-"), ["override-audio", "override-subtitle"]);
        let spec = rt.state.spec.as_ref().unwrap();
        assert_eq!(spec.audio, Some(7));
        assert_eq!(spec.subtitle, SubtitleChoice::Off);
        assert!(
            spec.stream.language_overrides.audio,
            "the carried option remains marked"
        );
        assert!(
            spec.stream.language_overrides.subtitle,
            "the device pick remains marked"
        );
    }
}
