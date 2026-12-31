//! Playback negotiation, stream URLs, and session reporting. See `docs/PLAN.md` §5.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::client::Query;
use crate::models::{MediaSourceInfo, MediaStream};
use crate::{Client, Error, RepeatMode, Result, Ticks};

#[derive(Debug, Clone, Default)]
pub struct PlaybackInfoRequest {
    pub media_source_id: Option<String>,
    pub start_position: Option<Ticks>,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    /// Bits per second. Sources above it are transcoded down; `None` means no limit.
    pub max_streaming_bitrate: Option<u64>,
    /// Transcode to HEVC rather than H.264 (in fragmented MP4 segments), for about half the
    /// bandwidth. Only used when the server allows HEVC encoding, which is off by default
    /// because it costs the server much more.
    pub prefer_hevc: bool,
    /// Transcode to AV1 rather than H.264, ahead of HEVC when both are asked for. Only used
    /// when the server allows AV1 encoding, which is off by default: AV1 encodes slowly, and
    /// decoding it smoothly wants a recent device.
    pub prefer_av1: bool,
    /// The player passes E-AC-3 through to a receiver: a transcode keeps that audio as it is
    /// instead of converting it to AC-3 (a direct play never touches the audio). DTS and TrueHD
    /// can't ride in the HLS stream a transcode makes, so those are converted whatever this is.
    pub passthrough_eac3: bool,
    /// The device failed to decode the file: the server has to re-encode the video, as the
    /// 1080p, 8-bit H.264 nearly everything decodes. The original isn't offered, nor its video
    /// copied into another container.
    pub convert: bool,
}

/// No limit: high enough that the server never transcodes for bitrate.
const UNLIMITED_BITRATE: u64 = 1_000_000_000;

/// How the stream reaches the player, for progress reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlayMethod {
    /// The original file.
    #[default]
    DirectPlay,
    /// HLS from the server's transcoder.
    Transcode,
}

impl PlayMethod {
    fn as_str(self) -> &'static str {
        match self {
            PlayMethod::DirectPlay => "DirectPlay",
            PlayMethod::Transcode => "Transcode",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PlaybackInfoResponse {
    #[serde(default)]
    pub media_sources: Vec<MediaSourceInfo>,
    pub play_session_id: Option<String>,
    /// Set when the server refuses playback, e.g. `NotAllowed` or `NoCompatibleStream`.
    pub error_code: Option<String>,
}

/// The order a client plays its queue in, for progress reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum PlaybackOrder {
    #[default]
    Default,
    Shuffle,
}

/// Progress for the `/Sessions/Playing*` endpoints.
#[derive(Debug, Clone, Default)]
pub struct PlaybackReport {
    pub item_id: String,
    pub media_source_id: String,
    pub play_session_id: Option<String>,
    pub position: Ticks,
    pub is_paused: bool,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    pub play_method: PlayMethod,
    /// Volume in percent, as the server's remote-control UIs show it.
    pub volume_level: i32,
    /// Whether the player is muted.
    pub is_muted: bool,
    /// What the client's queue does at the end of an item, for the dashboard's remote.
    pub repeat_mode: RepeatMode,
    pub playback_order: PlaybackOrder,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct ProgressBody<'a> {
    item_id: &'a str,
    media_source_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    play_session_id: Option<&'a str>,
    position_ticks: Ticks,
    is_paused: bool,
    can_seek: bool,
    play_method: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    audio_stream_index: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle_stream_index: Option<i32>,
    volume_level: i32,
    is_muted: bool,
    repeat_mode: RepeatMode,
    playback_order: PlaybackOrder,
}

/// The stop endpoint's body. The server's `PlaybackStopInfo` has no volume or mute fields,
/// which only `PlaybackStartInfo` and `PlaybackProgressInfo` carry.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct StopBody<'a> {
    item_id: &'a str,
    media_source_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    play_session_id: Option<&'a str>,
    position_ticks: Ticks,
}

impl PlaybackReport {
    fn progress_body(&self) -> ProgressBody<'_> {
        ProgressBody {
            item_id: &self.item_id,
            media_source_id: &self.media_source_id,
            play_session_id: self.play_session_id.as_deref(),
            position_ticks: self.position,
            is_paused: self.is_paused,
            can_seek: true,
            play_method: self.play_method.as_str(),
            audio_stream_index: self.audio_stream_index,
            subtitle_stream_index: self.subtitle_stream_index,
            volume_level: self.volume_level,
            is_muted: self.is_muted,
            repeat_mode: self.repeat_mode,
            playback_order: self.playback_order,
        }
    }
}

/// mpv plays nearly everything, so the profile allows direct play of any container and
/// codec. The server only transcodes (to H.264/AAC over HLS) when it won't direct play, e.g.
/// above `max_bitrate`. External text subtitles are delivered as files; anything else stays
/// embedded (or is burned into a transcode).
fn device_profile(max_bitrate: u64, prefer_hevc: bool, prefer_av1: bool, passthrough_eac3: bool) -> serde_json::Value {
    // The codecs in the order the server may pick them: it takes the first it is allowed and
    // able to encode, falling back down the list. AV1 and HEVC in HLS need fragmented MP4
    // segments, so either one asked for makes the container mp4.
    let mut video_codecs = Vec::new();
    if prefer_av1 {
        video_codecs.push("av1");
    }
    if prefer_hevc {
        video_codecs.push("hevc");
    }
    video_codecs.push("h264");
    let fragmented = prefer_av1 || prefer_hevc;
    let external = ["srt", "subrip", "ass", "ssa", "vtt", "webvtt", "sub", "smi", "ttml"];
    let mut subtitle_profiles: Vec<serde_json::Value> = external
        .iter()
        .map(|f| serde_json::json!({ "Format": f, "Method": "External" }))
        .collect();
    subtitle_profiles.extend(
        [
            "srt", "subrip", "ass", "ssa", "vtt", "webvtt", "pgssub", "dvdsub", "dvbsub", "vobsub",
        ]
        .iter()
        .map(|f| serde_json::json!({ "Format": f, "Method": "Embed" })),
    );
    serde_json::json!({
        "Name": "Tabbyfin (mpv)",
        "MaxStreamingBitrate": max_bitrate,
        "MaxStaticBitrate": max_bitrate,
        "DirectPlayProfiles": [
            { "Type": "Video" },
            { "Type": "Audio" },
        ],
        "TranscodingProfiles": [
            {
                "Type": "Video",
                "Context": "Streaming",
                "Protocol": "hls",
                // HEVC in HLS needs fragmented MP4 segments; the server falls back to H.264
                // (listed last) when it isn't allowed to encode what's asked for first.
                "Container": if fragmented { "mp4" } else { "ts" },
                "VideoCodec": video_codecs.join(","),
                "AudioCodec": if passthrough_eac3 { "aac,mp3,ac3,eac3" } else { "aac,mp3,ac3" },
                "MaxAudioChannels": "6",
                "BreakOnNonKeyFrames": true,
            },
        ],
        "SubtitleProfiles": subtitle_profiles,
    })
}

/// [`device_profile`] for a device that failed to decode the file: no direct play, and a transcode
/// within what nearly every decoder takes.
fn converting_profile(max_bitrate: u64, passthrough_eac3: bool) -> serde_json::Value {
    let at_most = |property: &str, value: &str| {
        serde_json::json!({
            "Condition": "LessThanEqual",
            "Property": property,
            "Value": value,
            "IsRequired": false,
        })
    };
    let mut profile = device_profile(max_bitrate, false, false, passthrough_eac3);
    profile["DirectPlayProfiles"] = serde_json::json!([]);
    profile["CodecProfiles"] = serde_json::json!([{
        "Type": "Video",
        "Conditions": [at_most("Width", "1920"), at_most("Height", "1080"), at_most("VideoBitDepth", "8")],
    }]);
    profile
}

impl Client {
    /// Asks the server how to play an item. Returns the media sources and a play session id
    /// to use when reporting.
    pub async fn playback_info(&self, item_id: &str, req: &PlaybackInfoRequest) -> Result<PlaybackInfoResponse> {
        #[derive(Serialize)]
        #[serde(rename_all = "PascalCase")]
        struct Body<'a> {
            #[serde(skip_serializing_if = "Option::is_none")]
            media_source_id: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            start_time_ticks: Option<Ticks>,
            #[serde(skip_serializing_if = "Option::is_none")]
            audio_stream_index: Option<i32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            subtitle_stream_index: Option<i32>,
            max_streaming_bitrate: u64,
            enable_direct_play: bool,
            enable_direct_stream: bool,
            enable_transcoding: bool,
            allow_video_stream_copy: bool,
            device_profile: serde_json::Value,
        }
        let max_bitrate = req.max_streaming_bitrate.unwrap_or(UNLIMITED_BITRATE);
        let body = Body {
            media_source_id: req.media_source_id.as_deref(),
            start_time_ticks: req.start_position,
            audio_stream_index: req.audio_stream_index,
            subtitle_stream_index: req.subtitle_stream_index,
            max_streaming_bitrate: max_bitrate,
            enable_direct_play: !req.convert,
            enable_direct_stream: !req.convert,
            enable_transcoding: true,
            allow_video_stream_copy: !req.convert,
            device_profile: if req.convert {
                converting_profile(max_bitrate, req.passthrough_eac3)
            } else {
                device_profile(max_bitrate, req.prefer_hevc, req.prefer_av1, req.passthrough_eac3)
            },
        };
        self.post(&format!("/Items/{item_id}/PlaybackInfo"), &Query::new(), Some(&body))
            .await
    }

    /// The original file, served as-is. The URL deliberately carries no token: the app's own
    /// requests authenticate with [`Client::authorization_header`], and a player fetching it
    /// gets it through [`crate::Client::stream_proxy`], wrapped with [`crate::StreamProxy::wrap`].
    pub fn stream_url(&self, item_id: &str, media_source_id: &str, play_session_id: Option<&str>) -> Url {
        let mut url = self.url(&format!("/Videos/{item_id}/stream"));
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("static", "true")
                .append_pair("mediaSourceId", media_source_id);
            if let Some(id) = play_session_id {
                q.append_pair("playSessionId", id);
            }
        }
        url
    }

    /// A server-relative URL from a `PlaybackInfo` response (`TranscodingUrl`, `DeliveryUrl`)
    /// made absolute, without the `ApiKey` the server puts in it: authenticate with
    /// [`Client::authorization_header`] instead (or [`crate::Client::stream_proxy`] for a player
    /// fetching it), so the token stays out of logs.
    ///
    /// The server writes this string, and whatever plays the URL sends it the token: one that
    /// names another host (or a file, or isn't a URL at all), climbs out of the server's own
    /// path or carries a login is refused, not followed.
    pub fn transcode_url(&self, relative: &str) -> Result<Url> {
        let refused = || Error::InvalidUrl("a stream URL that leaves the server".into());
        let mut url = self
            .base_url()
            .join(relative.trim_start_matches('/'))
            .map_err(|_| refused())?;
        let base = self.base_url();
        // An encoded slash is a path separator to the proxies that decode it, so `..%2f` climbs.
        let path = url.path().to_ascii_lowercase();
        let climbs = !url.path().starts_with(base.path()) || path.contains("%2f") || path.contains("%5c");
        // The base's own login (a proxy's basic auth in the address) comes along in the join.
        let login = (url.username(), url.password()) != (base.username(), base.password());
        if url.origin() != base.origin() || climbs || login {
            return Err(refused());
        }
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(key, _)| !key.eq_ignore_ascii_case("apikey") && !key.eq_ignore_ascii_case("api_key"))
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        url.set_query(None);
        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }
        Ok(url)
    }

    /// Ends the server's transcode for a play session (it would otherwise run on for a while).
    pub async fn stop_transcoding(&self, play_session_id: &str) -> Result<()> {
        let mut query = Query::new();
        query
            .push("deviceId", &self.info().device_id)
            .push("playSessionId", play_session_id);
        self.delete_with_query("/Videos/ActiveEncodings", &query).await
    }

    /// URL of an external subtitle stream (a file, [`MediaStream::is_external_file`]), in its
    /// native text format. Like [`Client::stream_url`], it carries no token: a player fetching
    /// it goes through [`crate::Client::stream_proxy`].
    pub fn subtitle_url(&self, item_id: &str, media_source_id: &str, stream: &MediaStream) -> Url {
        let format = match stream.codec.as_deref().map(str::to_ascii_lowercase).as_deref() {
            Some("ass") => "ass",
            Some("ssa") => "ssa",
            Some("vtt" | "webvtt") => "vtt",
            _ => "srt",
        };
        self.url(&format!(
            "/Videos/{item_id}/{media_source_id}/Subtitles/{}/Stream.{format}",
            stream.index
        ))
    }

    /// Measures the connection to the server by downloading `bytes` of test data
    /// (`/Playback/BitrateTest`), in bits per second.
    pub async fn bitrate_test(&self, bytes: u32) -> Result<u64> {
        let mut url = self.url("/Playback/BitrateTest");
        url.query_pairs_mut().append_pair("size", &bytes.to_string());
        let started = std::time::Instant::now();
        let data = self.get_bytes(url).await?;
        let seconds = started.elapsed().as_secs_f64().max(0.001);
        Ok((data.len() as f64 * 8. / seconds) as u64)
    }

    pub async fn report_playback_start(&self, report: &PlaybackReport) -> Result<()> {
        self.post_no_content("/Sessions/Playing", &Query::new(), Some(&report.progress_body()))
            .await
    }

    pub async fn report_playback_progress(&self, report: &PlaybackReport) -> Result<()> {
        self.post_no_content(
            "/Sessions/Playing/Progress",
            &Query::new(),
            Some(&report.progress_body()),
        )
        .await
    }

    pub async fn report_playback_stopped(&self, report: &PlaybackReport) -> Result<()> {
        let body = StopBody {
            item_id: &report.item_id,
            media_source_id: &report.media_source_id,
            play_session_id: report.play_session_id.as_deref(),
            position_ticks: report.position,
        };
        self.post_no_content("/Sessions/Playing/Stopped", &Query::new(), Some(&body))
            .await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{PlayMethod, PlaybackOrder, PlaybackReport, device_profile};
    use crate::RepeatMode;

    #[test]
    fn hevc_and_av1_transcodes_use_fragmented_mp4() {
        let profile = &device_profile(8_000_000, true, false, false)["TranscodingProfiles"][0];
        assert_eq!(profile["VideoCodec"], "hevc,h264");
        assert_eq!(profile["Container"], "mp4");
        let profile = &device_profile(8_000_000, false, false, false)["TranscodingProfiles"][0];
        assert_eq!(profile["VideoCodec"], "h264");
        assert_eq!(profile["Container"], "ts");
        // AV1 leads the list, ahead of HEVC when both are asked for, and also needs mp4.
        let profile = &device_profile(8_000_000, false, true, false)["TranscodingProfiles"][0];
        assert_eq!(profile["VideoCodec"], "av1,h264");
        assert_eq!(profile["Container"], "mp4");
        let profile = &device_profile(8_000_000, true, true, false)["TranscodingProfiles"][0];
        assert_eq!(profile["VideoCodec"], "av1,hevc,h264");
        assert_eq!(profile["Container"], "mp4");
    }

    /// Direct play allows every audio codec, so passthrough formats are never converted there;
    /// a transcode keeps E-AC-3 only when it's passed through.
    #[test]
    fn passthrough_keeps_eac3_in_transcodes() {
        let profile = device_profile(8_000_000, false, false, false);
        assert_eq!(profile["TranscodingProfiles"][0]["AudioCodec"], "aac,mp3,ac3");
        assert!(profile["DirectPlayProfiles"][0].get("AudioCodec").is_none());
        let profile = device_profile(8_000_000, false, false, true);
        assert_eq!(profile["TranscodingProfiles"][0]["AudioCodec"], "aac,mp3,ac3,eac3");
    }

    /// The bodies the server actually receives, as JSON. `PlaybackStartInfo` and
    /// `PlaybackProgressInfo` both take `VolumeLevel` (int32) and `IsMuted` (bool);
    /// `PlaybackStopInfo` has neither, so only the progress body carries them.
    #[test]
    fn progress_reports_carry_the_volume_and_mute_state() {
        let report = PlaybackReport {
            play_method: PlayMethod::DirectPlay,
            volume_level: 55,
            is_muted: true,
            ..Default::default()
        };
        let body = serde_json::to_value(report.progress_body()).expect("serializes");
        assert_eq!(body["VolumeLevel"], json!(55));
        assert_eq!(body["IsMuted"], json!(true));
    }

    #[test]
    fn progress_carries_the_queues_modes() {
        let body = serde_json::to_value(PlaybackReport::default().progress_body()).expect("serializes");
        assert_eq!(body["RepeatMode"], json!("RepeatNone"));
        assert_eq!(body["PlaybackOrder"], json!("Default"));

        let report = PlaybackReport {
            repeat_mode: RepeatMode::RepeatOne,
            playback_order: PlaybackOrder::Shuffle,
            ..Default::default()
        };
        let body = serde_json::to_value(report.progress_body()).expect("serializes");
        assert_eq!(body["RepeatMode"], json!("RepeatOne"));
        assert_eq!(body["PlaybackOrder"], json!("Shuffle"));
    }
}
