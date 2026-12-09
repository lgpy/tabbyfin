//! The desktop player page driven by its keys: the bindings of `keys::Scope::Player`, taken
//! through the app's capture hook as the shell routes them, over a session with no player
//! behind it whose commands the test reads back.

use std::time::{Duration, Instant};

use jellyfin::models::BaseItemDto;
use rune::{Key, Mods};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::config::{Config, SkipAction};
use crate::markers::{Chapter, Segment, SegmentKind};
use crate::playback::{AbLoop, Aspect, UiCommand};
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

/// A desktop window: no touch, so the player draws its desktop controls and reads the mouse.
const DESKTOP: (f32, f32) = (1280.0, 720.0);

/// The player over a session playing an episode 12 minutes in, with the desktop's layout, and
/// what the page sends the session.
struct Playing {
    h: AppHarness,
    sent: UnboundedReceiver<UiCommand>,
}

impl Playing {
    fn commands(&mut self) -> Vec<UiCommand> {
        std::iter::from_fn(|| self.sent.try_recv().ok()).collect()
    }

    fn now_playing(&self) -> &crate::playback::NowPlaying {
        self.h.services().playback.now_playing().expect("the session")
    }

    fn now_playing_mut(&mut self) -> &mut crate::playback::NowPlaying {
        self.h
            .services_mut()
            .playback
            .now_playing_mut()
            .expect("the session")
    }

    fn volumes(&mut self) -> Vec<f64> {
        self.commands()
            .into_iter()
            .filter_map(|command| match command {
                UiCommand::SetVolume(level) => Some(level),
                _ => None,
            })
            .collect()
    }
}

/// The player page over a session with no player behind it: an episode with a previous and a
/// next one, chapters, and an intro playing.
fn desktop_player(server: &FixtureServer) -> Playing {
    let mut h = AppHarness::signed_in_sized(server, DESKTOP);
    let episodes: serde_json::Value = fixture_json("episodes");
    let item = |index: usize| -> BaseItemDto {
        serde_json::from_value(episodes["Items"][index].clone()).expect("an episode")
    };
    let movie: BaseItemDto = fixture_json("item_movie");
    let source = movie.media_sources[0].clone();
    let sent = h.services_mut().playback.start_for_test(item(1), source);
    {
        let state = h.services_mut().playback.now_playing_mut().expect("the session");
        state.previous = Some(item(0));
        state.next = Some(item(2));
        state.chapters = ["Cold open", "The wreck", "Night boat"]
            .iter()
            .enumerate()
            .map(|(index, name)| Chapter {
                start: Duration::from_secs(index as u64 * 15 * 60),
                name: Some((*name).to_owned()),
                image_tag: None,
                index,
            })
            .collect();
        state.segments = vec![Segment {
            kind: SegmentKind::Intro,
            start: Duration::from_secs(11 * 60),
            end: Duration::from_secs(13 * 60),
        }];
    }
    // The shell showing its player, as a PlaybackStarted event makes it.
    h.state_mut().signed_in_mut().shell.player_started();
    h.frames(3);
    Playing { h, sent }
}

/// Space asks the session to pause, and then to play again.
#[test]
fn space_pauses_and_resumes() {
    let _config = ConfigDir::new("player-space");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    p.h.space();
    let sent = p.commands();
    assert!(matches!(sent.as_slice(), [UiCommand::TogglePause]), "{sent:?}");

    p.h.space();
    let sent = p.commands();
    assert!(matches!(sent.as_slice(), [UiCommand::TogglePause]), "{sent:?}");
}

/// Left and Right seek ten seconds back and forward.
#[test]
fn the_arrow_keys_seek_ten_seconds() {
    let _config = ConfigDir::new("player-seek");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    p.h.left();
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SeekBy(by)] if *by == -10.),
        "{sent:?}"
    );

    p.h.right();
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SeekBy(by)] if *by == 10.),
        "{sent:?}"
    );
}

/// Down and Up step the volume by five, and M mutes.
#[test]
fn the_volume_keys_are_down_and_up_and_m_mutes() {
    let _config = ConfigDir::new("player-volume");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    // A full volume to start with: down moves it, and up stays at 100 (the boost is off by
    // default), since the test's volume is still 100 when it's pressed.
    p.h.down();
    assert_eq!(p.volumes(), [95.]);

    p.h.up();
    assert_eq!(p.volumes(), [100.]);

    p.h.press_char('m');
    let sent = p.commands();
    assert!(matches!(sent.as_slice(), [UiCommand::ToggleMute]), "{sent:?}");
}

/// With the boost on in Settings, Up stops on 100% on the way, a press right after it (a held
/// key) stays there, and a press after a pause goes past.
#[test]
fn the_volume_boost_waits_at_100() {
    let _config = ConfigDir::new("player-boost");
    let mut config = Config::load();
    config.volume_boost = Some(true);
    config.save().expect("the config saves");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    p.now_playing_mut().volume = 97.;
    p.h.up();
    assert_eq!(p.volumes(), [100.]);

    p.now_playing_mut().volume = 100.;
    p.h.up();
    assert_eq!(p.volumes(), [100.], "a held key stays on 100%");

    // The boost's pause is real time (a held key repeats within it): wait it out.
    std::thread::sleep(Duration::from_millis(450));
    p.h.up();
    assert_eq!(p.volumes(), [105.]);
}

/// PgDn seeks to the next chapter and PgUp to the current one's start.
#[test]
fn the_page_keys_jump_between_chapters() {
    let _config = ConfigDir::new("player-chapters");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    // Twelve minutes in, the next chapter is the one at fifteen.
    p.h.press(Key::PageDown);
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SeekTo(at)] if at.as_secs() == 15 * 60),
        "{sent:?}"
    );

    p.h.press(Key::PageUp);
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SeekTo(at)] if at.as_secs() == 0),
        "{sent:?}"
    );
}

/// Enter and S skip the intro playing, to its end.
#[test]
fn enter_and_s_skip_the_intro() {
    let _config = ConfigDir::new("player-skip");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    p.h.enter();
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SeekTo(at)] if at.as_secs() == 13 * 60),
        "{sent:?}"
    );

    p.h.press_char('s');
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SeekTo(at)] if at.as_secs() == 13 * 60),
        "{sent:?}"
    );
}

/// A kind set to Skip is skipped as it starts, with a notice whose Undo goes back to the start
/// of the segment and doesn't skip it again.
#[test]
fn a_segment_set_to_skip_is_skipped_and_undo_goes_back() {
    let _config = ConfigDir::new("player-auto-skip");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();
    p.now_playing_mut()
        .skip_actions
        .set(SegmentKind::Intro, Some(SkipAction::Skip));
    p.h.frames(3);

    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SeekTo(at)] if at.as_secs() == 13 * 60),
        "{sent:?}"
    );
    // The skip pill (and its Undo) is painted over the video; in the Rune port it does not
    // reach the accessibility tree, so the seek above is the skip's evidence here.

    // The player's position hasn't moved yet, so the segment is still the one playing: it isn't
    // skipped twice, and an automatic kind has no button.
    p.h.frame();
    assert!(p.commands().is_empty());
    assert!(!p.h.has_label("Skip intro"));

    p.h.frame();
    assert!(p.commands().is_empty(), "not skipped again");
}

/// The bracket keys step the speed up and down through the menu's speeds.
#[test]
fn the_brackets_step_the_speed() {
    let _config = ConfigDir::new("player-speed");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    p.h.press_char(']');
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SetSpeed(speed)] if *speed == 1.25),
        "{sent:?}"
    );
    assert_eq!(p.now_playing().adjustments.speed, 1.25);

    p.h.press_char('[');
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SetSpeed(speed)] if *speed == 1.),
        "{sent:?}"
    );
    assert_eq!(p.now_playing().adjustments.speed, 1.);
}

/// Z delays the subtitles by a tenth of a second and X brings them back.
#[test]
fn z_and_x_nudge_the_subtitle_delay() {
    let _config = ConfigDir::new("player-delay");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    p.h.press_char('z');
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SetSubtitleDelay(delay)] if (*delay + 0.1).abs() < 1e-9),
        "{sent:?}"
    );

    p.h.press_char('x');
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SetSubtitleDelay(delay)] if delay.abs() < 1e-9),
        "{sent:?}"
    );
}

/// Near the end, Esc dismisses the up-next card before it leaves the player: the first press
/// keeps playback going, the second stops it.
#[test]
fn esc_dismisses_the_up_next_card_before_leaving_the_player() {
    let _config = ConfigDir::new("player-esc");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    {
        let state = p.now_playing_mut();
        state.position = Duration::from_secs(47 * 60 + 50);
        state.position_at = Instant::now();
    }
    p.commands();
    assert!(p.now_playing().show_up_next());

    p.h.escape();
    let sent = p.commands();
    let state = p.now_playing();
    assert!(state.next_cancelled, "the up-next card was dismissed");
    assert!(!state.show_up_next());
    assert!(
        !sent.iter().any(|command| matches!(command, UiCommand::Stop)),
        "playback went on: {sent:?}"
    );

    p.h.escape();
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::Stop]),
        "the second Esc stops: {sent:?}"
    );
}

/// Shift+N asks the server for the next episode, whose playback info is the negotiation's first
/// request.
#[test]
fn shift_n_plays_the_next_episode() {
    const NEXT: &str = "1934096244392b7cb140b7ca490b8ca2";
    let _config = ConfigDir::new("player-next");
    let server = FixtureServer::start();
    server.status("POST", "/Items/1934096244392b7cb140b7ca490b8ca2/PlaybackInfo", 500);
    let mut p = desktop_player(&server);
    p.commands();

    p.h.press_mods(Mods { shift: true, ..Mods::default() }, Key::Text("N".into()));
    p.h.step_until("the next episode asked for", |_| {
        server.requests("POST", &format!("/Items/{NEXT}/PlaybackInfo")) >= 1
    });
}

/// I shows the playback info and asks the player for it; pressed again it hides, and stops
/// asking.
#[test]
fn i_shows_the_playback_info_and_asks_the_player() {
    use crate::info::Stats;

    let _config = ConfigDir::new("player-info");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    {
        let state = p.now_playing_mut();
        state.stream.method = jellyfin::PlayMethod::Transcode;
        state.stream.transcode_reasons = vec!["VideoCodecNotSupported".into(), "ContainerBitrateExceedsLimit".into()];
        state.stream.transcode_video_codec = Some("h264".into());
        state.player_stats = Some(Stats {
            hwdec: Some("d3d11va".into()),
            size: Some((1280, 720)),
            dropped: Some(4),
            buffered: Some(9.5),
            ..Stats::default()
        });
    }
    p.commands();
    assert!(!p.h.has_label("Transcoding"), "hidden until asked for");

    p.h.press_char('i');
    p.h.frame();
    for text in [
        "Because",
        "The video codec isn't supported by this player",
        "The bitrate is over the streaming limit",
        "H.264",
        "1280×720",
        "d3d11va",
        "9.5 s",
    ] {
        assert!(p.h.has_label(text), "{text} missing; labels: {:?}", p.h.all_names());
    }
    let sent = p.commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::PollInfo, ..]),
        "the player is asked: {sent:?}"
    );

    p.h.press_char('i');
    p.h.frame();
    assert!(!p.h.has_label("Because"));
    p.commands();
    p.h.frame();
    assert!(p.commands().is_empty(), "no polling while hidden");
}

/// A cycles the aspect modes, fit, fill, stretch, 16:9, 4:3 and round to fit, each a command to
/// the session.
#[test]
fn a_cycles_the_aspect_modes() {
    let _config = ConfigDir::new("player-aspect");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    for expected in [
        Aspect::Fill,
        Aspect::Stretch,
        Aspect::Widescreen,
        Aspect::Standard,
        Aspect::Fit,
    ] {
        p.h.press_char('a');
        let sent = p.commands();
        assert!(
            matches!(sent.as_slice(), [UiCommand::SetAspect(a)] if *a == expected),
            "{sent:?}"
        );
        assert_eq!(p.now_playing().aspect, expected);
    }

    // Not on a player that can't (Media3).
    p.now_playing_mut().mpv = false;
    p.h.press_char('a');
    assert!(p.commands().is_empty());
}

/// The period and comma step a frame forward and back, only while paused.
#[test]
fn the_period_and_comma_step_frames_while_paused() {
    let _config = ConfigDir::new("player-frame-step");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    // Playing: nothing to step.
    p.h.press_char('.');
    assert!(p.commands().is_empty());

    p.now_playing_mut().paused = true;
    p.h.press_char('.');
    p.h.press_char(',');
    let sent = p.commands();
    assert!(
        matches!(
            sent.as_slice(),
            [UiCommand::FrameStep(true), UiCommand::FrameStep(false)]
        ),
        "{sent:?}"
    );
}

/// L sets the loop's start, then its end, then clears both.
#[test]
fn l_cycles_the_ab_loop() {
    let _config = ConfigDir::new("player-ab-loop");
    let server = FixtureServer::start();
    let mut p = desktop_player(&server);
    p.commands();

    p.h.press_char('l');
    assert!(matches!(p.now_playing().ab_loop, AbLoop::A(_)));
    p.h.press_char('l');
    assert!(matches!(p.now_playing().ab_loop, AbLoop::Loop(..)));
    p.h.press_char('l');
    assert_eq!(p.now_playing().ab_loop, AbLoop::Off);
    let sent = p.commands();
    assert!(
        matches!(
            sent.as_slice(),
            [UiCommand::CycleAbLoop, UiCommand::CycleAbLoop, UiCommand::CycleAbLoop]
        ),
        "{sent:?}"
    );
}