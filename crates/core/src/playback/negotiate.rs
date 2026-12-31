//! The track-negotiation retry: one second PlaybackInfo request pinned to the chosen source.
//!
//! The first offer and the language-metadata lookup stay with the shell; this is the retry that
//! follows when the device's automatic picks differ from the server's defaults.

use jellyfin::models::MediaSourceInfo;
use jellyfin::{PlaybackInfoRequest, PlaybackInfoResponse};

use super::{LanguageTracks, NegotiatedStream, playback_source};
use crate::CoreError;

/// Negotiates the automatic language tracks, retrying once against the pinned source when a pick
/// differs from the server's default. A refused token (`unauthorized`) ends the session rather
/// than falling back to the first offer.
pub async fn negotiate_tracks(
    client: &jellyfin::Client,
    item_id: &str,
    req: PlaybackInfoRequest,
    info: PlaybackInfoResponse,
    choose_tracks: impl FnOnce(&MediaSourceInfo) -> LanguageTracks,
) -> Result<(NegotiatedStream, LanguageTracks), CoreError> {
    let (source, session) = playback_source(info, req.media_source_id.as_deref())?;
    let selected = choose_tracks(&source);
    // An override that already matches the server's choice needs no second request, but it is
    // still the device's pick: keep it marked so the session reports leave it out.
    let audio = selected
        .audio
        .filter(|index| Some(*index) != source.default_audio_stream_index);
    let subtitle = selected
        .subtitle
        .filter(|index| Some(*index) != source.default_subtitle_stream_index);
    // The picks that matched the server's own defaults: nothing the retry does can unmake them,
    // so they survive a retry that fails or delivers neither.
    let matched = LanguageTracks {
        audio: selected
            .audio
            .filter(|index| Some(*index) == source.default_audio_stream_index),
        subtitle: selected
            .subtitle
            .filter(|index| Some(*index) == source.default_subtitle_stream_index),
    };
    if audio.is_none() && subtitle.is_none() {
        // Nothing needs a second request, but a pick that matches the server's default is still
        // the device's: hand it back marked.
        let stream = NegotiatedStream::from_source(client, item_id, source, session)?;
        return Ok((stream, selected));
    }
    // Jellyfin only applies requested stream indexes when the source is pinned. Negotiate
    // again so a transcode carries these tracks and external audio works.
    let preferred = PlaybackInfoRequest {
        media_source_id: Some(source.id.clone()),
        audio_stream_index: req.audio_stream_index.or(audio),
        subtitle_stream_index: req.subtitle_stream_index.or(subtitle),
        ..req
    };
    let negotiated = match client.playback_info(item_id, &preferred).await {
        Ok(info) => playback_source(info, preferred.media_source_id.as_deref())
            .and_then(|(source, session)| NegotiatedStream::from_source(client, item_id, source, session)),
        Err(err) => Err(CoreError::from_jellyfin(&err)),
    };
    match negotiated {
        Ok(stream) => {
            let delivered = selected.delivered(&stream.source, &stream.url, stream.method);
            if delivered.audio == selected.audio && delivered.subtitle == selected.subtitle {
                return Ok((stream, selected));
            }
            if delivered.audio.is_some() || delivered.subtitle.is_some() {
                // One track arrived and the other didn't: keep the one that did.
                return Ok((stream, delivered));
            }
            tracing::debug!("preferred tracks were not delivered");
        }
        // A refused token ends the session rather than falling back to the first offer.
        Err(err) if err.code == "unauthorized" => return Err(err),
        Err(err) => tracing::debug!("couldn't negotiate preferred tracks: {err}"),
    }
    // The retry-dependent picks are gone, but one that matched the first offer's default is
    // still the device's choice, so it stays marked for the reports.
    let fallback = NegotiatedStream::from_source(client, item_id, source, session)?;
    Ok((fallback, matched))
}

#[cfg(test)]
mod tests {
    use jellyfin::{Client, ClientInfo, PlayMethod, PlaybackInfoRequest, PlaybackInfoResponse};
    use serde_json::json;
    use wiremock::matchers::{body_partial_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::negotiate_tracks;
    use crate::playback::LanguageTracks;

    fn client(url: &str) -> Client {
        Client::new(
            url,
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "negotiate-test".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .unwrap()
    }

    /// The first offer: direct play, default audio 1 and default subtitle -1 (Off).
    fn initial() -> PlaybackInfoResponse {
        serde_json::from_value(json!({
            "PlaySessionId": "initial",
            "MediaSources": [{
                "Id": "version", "SupportsDirectPlay": true,
                "DefaultAudioStreamIndex": 1, "DefaultSubtitleStreamIndex": -1,
                "MediaStreams": [
                    {"Index": 1, "Type": "Audio", "Language": "eng"},
                    {"Index": 2, "Type": "Audio", "Language": "jpn"},
                    {"Index": 3, "Type": "Subtitle", "Language": "fre"}
                ]
            }]
        }))
        .unwrap()
    }

    /// A refused token ends the session: exactly one retry, and no fallback to the first offer.
    #[tokio::test]
    async fn a_refused_retry_token_propagates_unauthorized_without_a_fallback() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Items/movie/PlaybackInfo"))
            .and(body_partial_json(
                json!({"MediaSourceId": "version", "AudioStreamIndex": 2}),
            ))
            .respond_with(ResponseTemplate::new(401))
            .expect(1)
            .mount(&server)
            .await;
        let error = negotiate_tracks(
            &client(&server.uri()),
            "movie",
            PlaybackInfoRequest::default(),
            initial(),
            |_| LanguageTracks {
                audio: Some(2),
                subtitle: None,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "unauthorized");
        assert_eq!(error.message_id, "shell-error-expired");
    }

    /// A retry the server refuses with an ErrorCode falls back to the first offer; only the pick
    /// that matched its default stays marked for the reports.
    #[tokio::test]
    async fn a_refused_retry_response_falls_back_to_the_first_offer_with_matched_picks() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Items/movie/PlaybackInfo"))
            .and(body_partial_json(
                json!({"MediaSourceId": "version", "SubtitleStreamIndex": 3}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "ErrorCode": "NotAllowed",
                "MediaSources": []
            })))
            .expect(1)
            .mount(&server)
            .await;
        let (stream, picks) = negotiate_tracks(
            &client(&server.uri()),
            "movie",
            PlaybackInfoRequest::default(),
            initial(),
            |_| LanguageTracks {
                audio: Some(1),
                subtitle: Some(3),
            },
        )
        .await
        .unwrap();
        assert_eq!(stream.method, PlayMethod::DirectPlay);
        assert_eq!(stream.play_session_id.as_deref(), Some("initial"));
        assert_eq!(picks.audio, Some(1), "it matched the first offer's own default");
        assert_eq!(picks.subtitle, None, "the retry-dependent pick is dropped");
    }
}
