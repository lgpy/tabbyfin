//! mpv playback for the app.
//!
//! libmpv renders into a [`libmpv::VideoOutput`] the UI draws, in a form the UI said it can take
//! ([`libmpv::VideoImport`]); see `docs/in-app-video.md`. By
//! default it runs in a separate player host process (this executable with `--player-host`,
//! see [`host`] and [`remote`]), so an mpv or GPU driver crash doesn't take the app down;
//! `TABBYFIN_PLAYER=embedded` runs it inside the app instead. Commands are async; player
//! state arrives as [`PlayerEvent`]s on a channel. Dropping the [`Player`] stops playback. Must
//! be used from within a tokio runtime.
//!
//! On Android there's a second engine, Media3's ExoPlayer ([`Engine::Media3`], the default
//! there), behind the same API. It takes the app's mpv commands and properties except for loading,
//! which goes directly as a semantic URL/start request.

mod adapter;
#[cfg(target_os = "android")]
pub mod android;
mod aspect;
mod audio;
mod events;
pub mod host;
pub mod libmpv;
#[cfg(target_os = "android")]
mod media3;
mod remote;
mod stats;
mod subtitles;
mod wire;

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;

pub use adapter::PlayerSession;
pub use aspect::{AspectStep, apply_aspect, apply_aspect_step, aspect_plan, media3_mode, mpv_properties};
pub use audio::{
    AudioPlan, AudioStep, apply_audio, apply_audio_step, audio_plan, audio_properties, channels_mpv, passthrough_mpv,
};
pub use events::{Cue, CueImage, Cues, EndReason, PlayerEvent};
pub use stats::{STATS_PROPERTIES, Stats};
pub use subtitles::subtitle_properties;
pub use tabbyfin_core::{AudioDevice, AudioSettings, Channels, Engine, MAX_VOLUME, Passthrough};

/// How long the player host process may take to answer the start request (and how long the host
/// waits for the app to send that request before exiting).
pub(crate) const START_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the player host may take to answer a request before it is treated as wedged: the
/// waiting caller gets an error (property queries get `None` values), the host is killed, and
/// everything else waiting on it is released.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the embedded render thread may take to create its render context and report
/// ready before starting the player fails.
pub(crate) const RENDER_READY_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to start a player thread: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("libmpv isn't available: {0}")]
    LibmpvUnavailable(String),
    #[error("mpv rejected `{command}`: {message}")]
    Command { command: String, message: String },
    /// GPU video output couldn't be set up; playback uses software rendering instead.
    #[error("{0}")]
    GpuUnavailable(String),
    #[error("mpv has exited")]
    Closed,
    /// The player host process failed (see [`remote`]).
    #[error("player process: {0}")]
    Host(String),
    /// The player host or embedded video output didn't answer or become ready in time.
    #[error("player timed out: {0}")]
    Timeout(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A player: mpv, or on Android possibly Media3 ([`Engine`]).
pub struct Player(Backend);

enum Backend {
    /// libmpv in this process. Its calls block, so they run on tokio's blocking pool.
    Embedded(Arc<libmpv::EmbeddedPlayer>),
    /// libmpv in a player host process. Boxed: it's much larger than the embedded handle.
    Remote(Box<remote::RemotePlayer>),
    /// Media3 (ExoPlayer) through `Media3Bridge.java`. Its calls go over JNI and only post to
    /// ExoPlayer's thread, but attaching a thread can block, so they run on the blocking pool.
    #[cfg(target_os = "android")]
    Media3(Arc<media3::Media3Player>),
}

type Started = (Player, mpsc::UnboundedReceiver<PlayerEvent>, libmpv::VideoOutput);

impl Player {
    /// Starts a player: Media3 if asked for on Android, else mpv, in a player host process unless
    /// `TABBYFIN_PLAYER=embedded` or on Android (where an app can't start its own executable
    /// again), with a video output whose frames the UI can draw (`import`). Fails with
    /// [`Error::LibmpvUnavailable`] where libmpv can't be loaded.
    pub async fn spawn(import: libmpv::VideoImport, engine: Engine) -> Result<Started> {
        #[cfg(target_os = "android")]
        if engine == Engine::Media3 {
            let (player, events, video) = tokio::task::spawn_blocking(media3::Media3Player::spawn)
                .await
                .map_err(|_| Error::Closed)??;
            return Ok((Player(Backend::Media3(Arc::new(player))), events, video));
        }
        #[cfg(not(target_os = "android"))]
        let _ = engine;
        if cfg!(target_os = "android") || std::env::var("TABBYFIN_PLAYER").as_deref() == Ok("embedded") {
            return Self::spawn_embedded(import).await;
        }
        let (player, events, video) = remote::RemotePlayer::spawn(import).await?;
        Ok((Player(Backend::Remote(Box::new(player))), events, video))
    }

    /// Starts mpv in this process.
    pub(crate) async fn spawn_embedded(import: libmpv::VideoImport) -> Result<Started> {
        let (player, events) = tokio::task::spawn_blocking(move || libmpv::EmbeddedPlayer::spawn(import))
            .await
            .map_err(|_| Error::Closed)??;
        let video = player.video();
        Ok((Player(Backend::Embedded(Arc::new(player))), events, video))
    }

    /// Runs a raw mpv command, e.g. `json!(["seek", 10, "relative"])`.
    pub async fn command(&self, command: Value) -> Result<()> {
        let args = match command {
            Value::Array(args) => args,
            other => vec![other],
        };
        match &self.0 {
            Backend::Embedded(player) => {
                let player = player.clone();
                blocking(move || player.command(&args)).await
            }
            Backend::Remote(player) => player.command(args).await,
            #[cfg(target_os = "android")]
            Backend::Media3(player) => {
                let player = player.clone();
                blocking(move || player.command(&args)).await
            }
        }
    }

    /// Whether this player is Media3 (Android's ExoPlayer) rather than libmpv.
    pub fn is_media3(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            matches!(&self.0, Backend::Media3(_))
        }
        #[cfg(not(target_os = "android"))]
        {
            false
        }
    }

    /// Sets how the picture fills the window on Media3: `fit`, `fill`, `stretch`, `16:9` or
    /// `4:3`. A no-op on mpv, which takes the equivalent properties instead.
    pub async fn set_aspect(&self, mode: &str) -> Result<()> {
        match &self.0 {
            #[cfg(target_os = "android")]
            Backend::Media3(player) => {
                let (player, mode) = (player.clone(), mode.to_owned());
                blocking(move || player.set_aspect(&mode)).await
            }
            _ => {
                let _ = mode;
                Ok(())
            }
        }
    }

    pub async fn set_property(&self, name: &str, value: impl Into<Value>) -> Result<()> {
        let value = value.into();
        match &self.0 {
            Backend::Embedded(player) => {
                let (player, name) = (player.clone(), name.to_owned());
                blocking(move || player.set_property(&name, &value)).await
            }
            Backend::Remote(player) => player.set_property(name, value).await,
            #[cfg(target_os = "android")]
            Backend::Media3(player) => {
                let (player, name) = (player.clone(), name.to_owned());
                blocking(move || player.set_property(&name, &value)).await
            }
        }
    }

    /// mpv's properties as text (`hwdec-current`, `video-params/w`…), in the order asked; `None`
    /// for one with no value now, and for all of them where the player has none to give
    /// (Media3, or an mpv that's gone). For the playback info, so the app asks only while it's
    /// shown.
    pub async fn properties(&self, names: &[&str]) -> Vec<Option<String>> {
        match &self.0 {
            Backend::Embedded(player) => {
                let (player, names): (_, Vec<String>) =
                    (player.clone(), names.iter().map(|n| (*n).to_owned()).collect());
                tokio::task::spawn_blocking(move || player.properties(&names))
                    .await
                    .unwrap_or_default()
            }
            Backend::Remote(player) => player.properties(names).await,
            #[cfg(target_os = "android")]
            Backend::Media3(_) => vec![None; names.len()],
        }
        .into_iter()
        .chain(std::iter::repeat(None))
        .take(names.len())
        .collect()
    }

    /// An mpv property as text; a list or map (`audio-device-list`) comes as JSON. mpv only:
    /// Media3 has no such properties.
    pub async fn get_property(&self, name: &str) -> Result<String> {
        match &self.0 {
            Backend::Embedded(player) => {
                let (player, name) = (player.clone(), name.to_owned());
                tokio::task::spawn_blocking(move || player.get_property(&name))
                    .await
                    .map_err(|_| Error::Closed)?
            }
            Backend::Remote(player) => player.get_property(name).await,
            #[cfg(target_os = "android")]
            Backend::Media3(_) => Err(Error::Command {
                command: format!("get {name}"),
                message: "Media3 has no mpv properties".into(),
            }),
        }
    }

    /// The audio outputs mpv found, from `audio-device-list`.
    pub async fn audio_devices(&self) -> Result<Vec<AudioDevice>> {
        let list = self.get_property("audio-device-list").await?;
        audio::parse_devices(&list)
    }

    /// Loads a file. On mpv, options are set as properties first so this works with every mpv
    /// version (the `loadfile` argument list changed in 0.38). A stream URL arrives already
    /// wrapped in the app's loopback proxy, which authenticates it.
    pub async fn load(&self, url: &str, title: Option<String>, start: Option<Duration>) -> Result<()> {
        #[cfg(target_os = "android")]
        if let Backend::Media3(player) = &self.0 {
            let (player, url) = (player.clone(), url.to_owned());
            return blocking(move || player.load(&url, title.as_deref(), start)).await;
        }
        for step in mpv_load_plan(url, title.as_deref(), start) {
            self.load_step(step).await?;
        }
        Ok(())
    }

    /// Executes one semantic step from [`mpv_load_plan`], keeping engine details in this crate.
    pub async fn load_step(&self, step: MpvLoadStep) -> Result<()> {
        match step {
            MpvLoadStep::Title(title) => self.set_media_title(&title).await,
            MpvLoadStep::Start(start) => self.set_start(start).await,
            MpvLoadStep::File(url) => self.load_file(&url).await,
        }
    }

    async fn set_media_title(&self, title: &str) -> Result<()> {
        self.set_property("force-media-title", title).await
    }

    async fn set_start(&self, start: Option<Duration>) -> Result<()> {
        self.set_property("start", formatted_start(start)).await
    }

    async fn load_file(&self, url: &str) -> Result<()> {
        self.command(json!(["loadfile", url, "replace"])).await
    }

    /// Adds an external subtitle track, selecting it if `select`. Call after
    /// [`PlayerEvent::FileLoaded`].
    pub async fn add_subtitle(&self, url: &str, title: &str, language: Option<&str>, select: bool) -> Result<()> {
        let flag = if select { "select" } else { "auto" };
        self.command(json!(["sub-add", url, flag, title, language.unwrap_or("")]))
            .await
    }

    /// Asks mpv to stop. [`PlayerEvent::Exited`] follows.
    pub async fn quit(&self) -> Result<()> {
        match self.command(json!(["quit"])).await {
            Ok(()) | Err(Error::Closed) => Ok(()),
            Err(err) => Err(err),
        }
    }
}

/// One semantic mpv load operation. Raw property names and commands stay in the player crate so
/// a shell can gate each step without adopting the engine's command vocabulary.
#[derive(Debug, PartialEq)]
pub enum MpvLoadStep {
    Title(String),
    Start(Option<Duration>),
    File(String),
}

/// mpv's start property. Media3's old property arm parsed this same string, so sharing it keeps
/// its three-decimal rounding as well as the `none` to zero fallback.
fn formatted_start(start: Option<Duration>) -> String {
    start
        .map(|duration| format!("{:.3}", duration.as_secs_f64()))
        .unwrap_or_else(|| "none".into())
}

/// The mpv load sequence, kept pure so its ordering and units are tested without an engine.
pub fn mpv_load_plan(url: &str, title: Option<&str>, start: Option<Duration>) -> Vec<MpvLoadStep> {
    let mut plan = Vec::with_capacity(3);
    if let Some(title) = title {
        plan.push(MpvLoadStep::Title(title.to_owned()));
    }
    plan.push(MpvLoadStep::Start(start));
    plan.push(MpvLoadStep::File(url.to_owned()));
    plan
}

/// Media3's semantic load payload. The title is deliberately unused, as its old
/// `force-media-title` property arm was a no-op; the Java bridge reads only these fields.
#[cfg(any(target_os = "android", test))]
fn media3_load_payload(url: &str, _title: Option<&str>, start: Option<Duration>) -> Value {
    let start: f64 = formatted_start(start).parse().unwrap_or(0.);
    json!({
        "op": "load",
        "url": url,
        "start": start,
    })
}

async fn blocking(f: impl FnOnce() -> Result<()> + Send + 'static) -> Result<()> {
    tokio::task::spawn_blocking(f).await.map_err(|_| Error::Closed)?
}

/// The [`EndReason::Error`] message when the player host process died (an mpv or GPU driver
/// crash), as opposed to a stream or file error.
pub const HOST_CRASHED: &str = "the player process stopped unexpectedly";

/// Whether an [`EndReason::Error`] message says the device can't decode the file, so that the same
/// file would fail again and a converted one may play. They're Media3's names: mpv has its own
/// decoders for what the device lacks.
pub fn is_undecodable(message: &str) -> bool {
    [
        "ERROR_CODE_DECODER_INIT_FAILED",
        "ERROR_CODE_DECODER_QUERY_FAILED",
        "ERROR_CODE_DECODING_FAILED",
        "ERROR_CODE_DECODING_FORMAT_EXCEEDS_CAPABILITIES",
        "ERROR_CODE_DECODING_FORMAT_UNSUPPORTED",
        "ERROR_CODE_PARSING_CONTAINER_UNSUPPORTED",
    ]
    .iter()
    .any(|code| message.starts_with(code))
}

/// Whether this process was started as the player host (`--player-host`). The app checks this
/// first thing in `main` and then calls [`host::run`] instead of starting its UI.
pub fn is_host_process() -> bool {
    std::env::args().nth(1).as_deref() == Some(host::HOST_ARG)
}

/// The audio outputs on this machine, asked of a player started just for it (the device list
/// is mpv's, and mpv runs in its own process). Fails where libmpv can't start.
pub async fn list_audio_devices() -> Result<Vec<AudioDevice>> {
    let (player, _events, _video) = Player::spawn(libmpv::VideoImport::Pixels, Engine::Mpv).await?;
    let devices = player.audio_devices().await;
    let _ = player.quit().await;
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_decoder_that_refuses_the_file_makes_it_undecodable() {
        assert!(is_undecodable(
            "ERROR_CODE_DECODING_FAILED: Decoder failed: c2.goldfish.hevc.decoder"
        ));
        assert!(is_undecodable("ERROR_CODE_DECODING_FORMAT_UNSUPPORTED"));
        // Another app took the decoder, the network went, or mpv couldn't open it.
        assert!(!is_undecodable("ERROR_CODE_DECODING_RESOURCES_RECLAIMED"));
        assert!(!is_undecodable("ERROR_CODE_IO_NETWORK_CONNECTION_FAILED: timeout"));
        assert!(!is_undecodable("loading failed"));
        assert!(!is_undecodable(HOST_CRASHED));
    }

    #[test]
    fn mpv_load_plan_preserves_order_title_and_start_units() {
        let url = "http://127.0.0.1:8096/movie?token-free=1";
        let start = Some(Duration::from_micros(1_234_567));
        assert_eq!(
            mpv_load_plan(url, Some("Pilot"), start),
            vec![
                MpvLoadStep::Title("Pilot".into()),
                MpvLoadStep::Start(start),
                MpvLoadStep::File(url.into()),
            ]
        );
        assert_eq!(formatted_start(start), "1.235");
        assert_eq!(
            mpv_load_plan("file:///movie", None, Some(Duration::from_millis(90_500))),
            vec![
                MpvLoadStep::Start(Some(Duration::from_millis(90_500))),
                MpvLoadStep::File("file:///movie".into()),
            ]
        );
        assert_eq!(formatted_start(Some(Duration::from_millis(90_500))), "90.500");
        assert_eq!(
            mpv_load_plan("file:///movie", None, None),
            vec![MpvLoadStep::Start(None), MpvLoadStep::File("file:///movie".into())]
        );
        assert_eq!(formatted_start(None), "none");
    }

    #[test]
    fn media3_load_payload_preserves_the_existing_bridge_contract() {
        let url = "http://127.0.0.1:8096/movie?token-free=1";
        let start = Some(Duration::from_micros(1_234_567));
        let expected = json!({"op": "load", "url": url, "start": 1.235});
        assert_eq!(media3_load_payload(url, Some("Ignored by Media3"), start), expected);
        assert_eq!(media3_load_payload(url, None, start), expected);
        assert_eq!(
            media3_load_payload("file:///movie", None, None),
            json!({"op": "load", "url": "file:///movie", "start": 0.0})
        );
    }
}
