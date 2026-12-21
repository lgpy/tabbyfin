//! Remote-control play, playstate, and general-command policy shared by playback shells.
//!
//! Websocket handling, item fetches, queue mutation, and playback stay at the shell edge.

use std::time::Duration;

use jellyfin::models::BaseItemDto;
use jellyfin::{GeneralCommand, PlayCommand as WirePlayCommand, PlayRequest, PlaystateCommand, PlaystateRequest};

use crate::playback::{PlayCommand, PlayOptions, SubtitleChoice, step_volume};

/// How a play request places its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Now,
    Shuffled,
    Next,
    Last,
}

/// A supported remote play request, projected into the shell's semantic starting point.
#[derive(Debug, Clone)]
pub struct PlayPlan {
    pub placement: Placement,
    /// The requested item IDs after `start_index`, in their original order.
    pub ids: Vec<String>,
    pub options: PlayOptions,
}

/// The fetched items in the requested order (the server returns them in its own), leaving
/// out ids it didn't return.
pub fn in_order(ids: &[String], items: Vec<BaseItemDto>) -> Vec<BaseItemDto> {
    let mut items: Vec<Option<BaseItemDto>> = items.into_iter().map(Some).collect();
    ids.iter()
        .filter_map(|id| {
            items
                .iter_mut()
                .find(|item| item.as_ref().is_some_and(|i| &i.id == id))?
                .take()
        })
        .collect()
}

/// How a `Play` request places its items; `None` for the commands that aren't for this app
/// (instant mixes are for music).
pub fn placement(command: WirePlayCommand) -> Option<Placement> {
    match command {
        WirePlayCommand::PlayNow => Some(Placement::Now),
        WirePlayCommand::PlayShuffle => Some(Placement::Shuffled),
        WirePlayCommand::PlayNext => Some(Placement::Next),
        WirePlayCommand::PlayLast => Some(Placement::Last),
        WirePlayCommand::PlayInstantMix | WirePlayCommand::Other => None,
    }
}

/// Projects a wire play request into its placement, remaining item IDs, and semantic options.
/// Unsupported commands and requests with no items left after `start_index` return `None`.
pub fn play_plan(request: PlayRequest) -> Option<PlayPlan> {
    let placement = placement(request.play_command)?;
    let mut ids = request.item_ids;
    ids.drain(..request.start_index.unwrap_or(0).min(ids.len()));
    if ids.is_empty() {
        return None;
    }
    let options = PlayOptions {
        start: request.start_position_ticks.map(Duration::from),
        media_source_id: request.media_source_id,
        audio_stream_index: request.audio_stream_index,
        subtitle: match request.subtitle_stream_index {
            Some(-1) => SubtitleChoice::Off,
            Some(index) => SubtitleChoice::Stream(index),
            None => SubtitleChoice::Auto,
        },
        ..Default::default()
    };
    Some(PlayPlan {
        placement,
        ids,
        options,
    })
}

/// At or below this position, PreviousTrack may invoke the shell's previous action; above it,
/// the request seeks to the current item's start.
const RESTART_WITHIN: Duration = Duration::from_secs(5);

/// What a shell should do with a remote `Playstate` request.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaystatePlan {
    /// Apply this semantic transport command through the shell's normal control path.
    Command(PlayCommand),
    /// Run the shell's next-item action, which owns queue and group state.
    Next,
    /// Run the shell's previous-item action, which owns queue and group state.
    Previous,
    /// Ignore an unsupported command or a Seek without a position.
    Ignore,
}

/// Projects a wire playstate request into a semantic command or a shell-owned track action.
/// `position` is a `Duration` and `seek_step` is seconds. `allow_previous` says whether
/// PreviousTrack may invoke the shell's previous action near the start. That action keeps its own
/// availability checks, so a shell with unfenced previous behavior can allow it unconditionally.
pub fn playstate_plan(
    request: &PlaystateRequest,
    position: Duration,
    seek_step: f64,
    allow_previous: bool,
) -> PlaystatePlan {
    let command = match request.command {
        PlaystateCommand::Stop => PlayCommand::Stop,
        PlaystateCommand::Pause => PlayCommand::SetPaused(true),
        PlaystateCommand::Unpause => PlayCommand::SetPaused(false),
        PlaystateCommand::PlayPause => PlayCommand::TogglePause,
        PlaystateCommand::Seek => {
            let Some(position) = request.seek_position_ticks else {
                return PlaystatePlan::Ignore;
            };
            PlayCommand::SeekTo(position.into())
        }
        PlaystateCommand::Rewind => PlayCommand::SeekBy(-seek_step),
        PlaystateCommand::FastForward => PlayCommand::SeekBy(seek_step),
        PlaystateCommand::NextTrack => return PlaystatePlan::Next,
        PlaystateCommand::PreviousTrack if position <= RESTART_WITHIN && allow_previous => {
            return PlaystatePlan::Previous;
        }
        PlaystateCommand::PreviousTrack => PlayCommand::SeekTo(Duration::ZERO),
        PlaystateCommand::Other => return PlaystatePlan::Ignore,
    };
    PlaystatePlan::Command(command)
}

/// What a shell should do with a remote `GeneralCommand` that acts on current playback.
#[derive(Debug, Clone, PartialEq)]
pub enum GeneralPlan {
    /// Apply this semantic transport command through the shell's normal control path.
    Command(PlayCommand),
    /// Change the audio stream through the shell's track selector.
    Audio(i32),
    /// Change the subtitle through the shell's track selector.
    Subtitle(SubtitleChoice),
    /// Ask the shell to toggle its own window's fullscreen state.
    Fullscreen,
    /// Ignore a command the shell handles elsewhere or does not support.
    Ignore,
}

/// Projects the playback-acting subset of a general command. `volume`, `volume_max`, and `step`
/// are percentages; the shell supplies the current volume and its configured ceiling (100 for a
/// cast). Messages and queue modes stay shell-owned and return [`GeneralPlan::Ignore`].
pub fn general_plan(command: GeneralCommand, volume: f64, volume_max: f64, step: f64) -> GeneralPlan {
    match command {
        GeneralCommand::VolumeUp => GeneralPlan::Command(PlayCommand::SetVolume(step_volume(volume, step, volume_max))),
        GeneralCommand::VolumeDown => {
            GeneralPlan::Command(PlayCommand::SetVolume(step_volume(volume, -step, volume_max)))
        }
        GeneralCommand::SetVolume(volume) => {
            GeneralPlan::Command(PlayCommand::SetVolume(f64::from(volume).clamp(0., 100.)))
        }
        GeneralCommand::Mute => GeneralPlan::Command(PlayCommand::SetMuted(true)),
        GeneralCommand::Unmute => GeneralPlan::Command(PlayCommand::SetMuted(false)),
        GeneralCommand::ToggleMute => GeneralPlan::Command(PlayCommand::ToggleMute),
        GeneralCommand::SetAudioStreamIndex(index) => GeneralPlan::Audio(index),
        GeneralCommand::SetSubtitleStreamIndex(index) => GeneralPlan::Subtitle(if index < 0 {
            SubtitleChoice::Off
        } else {
            SubtitleChoice::Stream(index)
        }),
        GeneralCommand::ToggleFullscreen => GeneralPlan::Fullscreen,
        GeneralCommand::DisplayMessage { .. }
        | GeneralCommand::SetRepeatMode(_)
        | GeneralCommand::SetShuffleQueue(_)
        | GeneralCommand::Other(_) => GeneralPlan::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::models::BaseItemDto;
    use jellyfin::{GeneralCommand, PlayCommand, PlayRequest, PlaystateCommand, PlaystateRequest, Ticks};

    use super::{GeneralPlan, Placement, PlaystatePlan, general_plan, in_order, placement, play_plan, playstate_plan};
    use crate::playback::{PlayCommand as SemanticPlayCommand, SubtitleChoice};

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id })).expect("item")
    }

    fn request(command: PlayCommand) -> PlayRequest {
        PlayRequest {
            item_ids: vec!["a".to_owned()],
            play_command: command,
            start_position_ticks: None,
            start_index: None,
            media_source_id: None,
            audio_stream_index: None,
            subtitle_stream_index: None,
        }
    }

    fn playstate(command: PlaystateCommand) -> PlaystateRequest {
        PlaystateRequest {
            command,
            seek_position_ticks: None,
        }
    }

    #[test]
    fn items_keep_the_requested_order() {
        let ids = ["c", "a", "b", "gone"].map(String::from);
        let items = in_order(&ids, vec![item("a"), item("b"), item("c")]);
        let order: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(order, ["c", "a", "b"]);
    }

    #[test]
    fn play_commands_place_their_items() {
        assert_eq!(placement(PlayCommand::PlayNow), Some(Placement::Now));
        assert_eq!(placement(PlayCommand::PlayShuffle), Some(Placement::Shuffled));
        assert_eq!(placement(PlayCommand::PlayNext), Some(Placement::Next));
        assert_eq!(placement(PlayCommand::PlayLast), Some(Placement::Last));
        // Instant mixes are for music, and unknown commands aren't ours to act on.
        assert_eq!(placement(PlayCommand::PlayInstantMix), None);
        assert_eq!(placement(PlayCommand::Other), None);
    }

    #[test]
    fn play_plan_skips_the_start_index_and_projects_options() {
        let mut request = request(PlayCommand::PlayNext);
        request.item_ids = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        request.start_index = Some(1);
        request.start_position_ticks = Some(Ticks::from(Duration::from_secs(120)));
        request.media_source_id = Some("source".to_owned());
        request.audio_stream_index = Some(2);
        request.subtitle_stream_index = Some(-1);

        let plan = play_plan(request).expect("a supported request with items");
        assert_eq!(plan.placement, Placement::Next);
        assert_eq!(plan.ids, vec!["b".to_owned(), "c".to_owned()]);
        assert_eq!(plan.options.start, Some(Duration::from_secs(120)));
        assert_eq!(plan.options.media_source_id.as_deref(), Some("source"));
        assert_eq!(plan.options.audio_stream_index, Some(2));
        assert_eq!(plan.options.subtitle, SubtitleChoice::Off);
    }

    #[test]
    fn play_plan_rejects_unsupported_and_empty_requests() {
        assert!(play_plan(request(PlayCommand::PlayInstantMix)).is_none());
        assert!(play_plan(request(PlayCommand::Other)).is_none());

        let mut empty = request(PlayCommand::PlayNow);
        empty.item_ids.clear();
        assert!(play_plan(empty).is_none());

        let mut past_the_end = request(PlayCommand::PlayNow);
        past_the_end.start_index = Some(2);
        assert!(play_plan(past_the_end).is_none());
    }

    #[test]
    fn play_plan_preserves_remote_subtitle_index_semantics() {
        // A Play request turns only -1 off; other indexes are carried unchanged.
        for (index, expected) in [
            (None, SubtitleChoice::Auto),
            (Some(-1), SubtitleChoice::Off),
            (Some(4), SubtitleChoice::Stream(4)),
            (Some(-2), SubtitleChoice::Stream(-2)),
        ] {
            let mut request = request(PlayCommand::PlayNow);
            request.subtitle_stream_index = index;
            let plan = play_plan(request).expect("the request has an item");
            assert_eq!(plan.options.subtitle, expected, "{index:?}");
        }
    }

    #[test]
    fn playstate_transport_maps_to_semantic_commands() {
        let position = Duration::from_secs(30);
        for (command, expected) in [
            (PlaystateCommand::Stop, SemanticPlayCommand::Stop),
            (PlaystateCommand::Pause, SemanticPlayCommand::SetPaused(true)),
            (PlaystateCommand::Unpause, SemanticPlayCommand::SetPaused(false)),
            (PlaystateCommand::PlayPause, SemanticPlayCommand::TogglePause),
            (PlaystateCommand::Rewind, SemanticPlayCommand::SeekBy(-10.)),
            (PlaystateCommand::FastForward, SemanticPlayCommand::SeekBy(10.)),
        ] {
            assert_eq!(
                playstate_plan(&playstate(command), position, 10., false),
                PlaystatePlan::Command(expected)
            );
        }

        let mut seek = playstate(PlaystateCommand::Seek);
        seek.seek_position_ticks = Some(Ticks::from(Duration::from_millis(90_500)));
        assert_eq!(
            playstate_plan(&seek, position, 10., false),
            PlaystatePlan::Command(SemanticPlayCommand::SeekTo(Duration::from_millis(90_500)))
        );
        assert_eq!(
            playstate_plan(&playstate(PlaystateCommand::Seek), position, 10., false),
            PlaystatePlan::Ignore
        );
        assert_eq!(
            playstate_plan(&playstate(PlaystateCommand::Other), position, 10., false),
            PlaystatePlan::Ignore
        );
    }

    #[test]
    fn playstate_track_actions_keep_shell_queue_decisions() {
        let previous = playstate(PlaystateCommand::PreviousTrack);
        assert_eq!(
            playstate_plan(&previous, Duration::from_secs(5), 10., true),
            PlaystatePlan::Previous
        );
        assert_eq!(
            playstate_plan(&previous, Duration::from_secs(5), 10., false),
            PlaystatePlan::Command(SemanticPlayCommand::SeekTo(Duration::ZERO))
        );
        assert_eq!(
            playstate_plan(&previous, Duration::from_millis(5_001), 10., true),
            PlaystatePlan::Command(SemanticPlayCommand::SeekTo(Duration::ZERO))
        );
        assert_eq!(
            playstate_plan(&playstate(PlaystateCommand::NextTrack), Duration::ZERO, 10., false),
            PlaystatePlan::Next
        );
    }

    #[test]
    fn general_volume_commands_use_the_shell_ceiling() {
        for (command, volume, max, expected) in [
            (GeneralCommand::VolumeUp, 100., 100., 100.),
            (GeneralCommand::VolumeUp, 95., 100., 100.),
            (GeneralCommand::VolumeDown, 0., 100., 0.),
            (GeneralCommand::VolumeUp, 100., 150., 105.),
            (GeneralCommand::VolumeUp, 98., 150., 100.),
        ] {
            assert_eq!(
                general_plan(command, volume, max, 5.),
                GeneralPlan::Command(SemanticPlayCommand::SetVolume(expected))
            );
        }
        assert_eq!(
            general_plan(GeneralCommand::SetVolume(125), 50., 150., 5.),
            GeneralPlan::Command(SemanticPlayCommand::SetVolume(100.))
        );
        assert_eq!(
            general_plan(GeneralCommand::SetVolume(-3), 50., 150., 5.),
            GeneralPlan::Command(SemanticPlayCommand::SetVolume(0.))
        );
    }

    #[test]
    fn general_commands_keep_shell_actions_and_mute_semantics() {
        assert_eq!(
            general_plan(GeneralCommand::Mute, 50., 100., 5.),
            GeneralPlan::Command(SemanticPlayCommand::SetMuted(true))
        );
        assert_eq!(
            general_plan(GeneralCommand::Unmute, 50., 100., 5.),
            GeneralPlan::Command(SemanticPlayCommand::SetMuted(false))
        );
        assert_eq!(
            general_plan(GeneralCommand::ToggleMute, 50., 100., 5.),
            GeneralPlan::Command(SemanticPlayCommand::ToggleMute)
        );
        assert_eq!(
            general_plan(GeneralCommand::SetAudioStreamIndex(3), 50., 100., 5.),
            GeneralPlan::Audio(3)
        );
        for (index, expected) in [
            (-1, SubtitleChoice::Off),
            (-2, SubtitleChoice::Off),
            (4, SubtitleChoice::Stream(4)),
        ] {
            assert_eq!(
                general_plan(GeneralCommand::SetSubtitleStreamIndex(index), 50., 100., 5.),
                GeneralPlan::Subtitle(expected)
            );
        }
        assert_eq!(
            general_plan(GeneralCommand::ToggleFullscreen, 50., 100., 5.),
            GeneralPlan::Fullscreen
        );
        assert_eq!(
            general_plan(
                GeneralCommand::DisplayMessage {
                    header: None,
                    text: "hello".to_owned(),
                },
                50.,
                100.,
                5.,
            ),
            GeneralPlan::Ignore
        );
        assert_eq!(
            general_plan(GeneralCommand::SetShuffleQueue(true), 50., 100., 5.),
            GeneralPlan::Ignore
        );
        assert_eq!(
            general_plan(GeneralCommand::Other("unknown".to_owned()), 50., 100., 5.),
            GeneralPlan::Ignore
        );
    }
}
