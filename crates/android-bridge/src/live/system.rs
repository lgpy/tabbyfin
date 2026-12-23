//! What the phone's system needs of playback: the picture-in-picture offer, the seek step its
//! controls jump, and which player is running, so the app knows whether it must take audio focus
//! and watch for unplugged headphones itself.

use tabbyfin_core::config::{AndroidPlayer, Config};
use tabbyfin_core::pip;
use tabbyfin_engine::playback::NowPlaying;
use tabbyfin_engine::services::Services;

use super::LiveSession;
use crate::error::BridgeError;

/// The player a session runs on, which decides who handles audio focus and unplugged headphones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlayerEngine {
    /// Media3's ExoPlayer sets its audio attributes and handles both itself (Media3Bridge).
    ExoPlayer,
    /// mpv leaves audio focus and becoming-noisy to the app.
    Mpv,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SystemState {
    /// The picture-in-picture window's shape (width over height) while a video plays on this
    /// phone. `None` for music, casting, or nothing playing.
    pub pip_aspect: Option<f32>,
    /// Seconds the player's skip buttons and seek step jump (the setting).
    pub seek_step: f64,
    /// Which player plays: the session's own while it plays, otherwise the configured one.
    pub engine: PlayerEngine,
}

impl SystemState {
    fn of(services: &Services) -> Self {
        let playing = services.playback.now_playing();
        let pip_aspect = picture_aspect(playing, services.is_casting());
        let engine = match playing {
            Some(session) if session.mpv => PlayerEngine::Mpv,
            Some(_) => PlayerEngine::ExoPlayer,
            None => engine_of(Config::load().android_player.unwrap_or_default()),
        };
        Self {
            pip_aspect,
            seek_step: services.playback.seek_step(),
            engine,
        }
    }
}

/// The video's width over its height while a picture may show it: only when it isn't casting and
/// the source has a video stream (core's picture policy). Audio has no picture.
fn picture_aspect(playing: Option<&NowPlaying>, casting: bool) -> Option<f32> {
    if casting {
        return None;
    }
    let playing = playing?;
    pip::window_aspect(&playing.source, playing.aspect)
}

fn engine_of(player: AndroidPlayer) -> PlayerEngine {
    match player {
        AndroidPlayer::Media3 => PlayerEngine::ExoPlayer,
        AndroidPlayer::Mpv => PlayerEngine::Mpv,
    }
}

#[uniffi::export]
impl LiveSession {
    /// What the phone's system needs to know of playback, for its media session,
    /// picture-in-picture and audio focus handling.
    pub async fn system_state(&self) -> Result<SystemState, BridgeError> {
        self.see(|services| SystemState::of(services)).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use jellyfin::models::{BaseItemDto, MediaSourceInfo};
    use serde_json::json;
    use tabbyfin_engine::services::Services;
    use tabbyfin_engine::testing::{ConfigDir, FixtureServer, block_on, session};
    use tabbyfin_engine::wake::Wake;

    use super::*;
    use crate::live::{LiveSession, PlayerState, SessionEvent, SessionListener, Subtitles};

    struct Quiet;

    impl SessionListener for Quiet {
        fn on_player(&self, _: Option<PlayerState>) {}

        fn on_subtitles(&self, _: Subtitles) {}

        fn on_event(&self, _: SessionEvent) {}
    }

    fn item() -> BaseItemDto {
        serde_json::from_value(json!({"Id": "film", "Name": "A Film", "Type": "Movie"})).unwrap()
    }

    fn source(stream: serde_json::Value) -> MediaSourceInfo {
        serde_json::from_value(json!({"Id": "s", "MediaStreams": [stream]})).unwrap()
    }

    fn video(width: u32, height: u32) -> MediaSourceInfo {
        source(json!({"Index": 0, "Type": "Video", "Width": width, "Height": height}))
    }

    fn music() -> MediaSourceInfo {
        source(json!({"Index": 0, "Type": "Audio"}))
    }

    #[test]
    fn the_state_reports_the_configured_player_and_skip_step() {
        let _config = ConfigDir::new("bridge-system-state-follows-config");
        Config::update_save(|config| {
            config.android_player = Some(AndroidPlayer::Mpv);
            config.seek_step = Some(30);
        })
        .unwrap();
        let server = FixtureServer::start();
        let live = LiveSession::open(session(&server), Arc::new(Quiet));
        let calling = Arc::clone(&live);
        let state = block_on(async move { calling.system_state().await }).unwrap();
        assert_eq!(state.engine, PlayerEngine::Mpv);
        assert_eq!(state.seek_step, 30.0);
        assert_eq!(state.pip_aspect, None);
        live.end();
    }

    #[test]
    fn a_playing_video_offers_its_picture_and_music_does_not() {
        let _config = ConfigDir::new("bridge-system-state-picture");
        let server = FixtureServer::start();
        let mut services = Services::new(session(&server), &Wake::default());

        // 2.4:1 is clamped to the widest picture the system takes.
        let _commands = services.playback.start_for_test(item(), video(1920, 800));
        let playing = services.playback.now_playing();
        assert_eq!(picture_aspect(playing, false), Some(2.39_f32));
        assert_eq!(picture_aspect(playing, true), None, "casting has no picture here");
        assert_eq!(
            SystemState::of(&services).engine,
            PlayerEngine::Mpv,
            "a test session runs on mpv"
        );
        assert_eq!(SystemState::of(&services).seek_step, 10.0);

        let _commands = services.playback.start_for_test(item(), music());
        assert_eq!(
            SystemState::of(&services).pip_aspect,
            None,
            "music has no picture to show"
        );
    }

    #[test]
    fn a_forced_shape_changes_the_pictures_aspect() {
        let _config = ConfigDir::new("bridge-system-state-forced-shape");
        let server = FixtureServer::start();
        let mut services = Services::new(session(&server), &Wake::default());
        let _commands = services.playback.start_for_test(item(), video(1920, 1080));
        assert_eq!(SystemState::of(&services).pip_aspect, Some(16.0_f32 / 9.0));
        services.set_aspect(tabbyfin_core::playback::Aspect::Standard);
        assert_eq!(SystemState::of(&services).pip_aspect, Some(4.0_f32 / 3.0));
    }
}
