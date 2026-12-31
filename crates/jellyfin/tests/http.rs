//! The client against a mocked server: what goes over the wire for playback negotiation and
//! reporting, and how HTTP failures map to errors. The live checks against real servers are
//! the `smoke` example; these run anywhere.

use std::time::Duration;

use jellyfin::{
    Client, ClientInfo, Download, Error, PlayMethod, PlaybackInfoRequest, PlaybackOrder, PlaybackReport, RepeatMode,
    SocketEvent, SyncOutcome, Ticks,
};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

async fn client(server: &MockServer) -> Client {
    let info = ClientInfo {
        client: "tabbyfin-tests".into(),
        device: "tests".into(),
        device_id: "test-device".into(),
        version: "0.1.0".into(),
    };
    Client::new(&server.uri(), info)
        .expect("mock server URL")
        .with_token(TOKEN)
}

fn body(request: &Request) -> Value {
    serde_json::from_slice(&request.body).expect("a JSON body")
}

fn report() -> PlaybackReport {
    PlaybackReport {
        item_id: "item".into(),
        media_source_id: "source".into(),
        play_session_id: Some("session".into()),
        position: Ticks::from(Duration::from_secs(90)),
        is_paused: false,
        audio_stream_index: Some(1),
        subtitle_stream_index: Some(-1),
        play_method: PlayMethod::DirectPlay,
        volume_level: 80,
        is_muted: false,
        repeat_mode: RepeatMode::RepeatAll,
        playback_order: PlaybackOrder::Shuffle,
    }
}

/// Start, a paused progress report and stop, in that order, each with the session's
/// identity and the token in the `Authorization` header (legacy auth is off in 12.x).
#[tokio::test]
async fn playback_reports_carry_the_session_and_position() {
    let server = MockServer::start().await;
    for route in [
        "/Sessions/Playing",
        "/Sessions/Playing/Progress",
        "/Sessions/Playing/Stopped",
    ] {
        Mock::given(method("POST"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
    }
    let client = client(&server).await;
    let mut report = report();
    client.report_playback_start(&report).await.expect("start");
    report.is_paused = true;
    report.position = Ticks::from(Duration::from_secs(95));
    client.report_playback_progress(&report).await.expect("progress");
    client.report_playback_stopped(&report).await.expect("stop");

    let requests = server.received_requests().await.expect("recording is on");
    let paths: Vec<&str> = requests.iter().map(|r| r.url.path()).collect();
    assert_eq!(
        paths,
        [
            "/Sessions/Playing",
            "/Sessions/Playing/Progress",
            "/Sessions/Playing/Stopped"
        ]
    );
    for request in &requests {
        let auth = request.headers["authorization"].to_str().expect("ASCII");
        assert!(auth.starts_with("MediaBrowser "), "{auth}");
        assert!(auth.contains(&format!(r#"Token="{TOKEN}""#)), "{auth}");
        assert!(auth.contains(r#"DeviceId="test-device""#), "{auth}");
    }

    let start = body(&requests[0]);
    assert_eq!(start["ItemId"], "item");
    assert_eq!(start["MediaSourceId"], "source");
    assert_eq!(start["PlaySessionId"], "session");
    assert_eq!(start["PositionTicks"], json!(900_000_000));
    assert_eq!(start["IsPaused"], json!(false));
    assert_eq!(start["PlayMethod"], "DirectPlay");
    assert_eq!(start["AudioStreamIndex"], json!(1));
    assert_eq!(start["SubtitleStreamIndex"], json!(-1));
    assert_eq!(start["VolumeLevel"], json!(80));
    assert_eq!(start["CanSeek"], json!(true));
    // The queue's modes, which the dashboard's remote shows.
    assert_eq!(start["RepeatMode"], "RepeatAll");
    assert_eq!(start["PlaybackOrder"], "Shuffle");

    let progress = body(&requests[1]);
    assert_eq!(progress["IsPaused"], json!(true));
    assert_eq!(progress["PositionTicks"], json!(950_000_000));

    // `PlaybackStopInfo` has no paused, volume, track or queue mode fields.
    let stop = body(&requests[2]);
    assert_eq!(stop["PositionTicks"], json!(950_000_000));
    assert_eq!(stop["PlaySessionId"], "session");
    assert!(
        stop.get("IsPaused").is_none() && stop.get("VolumeLevel").is_none() && stop.get("RepeatMode").is_none(),
        "{stop}"
    );
}

/// The negotiation asks for direct play with transcoding allowed, under the bitrate cap, and
/// sends a device profile with subtitle profiles (without them 12.2 refuses direct play).
#[tokio::test]
async fn playback_info_offers_direct_play_under_the_bitrate_cap() {
    let server = MockServer::start().await;
    let fixture = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/12.2/playback_info_transcode.json"),
    )
    .expect("fixture");
    Mock::given(method("POST"))
        .and(path("/Items/item/PlaybackInfo"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(fixture, "application/json"))
        .mount(&server)
        .await;
    let client = client(&server).await;
    let request = PlaybackInfoRequest {
        media_source_id: Some("source".into()),
        start_position: Some(Ticks::from(Duration::from_secs(30))),
        audio_stream_index: Some(2),
        subtitle_stream_index: None,
        max_streaming_bitrate: Some(8_000_000),
        prefer_hevc: false,
        prefer_av1: false,
        passthrough_eac3: false,
        convert: false,
    };
    let info = client.playback_info("item", &request).await.expect("playback info");
    assert!(info.play_session_id.is_some());
    assert!(info.media_sources[0].transcoding_url.is_some());

    let requests = server.received_requests().await.expect("recording is on");
    let sent = body(&requests[0]);
    assert_eq!(sent["MediaSourceId"], "source");
    assert_eq!(sent["StartTimeTicks"], json!(300_000_000));
    assert_eq!(sent["AudioStreamIndex"], json!(2));
    assert!(sent.get("SubtitleStreamIndex").is_none(), "{sent}");
    assert_eq!(sent["MaxStreamingBitrate"], json!(8_000_000));
    assert_eq!(sent["EnableDirectPlay"], json!(true));
    assert_eq!(sent["EnableTranscoding"], json!(true));
    assert_eq!(sent["AllowVideoStreamCopy"], json!(true));
    let profile = &sent["DeviceProfile"];
    assert_eq!(profile["MaxStreamingBitrate"], json!(8_000_000));
    assert!(!profile["SubtitleProfiles"].as_array().expect("a list").is_empty());
    assert_eq!(profile["TranscodingProfiles"][0]["Protocol"], "hls");

    // A file the device couldn't decode: never the original, nor its video copied, whatever
    // codecs the settings prefer.
    let convert = PlaybackInfoRequest {
        convert: true,
        prefer_hevc: true,
        prefer_av1: true,
        ..request
    };
    client.playback_info("item", &convert).await.expect("playback info");
    let requests = server.received_requests().await.expect("recording is on");
    let sent = body(&requests[1]);
    for refused in ["EnableDirectPlay", "EnableDirectStream", "AllowVideoStreamCopy"] {
        assert_eq!(sent[refused], json!(false), "{refused}");
    }
    assert_eq!(sent["EnableTranscoding"], json!(true));
    let profile = &sent["DeviceProfile"];
    assert_eq!(profile["DirectPlayProfiles"], json!([]));
    assert_eq!(profile["TranscodingProfiles"][0]["VideoCodec"], "h264");
    assert_eq!(profile["CodecProfiles"][0]["Conditions"][0]["Value"], "1920");
}

#[tokio::test]
async fn a_transcode_is_stopped_by_device_and_play_session() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/Videos/ActiveEncodings"))
        .and(query_param("deviceId", "test-device"))
        .and(query_param("playSessionId", "session"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    client(&server)
        .await
        .stop_transcoding("session")
        .await
        .expect("stop transcoding");
}

/// The statuses the app tells apart: a rejected token signs out, 403 explains whose a
/// playlist is, 503 is a server still starting.
#[tokio::test]
async fn http_failures_map_to_their_errors() {
    let server = MockServer::start().await;
    for (status, id) in [(401, "a"), (403, "b"), (404, "c"), (503, "d"), (500, "e")] {
        Mock::given(path(format!("/Items/{id}")))
            .respond_with(ResponseTemplate::new(status).set_body_string("nope"))
            .mount(&server)
            .await;
    }
    let client = client(&server).await;
    assert!(matches!(client.delete_item("a").await, Err(Error::Unauthorized)));
    assert!(matches!(client.delete_item("b").await, Err(Error::Forbidden)));
    assert!(matches!(client.delete_item("c").await, Err(Error::NotFound)));
    assert!(matches!(client.delete_item("d").await, Err(Error::ServerStarting)));
    match client.delete_item("e").await {
        Err(Error::Status { status, message }) => {
            assert_eq!(status, 500);
            assert_eq!(message, "nope");
        }
        other => panic!("expected a status error, got {other:?}"),
    }
}

/// The connection test downloads test data and times it: 500 kB in about a second is about
/// 4 Mbit/s.
#[tokio::test]
async fn the_bitrate_test_times_the_download() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Playback/BitrateTest"))
        .and(query_param("size", "500000"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(vec![0u8; 500_000])
                .set_delay(Duration::from_secs(1)),
        )
        .mount(&server)
        .await;
    let bits = client(&server).await.bitrate_test(500_000).await.expect("bitrate test");
    // The upper bound proves the timing: with no delay measured, 500 kB would read as many
    // times 4 Mbit/s. The lower one only has to survive a slow runner (the download may take
    // several times the 1 s delay), so it is far under the nominal 4 Mbit/s.
    assert!((1_000_000..4_100_000).contains(&bits), "{bits} bit/s");
}

/// The server replaces the whole user configuration, so an update sends back what it read with
/// only the changed fields different, including the ones the client doesn't model.
#[tokio::test]
async fn a_configuration_update_keeps_the_fields_it_doesnt_change() {
    let server = MockServer::start().await;
    let user = json!({
        "Id": "user",
        "Name": "dev",
        "Configuration": {
            "CastReceiverId": "F007D354",
            "OrderedViews": ["a", "b"],
            "SubtitleMode": "Default",
            "HidePlayedInLatest": true,
        },
    });
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&user))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/Users/Configuration"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    let changes = jellyfin::models::UserConfigurationChanges {
        subtitle_mode: Some(jellyfin::models::SubtitleMode::Off),
        audio_language_preference: Some("jpn".into()),
        ..Default::default()
    };
    client(&server)
        .await
        .update_user_configuration(&changes)
        .await
        .expect("update");

    let requests = server.received_requests().await.expect("recording is on");
    let post = requests.iter().find(|r| r.method.as_str() == "POST").expect("a POST");
    assert_eq!(
        body(post),
        json!({
            "CastReceiverId": "F007D354",
            "OrderedViews": ["a", "b"],
            "SubtitleMode": "None",
            "HidePlayedInLatest": true,
            "AudioLanguagePreference": "jpn",
        })
    );
}

/// Reads a download's whole body.
async fn body_of(mut download: Download) -> Vec<u8> {
    let mut body = Vec::new();
    while let Some(chunk) = download.chunk().await.expect("a chunk") {
        body.extend_from_slice(&chunk);
    }
    body
}

/// The original file: its URL carries no token (the auth header does), and a range request gets
/// the rest of the file, with the total from `Content-Range`.
#[tokio::test]
async fn a_download_resumes_with_a_range_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Items/item/Download"))
        .and(header("range", "bytes=3-"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("content-range", "bytes 3-4/5")
                .set_body_bytes(b"lo"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let client = client(&server).await;
    assert_eq!(
        client.download_url("item").as_str(),
        format!("{}/Items/item/Download", server.uri())
    );
    let download = client
        .download(client.download_url("item"), 3)
        .await
        .expect("a download");
    assert!(download.partial);
    assert_eq!(download.start, Some(3), "its body starts at the byte asked for");
    assert_eq!(download.total, Some(5));
    assert_eq!(body_of(download).await, b"lo");
    let requests = server.received_requests().await.expect("recording is on");
    assert_eq!(
        requests[0].headers.get("authorization").unwrap().to_str().unwrap(),
        format!(
            r#"MediaBrowser Client="tabbyfin-tests", Device="tests", DeviceId="test-device", Version="0.1.0", Token="{TOKEN}""#
        )
    );
    assert!(!requests[0].url.as_str().contains(TOKEN), "no token in the URL");
}

/// A server that ignores the range answers `200` with the whole file: the caller sees
/// `partial == false` and starts its file over.
#[tokio::test]
async fn a_server_ignoring_the_range_answers_with_the_whole_file() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Items/item/Download"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"hello"))
        .mount(&server)
        .await;
    let client = client(&server).await;
    let download = client
        .download(client.download_url("item"), 3)
        .await
        .expect("a download");
    assert!(!download.partial);
    assert_eq!(download.total, Some(5));
    assert_eq!(body_of(download).await, b"hello");
}

/// A `206` names where its body starts, and its total when the server knows it; one without
/// `Content-Range` names neither, which a caller must not take for a body at the offset it
/// asked for.
#[tokio::test]
async fn a_partial_response_says_where_its_body_starts() {
    let server = MockServer::start().await;
    for (route, headers) in [
        ("known", vec![("content-range", "bytes 2-3/4")]),
        ("open", vec![("content-range", "bytes 2-3/*")]),
        ("none", vec![]),
    ] {
        let mut reply = ResponseTemplate::new(206).set_body_bytes(b"ll");
        for (name, value) in headers {
            reply = reply.insert_header(name, value);
        }
        Mock::given(method("GET"))
            .and(path(format!("/Items/{route}/Download")))
            .respond_with(reply)
            .mount(&server)
            .await;
    }
    let client = client(&server).await;
    let known = client
        .download(client.download_url("known"), 2)
        .await
        .expect("a download");
    assert_eq!((known.start, known.total), (Some(2), Some(4)));
    let open = client
        .download(client.download_url("open"), 2)
        .await
        .expect("a download");
    assert_eq!((open.start, open.total), (Some(2), None));
    let none = client
        .download(client.download_url("none"), 2)
        .await
        .expect("a download");
    assert_eq!((none.start, none.total), (None, None));
}

/// A download maps its failures like any other request, so a revoked token is `Unauthorized`.
#[tokio::test]
async fn a_failed_download_maps_to_the_error() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Items/item/Download"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let client = client(&server).await;
    let err = client.download(client.download_url("item"), 0).await.err();
    assert!(matches!(err, Some(Error::Unauthorized)), "{err:?}");
}

/// Taking an item out of Continue Watching sends only the position, so the watched state stays.
#[tokio::test]
async fn clearing_a_resume_position_sends_only_the_position() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/UserItems/item/UserData"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "PlaybackPositionTicks": 0, "Played": false })))
        .expect(1)
        .mount(&server)
        .await;
    let client = client(&server).await;
    client.set_resume_position("item", Ticks(0)).await.expect("cleared");
    let requests = server.received_requests().await.expect("recording is on");
    assert_eq!(body(&requests[0]), json!({ "PlaybackPositionTicks": 0 }));
}

/// Approving a device sends its code as a query parameter, and the server's refusals keep their
/// meaning: `404` for a code it doesn't know, `401` when Quick Connect is off.
#[tokio::test]
async fn authorising_a_device_sends_the_code_and_maps_the_refusals() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/QuickConnect/Authorize"))
        .and(query_param("code", "123456"))
        .respond_with(ResponseTemplate::new(200).set_body_json(true))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/QuickConnect/Authorize"))
        .and(query_param("code", "000000"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/QuickConnect/Authorize"))
        .and(query_param("code", "off"))
        .respond_with(ResponseTemplate::new(401).set_body_string("Quick connect is disabled"))
        .mount(&server)
        .await;
    let client = client(&server).await;
    client.quick_connect_authorize("123456").await.expect("approved");
    assert!(matches!(
        client.quick_connect_authorize("000000").await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        client.quick_connect_authorize("off").await,
        Err(Error::Unauthorized)
    ));
}

/// The search names the language in the path and asks for exact matches only when told to;
/// the result's optional fields may be missing or `null`.
#[tokio::test]
async fn subtitle_search_decodes_results() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Items/item1/RemoteSearch/Subtitles/por"))
        .and(query_param("isPerfectMatch", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"Id": "os_a/b+c==", "Name": "Movie.2020.1080p", "ProviderName": "Open Subtitles", "Format": "srt",
             "ThreeLetterISOLanguageName": "por", "DownloadCount": 1200, "CommunityRating": 7.5, "IsHashMatch": true},
            {"Id": "x", "Name": "Other", "ProviderName": null, "DownloadCount": null, "IsHashMatch": null}
        ])))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Items/item1/RemoteSearch/Subtitles/eng"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(1)
        .mount(&server)
        .await;

    let client = client(&server).await;
    let found = client.search_subtitles("item1", "por", true).await.unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].id, "os_a/b+c==");
    assert_eq!(found[0].download_count, Some(1200));
    assert!(found[0].is_hash_match);
    assert_eq!(found[1].provider_name, None);
    assert!(!found[1].is_hash_match);

    assert!(client.search_subtitles("item1", "eng", false).await.unwrap().is_empty());
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests[1].url.query(), None, "no isPerfectMatch unless asked");
}

/// The download id is one path segment, however odd, and a user without the permission
/// gets `Forbidden`.
#[tokio::test]
async fn subtitle_download_posts_the_encoded_id() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/Items/item1/RemoteSearch/Subtitles/os_a%2Fb%2Bc%3D%3D"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Items/item2/RemoteSearch/Subtitles/eng"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;

    let client = client(&server).await;
    client.download_subtitle("item1", "os_a/b+c==").await.unwrap();
    let err = client.search_subtitles("item2", "eng", false).await.unwrap_err();
    assert!(matches!(err, Error::Forbidden), "{err:?}");
}

/// The server's text is cut to 500 bytes for the error, and the cut can fall inside a
/// character: `String::truncate` panics there.
#[tokio::test]
async fn an_error_body_is_cut_on_a_character_boundary() {
    let server = MockServer::start().await;
    // 600 two-byte characters: byte 500 is a boundary, so shift it with a one-byte prefix.
    for (route, text) in [("a", "é".repeat(600)), ("b", format!("x{}", "é".repeat(600)))] {
        Mock::given(path(format!("/Items/{route}")))
            .respond_with(ResponseTemplate::new(500).set_body_string(text))
            .mount(&server)
            .await;
    }
    let client = client(&server).await;
    for (id, kept) in [("a", 500), ("b", 499)] {
        match client.delete_item(id).await {
            Err(Error::Status { status, message }) => {
                assert_eq!(status, 500);
                assert_eq!(message.len(), kept, "{id}");
                assert!(message.chars().all(|c| c == 'é' || c == 'x'));
            }
            other => panic!("expected a status error, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn a_short_error_body_comes_back_whole() {
    let server = MockServer::start().await;
    let text = "é".repeat(249); // 498 bytes
    Mock::given(path("/Items/a"))
        .respond_with(ResponseTemplate::new(500).set_body_string(text.clone()))
        .mount(&server)
        .await;
    match client(&server).await.delete_item("a").await {
        Err(Error::Status { message, .. }) => assert_eq!(message, text),
        other => panic!("expected a status error, got {other:?}"),
    }
}

/// A redirect is followed within the server only: another host (or port) would get the request's
/// body, at sign-in the password.
#[tokio::test]
async fn a_redirect_that_leaves_the_server_is_refused() {
    let server = MockServer::start().await;
    let elsewhere = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(ResponseTemplate::new(307).insert_header("Location", format!("{}/x", elsewhere.uri())))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(307).insert_header("Location", "/moved"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/moved"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let client = client(&server).await;

    let err = client.public_info().await.expect_err("the redirect is refused");
    assert!(matches!(&err, Error::Http(e) if e.is_redirect()), "{err:?}");
    assert!(elsewhere.received_requests().await.expect("recorded").is_empty());

    // Within the server it is followed, to whatever answers there.
    assert!(matches!(client.current_user().await, Err(Error::NotFound)));
}

/// A revoked token on the session websocket surfaces as `Unauthorized` (like a REST 401)
/// instead of being swallowed as a transient connect failure, and the socket stops retrying.
#[tokio::test]
async fn socket_unauthorized_is_reported_and_not_retried() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/socket"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&server)
        .await;
    let mut events = client(&server).await.socket();
    let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .expect("an event arrives")
        .expect("the channel is open");
    assert!(matches!(event, SocketEvent::Unauthorized), "{event:?}");
    let end = tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .expect("the channel closes instead of retrying");
    assert!(end.is_none(), "unexpected event after Unauthorized: {end:?}");
}

/// The websocket client shares the API client's same-server redirect policy.
#[tokio::test]
async fn socket_follows_a_same_server_redirect() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/socket"))
        .respond_with(ResponseTemplate::new(307).insert_header("Location", "/socket-moved"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/socket-moved"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&server)
        .await;
    let mut events = client(&server).await.socket();
    let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .expect("an event arrives")
        .expect("the channel is open");
    assert!(matches!(event, SocketEvent::Unauthorized), "{event:?}");
}

/// A server that takes the request and never answers: the wait for its headers ends as a stall
/// instead of holding the download for the whole transfer's limit. The stall limit is
/// `Client::download_with`'s, so the test needn't wait the real 30 s.
#[tokio::test]
async fn a_server_that_never_answers_stalls_the_download() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Items/item/Download"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(b"late")
                .set_delay(Duration::from_secs(5)),
        )
        .mount(&server)
        .await;
    let client = client(&server).await;
    let started = std::time::Instant::now();
    let err = client
        .download_with(client.download_url("item"), 0, None, Duration::from_millis(200))
        .await
        .err();
    assert!(matches!(err, Some(Error::Stalled)), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(3), "it gave up at the limit");
}

/// A resume asks with `If-Range`, the validator the first response gave: a strong `ETag`, else
/// `Last-Modified`, and never a weak `ETag`, which a range request can't compare.
#[tokio::test]
async fn a_download_gives_its_validator_and_resumes_with_it() {
    let server = MockServer::start().await;
    for (route, headers) in [
        (
            "etag",
            vec![("etag", "\"abc\""), ("last-modified", "Wed, 21 Oct 2026 07:28:00 GMT")],
        ),
        ("date", vec![("last-modified", "Wed, 21 Oct 2026 07:28:00 GMT")]),
        (
            "weak",
            vec![
                ("etag", "W/\"abc\""),
                ("last-modified", "Wed, 21 Oct 2026 07:28:00 GMT"),
            ],
        ),
        ("none", vec![]),
    ] {
        let mut reply = ResponseTemplate::new(200).set_body_bytes(b"hello");
        for (name, value) in headers {
            reply = reply.insert_header(name, value);
        }
        Mock::given(method("GET"))
            .and(path(format!("/Items/{route}/Download")))
            .respond_with(reply)
            .mount(&server)
            .await;
    }
    let client = client(&server).await;
    let mut validators = Vec::new();
    for route in ["etag", "date", "weak", "none"] {
        let download = client
            .download(client.download_url(route), 0)
            .await
            .expect("a download");
        validators.push(download.validator);
    }
    assert_eq!(
        validators,
        [
            Some("\"abc\"".to_owned()),
            Some("Wed, 21 Oct 2026 07:28:00 GMT".to_owned()),
            Some("Wed, 21 Oct 2026 07:28:00 GMT".to_owned()),
            None,
        ]
    );

    Mock::given(method("GET"))
        .and(path("/Items/item/Download"))
        .and(header("range", "bytes=3-"))
        .and(header("if-range", "\"abc\""))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("content-range", "bytes 3-4/5")
                .set_body_bytes(b"lo"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let download = client
        .download_resuming(client.download_url("item"), 3, Some("\"abc\""))
        .await
        .expect("a download");
    assert!(download.partial);
    assert_eq!(body_of(download).await, b"lo");
}

/// A range the server can't satisfy is a status error the caller can tell from a failure.
#[tokio::test]
async fn a_range_past_the_end_is_told_apart() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Items/item/Download"))
        .respond_with(ResponseTemplate::new(416))
        .mount(&server)
        .await;
    let client = client(&server).await;
    let err = client
        .download(client.download_url("item"), 5)
        .await
        .err()
        .expect("an error");
    assert!(err.is_range_not_satisfiable(), "{err:?}");
    assert!(!Error::NotFound.is_range_not_satisfiable());
}

#[tokio::test]
async fn lapse_lists_subtitles_with_nullable_metadata() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Lapse/Items/item1/Subtitles"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "Path": "/media/movie.eng.srt", "DisplayName": "English", "Language": "eng",
                "Format": "srt", "NeedsConversion": false, "Supported": true, "TextBased": true,
                "IsEmbedded": false, "Codec": null, "Synced": true
            },
            { "Path": "embedded:5", "Language": null, "Supported": null, "IsEmbedded": true, "Codec": "ass" }
        ])))
        .expect(1)
        .mount(&server)
        .await;
    let listed = client(&server).await.lapse_subtitles("item1").await.unwrap();
    let [external, embedded] = listed.as_slice() else {
        panic!("expected an external and an embedded subtitle");
    };
    assert_eq!(external.path.as_deref(), Some("/media/movie.eng.srt"));
    assert_eq!(external.display_name.as_deref(), Some("English"));
    assert_eq!(external.language.as_deref(), Some("eng"));
    assert_eq!(external.format.as_deref(), Some("srt"));
    assert_eq!(external.needs_conversion, Some(false));
    assert_eq!(external.supported, Some(true));
    assert_eq!(external.text_based, Some(true));
    assert_eq!(external.is_embedded, Some(false));
    assert_eq!(external.codec, None);
    assert_eq!(external.synced, Some(true));
    assert_eq!(embedded.display_name, None);
    assert_eq!(embedded.language, None);
    assert_eq!(embedded.supported, None);
    assert_eq!(embedded.is_embedded, Some(true));
    assert_eq!(embedded.codec.as_deref(), Some("ass"));
}

#[tokio::test]
async fn lapse_sync_uses_auto_and_a_backed_up_sidecar_then_can_rescan() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/Lapse/Sync"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Success": true, "OffsetMs": 1200, "Slope": 1.0, "Intercept": 1.2,
            "PartOffsetsMs": [1200, 1320], "PartStarts": [42], "Confidence": 0.9,
            "Verdict": "solid", "LowConfidence": false, "Forced": false, "Skipped": false,
            "AlreadyInSync": false, "Unconfirmed": false, "InputPath": "/media/movie.eng.srt",
            "OutputPath": "/media/movie.eng.shifted.srt", "Error": null, "EngineId": "lapse",
            "CountsAsSynced": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/Lapse/Items/item1/Rescan"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let client = client(&server).await;
    let result = client.lapse_sync("item1", "/media/movie.eng.srt").await.unwrap();
    assert_eq!(result.outcome(), SyncOutcome::Solid);
    assert_eq!(result.offset_ms, Some(1200));
    assert_eq!(result.slope, Some(1.0));
    assert_eq!(result.intercept, Some(1.2));
    assert_eq!(result.part_offsets_ms.as_deref(), Some(&[1200, 1320][..]));
    assert_eq!(result.part_starts.as_deref(), Some(&[42][..]));
    assert_eq!(result.confidence, Some(0.9));
    assert_eq!(result.verdict.as_deref(), Some("solid"));
    assert_eq!(result.engine_id.as_deref(), Some("lapse"));
    assert_eq!(result.input_path.as_deref(), Some("/media/movie.eng.srt"));
    assert_eq!(result.output_path.as_deref(), Some("/media/movie.eng.shifted.srt"));
    assert_eq!(result.error, None);
    client.lapse_rescan("item1").await.unwrap();

    let requests = server.received_requests().await.unwrap();
    assert_eq!(
        body(&requests[0]),
        json!({
            "ItemId": "item1", "SubtitlePath": "/media/movie.eng.srt",
            "EngineId": "lapse", "Mode": "Auto", "OutputMode": "SidecarWithBackup"
        })
    );
    for request in requests {
        let auth = request.headers.get("Authorization").unwrap().to_str().unwrap();
        assert!(auth.contains(&format!("Token=\"{TOKEN}\"")));
    }
}

#[tokio::test]
async fn lapse_access_reads_permissions_and_tolerates_missing_fields() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Lapse/Access"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "CanEditSubtitles": true, "IsAdministrator": false
        })))
        .expect(1)
        .mount(&server)
        .await;
    let access = client(&server).await.lapse_access().await.unwrap();
    assert!(access.can_edit_subtitles);
    assert!(!access.is_administrator);

    // Access turned off for the account: the plugin still answers 200 with the flag false.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Lapse/Access"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "CanEditSubtitles": false })))
        .expect(1)
        .mount(&server)
        .await;
    let access = client(&server).await.lapse_access().await.unwrap();
    assert!(!access.can_edit_subtitles);
    assert!(!access.is_administrator, "a missing field defaults to false");
}

#[tokio::test]
async fn lapse_access_maps_a_missing_plugin_and_denied_tokens() {
    for (status, expected) in [(404, "not found"), (401, "not authorized"), (403, "access denied")] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/Lapse/Access"))
            .respond_with(ResponseTemplate::new(status))
            .expect(1)
            .mount(&server)
            .await;
        let err = client(&server).await.lapse_access().await.expect_err("an error");
        assert_eq!(err.to_string(), expected, "{status}");
        match status {
            404 => assert!(matches!(err, Error::NotFound)),
            401 => assert!(matches!(err, Error::Unauthorized)),
            _ => assert!(matches!(err, Error::Forbidden)),
        }
    }
}

#[tokio::test]
async fn lapse_maps_missing_plugin_and_permission_denials() {
    let server = MockServer::start().await;
    for (verb, route, status) in [
        ("GET", "/Lapse/Items/item1/Subtitles", 404),
        ("POST", "/Lapse/Sync", 403),
        ("POST", "/Lapse/Items/item1/Rescan", 403),
    ] {
        Mock::given(method(verb))
            .and(path(route))
            .respond_with(ResponseTemplate::new(status))
            .expect(1)
            .mount(&server)
            .await;
    }
    let client = client(&server).await;
    assert!(matches!(client.lapse_subtitles("item1").await, Err(Error::NotFound)));
    assert!(matches!(client.lapse_sync("item1", "sub").await, Err(Error::Forbidden)));
    assert!(matches!(client.lapse_rescan("item1").await, Err(Error::Forbidden)));
}

/// `/Plugins` lists each plugin with the status it's in, and a shorter entry an older server
/// writes still decodes, with the fields it leaves out at their defaults.
#[tokio::test]
async fn installed_plugins_read_each_plugins_status() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Plugins"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "Name": "Intro Skipper",
                "Version": "1.10.0.0",
                "Id": "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b",
                "Status": "Active",
                "Description": "Analyzes episodes for intros and credits.",
                "ConfigurationFileName": "IntroSkipper.xml",
                "CanUninstall": true,
                "HasImage": true
            },
            {
                "Name": "Intro Skipper",
                "Id": "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b",
                "Status": "Disabled"
            }
        ])))
        .expect(1)
        .mount(&server)
        .await;

    let plugins = client(&server).await.installed_plugins().await.expect("the list");
    assert_eq!(plugins.len(), 2);
    let active = &plugins[0];
    assert_eq!(active.name, "Intro Skipper");
    assert_eq!(active.version, "1.10.0.0");
    assert_eq!(active.id, "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b");
    assert_eq!(active.status, "Active");
    assert_eq!(
        active.description.as_deref(),
        Some("Analyzes episodes for intros and credits.")
    );
    assert_eq!(active.configuration_file_name.as_deref(), Some("IntroSkipper.xml"));
    assert!(active.can_uninstall && active.has_image);

    let disabled = &plugins[1];
    assert_eq!(disabled.status, "Disabled");
    assert_eq!(disabled.version, "");
    assert_eq!(disabled.description, None);
    assert!(!disabled.can_uninstall && !disabled.has_image);
}

/// `/Plugins` is the administrator's: an account without the right is refused, which is how a
/// caller knows it can't tell an installed plugin from a missing one.
#[tokio::test]
async fn installed_plugins_maps_a_refused_account() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/Plugins"))
        .respond_with(ResponseTemplate::new(403))
        .expect(1)
        .mount(&server)
        .await;
    let err = client(&server).await.installed_plugins().await.expect_err("an error");
    assert!(matches!(err, Error::Forbidden));
}
