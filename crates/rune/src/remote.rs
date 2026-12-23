//!
//! This is a headless remote-command harness, not a production screen or websocket client.
//! Shells supply wire requests and current playback/volume inputs; core owns the projection to
//! semantic commands and shell actions. Rune owns polling and element construction, while Next,
//! Previous, Fullscreen, transport, and ignored requests remain observations rather than side
//! effects in this fixture.

use std::collections::VecDeque;
use std::time::Duration;

use jellyfin::{GeneralCommand, PlaystateRequest};
use rune::{AppSpec, Cx, El, Tx, col, text};
use tabbyfin_core::playback::{PlayCommand, SubtitleChoice};
use tabbyfin_core::remote::{GeneralPlan, PlaystatePlan, general_plan, playstate_plan};

/// Shell-owned inputs and the core plans observed by the headless tests.
pub struct State {
    pub position: Duration,
    pub seek_step: f64,
    pub allow_previous: bool,
    pub volume: f64,
    pub volume_max: f64,
    pub volume_step: f64,
    playstate_requests: VecDeque<PlaystateRequest>,
    general_requests: VecDeque<GeneralCommand>,
    playstate_plans: Vec<PlaystatePlan>,
    general_plans: Vec<GeneralPlan>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            position: Duration::from_secs(30),
            seek_step: 10.0,
            allow_previous: true,
            volume: 95.0,
            volume_max: 150.0,
            volume_step: 5.0,
            playstate_requests: VecDeque::new(),
            general_requests: VecDeque::new(),
            playstate_plans: Vec::new(),
            general_plans: Vec::new(),
        }
    }
}

impl State {
    /// Queues a wire playstate request at the shell edge.
    pub fn push_playstate(&mut self, request: PlaystateRequest) {
        self.playstate_requests.push_back(request);
    }

    /// Queues a wire general command at the shell edge.
    pub fn push_general(&mut self, command: GeneralCommand) {
        self.general_requests.push_back(command);
    }
}

fn command_label(command: &PlayCommand) -> String {
    match command {
        PlayCommand::TogglePause => "toggle-pause".to_owned(),
        PlayCommand::SetPaused(true) => "pause".to_owned(),
        PlayCommand::SetPaused(false) => "unpause".to_owned(),
        PlayCommand::SeekBy(seconds) => format!("seek-by-{seconds}"),
        PlayCommand::SeekTo(position) => format!("seek-to-{}ms", position.as_millis()),
        PlayCommand::SetSpeed(speed) => format!("speed-{speed}"),
        PlayCommand::SetVolume(volume) => format!("volume-{volume}"),
        PlayCommand::SetMuted(true) => "mute".to_owned(),
        PlayCommand::SetMuted(false) => "unmute".to_owned(),
        PlayCommand::ToggleMute => "toggle-mute".to_owned(),
        PlayCommand::Stop => "stop".to_owned(),
    }
}

fn playstate_label(plan: &PlaystatePlan) -> String {
    match plan {
        PlaystatePlan::Command(command) => format!("command-{}", command_label(command)),
        PlaystatePlan::Next => "next".to_owned(),
        PlaystatePlan::Previous => "previous".to_owned(),
        PlaystatePlan::Ignore => "ignore".to_owned(),
    }
}

fn general_label(plan: &GeneralPlan) -> String {
    match plan {
        GeneralPlan::Command(command) => format!("command-{}", command_label(command)),
        GeneralPlan::Audio(index) => format!("audio-{index}"),
        GeneralPlan::Subtitle(SubtitleChoice::Auto) => "subtitle-auto".to_owned(),
        GeneralPlan::Subtitle(SubtitleChoice::Off) => "subtitle-off".to_owned(),
        GeneralPlan::Subtitle(SubtitleChoice::Stream(index)) => format!("subtitle-stream-{index}"),
        GeneralPlan::Fullscreen => "fullscreen".to_owned(),
        GeneralPlan::Ignore => "ignore".to_owned(),
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for (index, plan) in state.playstate_plans.iter().enumerate() {
        let label = playstate_label(plan);
        page = page.child(text(label.clone()).key(format!("playstate-{index}-{label}")));
    }
    for (index, plan) in state.general_plans.iter().enumerate() {
        let label = general_label(plan);
        page = page.child(text(label.clone()).key(format!("general-{index}-{label}")));
    }
    page
}

/// Drains each shell queue through the same core policy used by the egui remote adapter.
fn poll(state: &mut State, _: f64, _: &mut Tx) -> bool {
    let mut changed = false;
    while let Some(request) = state.playstate_requests.pop_front() {
        let plan = playstate_plan(&request, state.position, state.seek_step, state.allow_previous);
        state.playstate_plans.push(plan);
        changed = true;
    }
    while let Some(command) = state.general_requests.pop_front() {
        let plan = general_plan(command, state.volume, state.volume_max, state.volume_step);
        state.general_plans.push(plan);
        changed = true;
    }
    changed
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        poll: Some(poll),
        ..AppSpec::new(
            "Tabbyfin Rune remote command harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::{PlaystateCommand, Ticks};
    use rune::{App, Env};

    use super::*;

    fn playstate(command: PlaystateCommand) -> PlaystateRequest {
        PlaystateRequest {
            command,
            seek_position_ticks: None,
        }
    }

    fn runtime() -> rune::Runtime<State> {
        let mut rt = App::new(spec()).headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn pump(rt: &mut rune::Runtime<State>) {
        rt.step_headless(0.0);
        rt.step_headless(0.0);
    }

    fn labels(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter_map(|key| {
                let rest = key.strip_prefix(prefix)?;
                let (_, label) = rest.split_once('-')?;
                Some(label.to_owned())
            })
            .collect()
    }

    #[test]
    fn playstate_requests_use_core_transport_and_shell_track_actions() {
        let mut rt = runtime();
        rt.state.push_playstate(playstate(PlaystateCommand::Pause));
        let mut seek = playstate(PlaystateCommand::Seek);
        seek.seek_position_ticks = Some(Ticks::from(Duration::from_millis(90_500)));
        rt.state.push_playstate(seek);
        rt.state.push_playstate(playstate(PlaystateCommand::NextTrack));
        pump(&mut rt);

        assert_eq!(
            rt.state.playstate_plans,
            [
                PlaystatePlan::Command(PlayCommand::SetPaused(true)),
                PlaystatePlan::Command(PlayCommand::SeekTo(Duration::from_millis(90_500))),
                PlaystatePlan::Next,
            ]
        );
        assert_eq!(
            labels(&rt, "playstate-"),
            ["command-pause", "command-seek-to-90500ms", "next"]
        );

        rt.state.position = Duration::from_secs(5);
        rt.state.allow_previous = false;
        rt.state.push_playstate(playstate(PlaystateCommand::PreviousTrack));
        pump(&mut rt);
        assert_eq!(
            rt.state.playstate_plans.last(),
            Some(&PlaystatePlan::Command(PlayCommand::SeekTo(Duration::ZERO)))
        );

        rt.state.allow_previous = true;
        rt.state.push_playstate(playstate(PlaystateCommand::PreviousTrack));
        pump(&mut rt);
        assert_eq!(rt.state.playstate_plans.last(), Some(&PlaystatePlan::Previous));

        rt.state.position = Duration::from_millis(5_001);
        rt.state.push_playstate(playstate(PlaystateCommand::PreviousTrack));
        pump(&mut rt);
        assert_eq!(
            rt.state.playstate_plans.last(),
            Some(&PlaystatePlan::Command(PlayCommand::SeekTo(Duration::ZERO)))
        );
    }

    #[test]
    fn general_requests_keep_core_volume_track_and_window_policy() {
        let mut rt = runtime();
        rt.state.push_general(GeneralCommand::VolumeUp);
        rt.state.push_general(GeneralCommand::SetVolume(125));
        rt.state.push_general(GeneralCommand::SetAudioStreamIndex(3));
        rt.state.push_general(GeneralCommand::SetSubtitleStreamIndex(-2));
        rt.state.push_general(GeneralCommand::ToggleFullscreen);
        pump(&mut rt);

        assert_eq!(
            rt.state.general_plans,
            [
                GeneralPlan::Command(PlayCommand::SetVolume(100.0)),
                GeneralPlan::Command(PlayCommand::SetVolume(100.0)),
                GeneralPlan::Audio(3),
                GeneralPlan::Subtitle(SubtitleChoice::Off),
                GeneralPlan::Fullscreen,
            ]
        );
        assert_eq!(
            labels(&rt, "general-"),
            [
                "command-volume-100",
                "command-volume-100",
                "audio-3",
                "subtitle-off",
                "fullscreen",
            ]
        );

        rt.state.volume = 100.0;
        rt.state.push_general(GeneralCommand::VolumeUp);
        pump(&mut rt);
        assert_eq!(
            rt.state.general_plans.last(),
            Some(&GeneralPlan::Command(PlayCommand::SetVolume(105.0)))
        );
    }

    #[test]
    fn unsupported_requests_are_ignored_and_polled_only_once() {
        let mut rt = runtime();
        rt.state.push_playstate(playstate(PlaystateCommand::Seek));
        rt.state.push_playstate(playstate(PlaystateCommand::Other));
        rt.state.push_general(GeneralCommand::SetShuffleQueue(true));
        rt.state.push_general(GeneralCommand::DisplayMessage {
            header: None,
            text: "hello".to_owned(),
        });
        pump(&mut rt);

        assert_eq!(rt.state.playstate_plans, [PlaystatePlan::Ignore, PlaystatePlan::Ignore]);
        assert_eq!(rt.state.general_plans, [GeneralPlan::Ignore, GeneralPlan::Ignore]);
        assert_eq!(labels(&rt, "playstate-"), ["ignore", "ignore"]);
        assert_eq!(labels(&rt, "general-"), ["ignore", "ignore"]);

        pump(&mut rt);
        assert_eq!(rt.state.playstate_plans.len(), 2);
        assert_eq!(rt.state.general_plans.len(), 2);
        assert_eq!(labels(&rt, "playstate-"), ["ignore", "ignore"]);
        assert_eq!(labels(&rt, "general-"), ["ignore", "ignore"]);
    }
}
