//! Remote control from other clients: the web dashboard or a phone app plays items here,
//! pauses, seeks, changes the volume or tracks, or shows a message. `live.rs` hands over the
//! commands from the session websocket.
//!
//! Transport controls go through [`Services::control`], so in a SyncPlay group they become group
//! requests like the player's own buttons; playing items goes through the playback service,
//! which hands them to the group's queue there.
//!
//! [`Remote`] is the part that needs nothing else: a `Play`'s items on their way from the server
//! (it sends ids only). The handlers are on [`Services`], below, since they drive playback.

use std::collections::VecDeque;
use std::time::Duration;

use jellyfin::models::BaseItemDto;
use jellyfin::{Client, GeneralCommand, ItemsQuery, PlayCommand, PlayRequest, PlaystateCommand, PlaystateRequest};

use crate::playback::{PlayOptions, SubtitleChoice, UiCommand, step_volume};
use crate::services::{AppEvent, Services};
use crate::task::Task;
use crate::toasts::Toast;
use crate::views::item::shuffle;
use crate::views::player::VOLUME_STEP;

/// A remote "previous" goes back to the start of the item unless it's this close to it.
const RESTART_WITHIN: Duration = Duration::from_secs(5);

/// How a play request places its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    Now,
    Shuffled,
    Next,
    Last,
}

/// What a play request asks for, with the items it names once they arrive.
struct Placing {
    placement: Placement,
    /// The request's ids, in its order, for [`in_order`].
    ids: Vec<String>,
    options: PlayOptions,
    items: Task<jellyfin::Result<Vec<BaseItemDto>>>,
}

/// Remote control's own part: the play requests waiting for their items, oldest first.
pub struct Remote {
    ctx: egui::Context,
    client: Client,
    /// Play requests whose items are arriving, in the order they were made. They're placed one
    /// at a time, oldest first, so a play next sent right after a play now still adds to the
    /// new session's queue, however the two fetches race.
    placing: VecDeque<Placing>,
}

impl Remote {
    pub fn new(client: Client, ctx: &egui::Context) -> Self {
        Self {
            ctx: ctx.clone(),
            client,
            placing: VecDeque::new(),
        }
    }

    /// The oldest play request whose items have arrived; later ones wait behind it.
    fn next_finished(&mut self) -> Option<(Placing, jellyfin::Result<Vec<BaseItemDto>>)> {
        let result = self.placing.front_mut()?.items.poll()?;
        Some((self.placing.pop_front()?, result))
    }

    /// Drops every play request still on its way, cancelling its fetch. Playback here changed
    /// hands (a local play or stop, or a remote stop): a request made before that would place
    /// stale items over the newer action.
    pub(crate) fn cancel_pending(&mut self) {
        self.placing.clear();
    }
}

/// The fetched items in the requested order (the server returns them in its own), leaving
/// out ids it didn't return.
fn in_order(ids: &[String], items: Vec<BaseItemDto>) -> Vec<BaseItemDto> {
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
fn placement(command: PlayCommand) -> Option<Placement> {
    match command {
        PlayCommand::PlayNow => Some(Placement::Now),
        PlayCommand::PlayShuffle => Some(Placement::Shuffled),
        PlayCommand::PlayNext => Some(Placement::Next),
        PlayCommand::PlayLast => Some(Placement::Last),
        PlayCommand::PlayInstantMix | PlayCommand::Other => None,
    }
}

impl Services {
    /// A `Play` from another client: play or queue the items it names. The server sends ids
    /// only, so the items are fetched first; [`Services::tick_remote`] places them when they
    /// arrive.
    pub fn on_remote_play(&mut self, request: PlayRequest) {
        tracing::info!(?request, "remote play");
        let Some(placement) = placement(request.play_command) else {
            return;
        };
        let mut ids = request.item_ids;
        ids.drain(..request.start_index.unwrap_or(0).min(ids.len()));
        if ids.is_empty() {
            return;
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
        // A play now (or shuffle) replaces whatever plays, so any request still on its way is
        // for playback it replaces: drop it rather than let its fetch land after this one.
        if matches!(placement, Placement::Now | Placement::Shuffled) {
            self.remote.cancel_pending();
        }
        let client = self.remote.client.clone();
        let query = ItemsQuery {
            ids: ids.clone(),
            ..Default::default()
        };
        let items = Task::spawn(&self.remote.ctx, async move {
            client.items(&query).await.map(|result| result.items)
        });
        self.remote.placing.push_back(Placing {
            placement,
            ids,
            options,
            items,
        });
    }

    /// Places the play requests whose items have arrived, one at a time in the order they were
    /// made, from [`Services::tick`]. Their fetches all run at once: one still in flight only
    /// keeps its own turn (the client's request timeout bounds it), and requests behind it wait
    /// so a play next still lands in the queue its play now made.
    pub(crate) fn tick_remote(&mut self) {
        while let Some((placing, result)) = self.remote.next_finished() {
            let mut items = match result {
                Ok(items) => in_order(&placing.ids, items),
                Err(err) => {
                    // Only logged; an expired token still ends the session.
                    let message = self.handle_error(&err);
                    tracing::warn!("couldn't fetch the items to play remotely: {message}");
                    continue;
                }
            };
            if items.is_empty() {
                continue;
            }
            // The placements below are the remote's own: they don't fence pending requests, as
            // a play next sent right behind this play belongs to the queue this one makes.
            match placing.placement {
                Placement::Now => self.place_all(items, placing.options),
                // A shuffled list starts from its first shuffled item, not the request's start.
                Placement::Shuffled => {
                    shuffle(&mut items);
                    self.place_all(items, PlayOptions::default());
                }
                Placement::Next => self.enqueue_placed(items, true),
                Placement::Last => self.enqueue_placed(items, false),
            }
        }
    }

    /// A `Playstate` from another client: pause, seek, stop and the like, through the same paths
    /// as the player's own controls (and so the group's, in a SyncPlay group).
    pub fn on_remote_playstate(&mut self, request: PlaystateRequest) {
        tracing::info!(?request, "remote playstate");
        // A stop also cancels a play still on its way: the user stopped what they asked for.
        if request.command == PlaystateCommand::Stop {
            self.remote.cancel_pending();
        }
        // While casting, the TV is what plays.
        if let Some(casting) = self.cast.casting() {
            let command = match request.command {
                PlaystateCommand::Stop => UiCommand::Stop,
                PlaystateCommand::Pause => UiCommand::SetPause(true),
                PlaystateCommand::Unpause => UiCommand::SetPause(false),
                PlaystateCommand::PlayPause => UiCommand::TogglePause,
                PlaystateCommand::Seek => match request.seek_position_ticks {
                    Some(position) => UiCommand::SeekTo(position.into()),
                    None => return,
                },
                PlaystateCommand::Rewind => UiCommand::SeekBy(-self.playback.seek_step()),
                PlaystateCommand::FastForward => UiCommand::SeekBy(self.playback.seek_step()),
                PlaystateCommand::NextTrack => return self.play_next_unfenced(),
                PlaystateCommand::PreviousTrack if casting.position() <= RESTART_WITHIN => {
                    return self.play_previous_unfenced();
                }
                PlaystateCommand::PreviousTrack => UiCommand::SeekTo(Duration::ZERO),
                PlaystateCommand::Other => return,
            };
            self.control(command);
            return;
        }
        let Some(state) = self.playback.now_playing() else {
            // A reconnect may be pending; Stop cancels it.
            if request.command == PlaystateCommand::Stop {
                self.stop_playback();
            }
            return;
        };
        // In a group "before this one" is an entry of the group's queue, not the previous episode.
        let position = state.position;
        let previous = if self.in_group() {
            self.group_can_skip(false)
        } else {
            state.previous.is_some()
        };
        let command = match request.command {
            PlaystateCommand::Stop => UiCommand::Stop,
            PlaystateCommand::Pause => UiCommand::SetPause(true),
            PlaystateCommand::Unpause => UiCommand::SetPause(false),
            PlaystateCommand::PlayPause => UiCommand::TogglePause,
            PlaystateCommand::Seek => match request.seek_position_ticks {
                Some(position) => UiCommand::SeekTo(position.into()),
                None => return,
            },
            PlaystateCommand::Rewind => UiCommand::SeekBy(-self.playback.seek_step()),
            PlaystateCommand::FastForward => UiCommand::SeekBy(self.playback.seek_step()),
            PlaystateCommand::NextTrack => {
                self.play_next_unfenced();
                return;
            }
            // Like a music player: back to the start, unless already near it and there's an
            // item before this one.
            PlaystateCommand::PreviousTrack if position <= RESTART_WITHIN && previous => {
                self.play_previous_unfenced();
                return;
            }
            PlaystateCommand::PreviousTrack => UiCommand::SeekTo(Duration::ZERO),
            PlaystateCommand::Other => return,
        };
        self.control(command);
    }

    /// A `GeneralCommand` from another client: volume and mute, tracks, fullscreen, or a
    /// message. The server sends commands it wasn't told about too; those are ignored.
    pub fn on_remote_command(&mut self, command: GeneralCommand) {
        tracing::info!(?command, "remote command");
        if let GeneralCommand::DisplayMessage { header, text } = command {
            let message = match header {
                Some(header) => format!("{header}: {text}"),
                None => text,
            };
            self.toast(Toast::info(message));
            return;
        }
        // The queue's modes are the player's own, set whatever plays (a cast ignores them).
        match command {
            GeneralCommand::SetRepeatMode(mode) => return self.set_repeat(mode),
            GeneralCommand::SetShuffleQueue(on) => return self.set_shuffle(on),
            _ => {}
        }
        // The rest act on what's playing: the TV while casting.
        let volume = match (self.cast.casting(), self.playback.now_playing()) {
            (Some(casting), _) => casting.volume,
            // mpv's last reported volume: two steps in one batch move once.
            (None, Some(state)) => state.volume,
            (None, None) => return,
        };
        let casting = self.cast.casting().is_some();
        let command = match command {
            GeneralCommand::VolumeUp => UiCommand::SetVolume(stepped_volume(volume, VOLUME_STEP, casting)),
            GeneralCommand::VolumeDown => UiCommand::SetVolume(stepped_volume(volume, -VOLUME_STEP, casting)),
            GeneralCommand::SetVolume(volume) => UiCommand::SetVolume(f64::from(volume).clamp(0., 100.)),
            GeneralCommand::Mute => UiCommand::SetMute(true),
            GeneralCommand::Unmute => UiCommand::SetMute(false),
            GeneralCommand::ToggleMute => UiCommand::ToggleMute,
            GeneralCommand::SetAudioStreamIndex(index) => {
                self.change_audio(index);
                return;
            }
            GeneralCommand::SetSubtitleStreamIndex(index) => {
                let choice = if index < 0 {
                    SubtitleChoice::Off
                } else {
                    SubtitleChoice::Stream(index)
                };
                self.change_subtitle(choice);
                return;
            }
            // The app owns the window, so it carries this one out.
            GeneralCommand::ToggleFullscreen => {
                self.events.push(AppEvent::ToggleFullscreen);
                return;
            }
            GeneralCommand::DisplayMessage { .. }
            | GeneralCommand::SetRepeatMode(_)
            | GeneralCommand::SetShuffleQueue(_)
            | GeneralCommand::Other(_) => return,
        };
        self.control(command);
    }
}

/// The volume a remote step command asks for: up to the boost Settings allows for local
/// playback, stopping on 100% on the way, and 100 on a cast (a TV has none). `SetVolume` from the
/// server stays within 0 to 100.
fn stepped_volume(volume: f64, step: f64, casting: bool) -> f64 {
    let max = if casting {
        100.
    } else {
        crate::config::Config::load().volume_max()
    };
    step_volume(volume, step, max)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::models::BaseItemDto;
    use jellyfin::{PlayCommand, PlaystateCommand, PlaystateRequest};

    use super::{Placement, Placing, in_order, placement, stepped_volume};
    use crate::playback::{PlayOptions, UiCommand};
    use crate::services::Services;
    use crate::task::Task;

    fn source() -> jellyfin::models::MediaSourceInfo {
        serde_json::from_value(serde_json::json!({ "Id": "s" })).expect("source")
    }

    fn services(name: &str) -> (crate::ui_tests::ConfigDir, Services) {
        let config = crate::ui_tests::ConfigDir::new(name);
        let server = crate::ui_tests::FixtureServer::start();
        let session = crate::ui_tests::session(&server);
        let ctx = egui::Context::default();
        let services = Services::offline(session, &ctx);
        (config, services)
    }

    /// Puts a completed remote PlayNow on its way to placement, as if its items had just arrived
    /// and the next tick would place them. Its result is ready before this returns, so a missing
    /// fence lets the next tick really play it.
    fn pending_play_now(services: &mut Services) {
        let ids = vec!["remote".to_owned()];
        let items = vec![item("remote")];
        let ctx = egui::Context::default();
        let (done, finished) = std::sync::mpsc::channel();
        let task = Task::spawn(&ctx, async move {
            let _ = done.send(());
            Ok(items)
        });
        finished.recv_timeout(Duration::from_secs(2)).expect("the fetch ran");
        std::thread::sleep(Duration::from_millis(20));
        services.remote.placing.push_back(Placing {
            placement: Placement::Now,
            ids,
            options: PlayOptions::default(),
            items: task,
        });
    }

    #[test]
    fn volume_steps_stop_at_100_casting() {
        let step = crate::views::player::VOLUME_STEP;
        assert_eq!(stepped_volume(100., step, true), 100.);
        assert_eq!(stepped_volume(95., step, true), 100.);
        assert_eq!(stepped_volume(0., -step, true), 0.);
    }

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id })).expect("item")
    }

    #[test]
    fn items_keep_the_requested_order() {
        let ids = ["c", "a", "b", "gone"].map(String::from);
        let items = in_order(&ids, vec![item("a"), item("b"), item("c")]);
        let order: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(order, ["c", "a", "b"]);
    }

    #[test]
    fn a_local_stop_cancels_a_pending_remote_play_in_a_running_session() {
        let (_config, mut services) = services("remote-stop-fence");
        services.playback.start_for_test(item("local"), source());
        pending_play_now(&mut services);
        assert_eq!(services.remote.placing.len(), 1);

        services.control(UiCommand::Stop);
        assert!(
            services.remote.placing.is_empty(),
            "Stop must drop the pending remote placement"
        );
        services.tick_remote();
        let playing = services.playback.now_playing().map(|state| state.item.id.clone());
        assert_eq!(playing.as_deref(), Some("local"), "the remote PlayNow didn't resurrect");
    }

    #[test]
    fn a_local_skip_next_cancels_a_pending_remote_play() {
        let (_config, mut services) = services("remote-next-fence");
        services.playback.start_for_test(item("local"), source());
        pending_play_now(&mut services);
        assert_eq!(services.remote.placing.len(), 1);

        services.play_next();
        assert!(
            services.remote.placing.is_empty(),
            "Next must drop the pending remote placement"
        );
        services.tick_remote();
        let playing = services.playback.now_playing().map(|state| state.item.id.clone());
        assert_eq!(
            playing.as_deref(),
            Some("local"),
            "the remote PlayNow didn't start after Next"
        );
    }

    #[test]
    fn a_local_skip_previous_cancels_a_pending_remote_play() {
        let (_config, mut services) = services("remote-previous-fence");
        services.playback.start_for_test(item("local"), source());
        pending_play_now(&mut services);
        assert_eq!(services.remote.placing.len(), 1);

        services.play_previous();
        assert!(
            services.remote.placing.is_empty(),
            "Previous must drop the pending remote placement"
        );
        services.tick_remote();
        let playing = services.playback.now_playing().map(|state| state.item.id.clone());
        assert_eq!(
            playing.as_deref(),
            Some("local"),
            "the remote PlayNow didn't start after Previous"
        );
    }

    #[test]
    fn a_local_reload_cancels_a_pending_remote_play() {
        let (_config, mut services) = services("remote-reload-fence");
        services.playback.start_for_test(item("local"), source());
        pending_play_now(&mut services);
        assert_eq!(services.remote.placing.len(), 1);

        services.reload(PlayOptions::default());
        assert!(
            services.remote.placing.is_empty(),
            "Reload must drop the pending remote placement"
        );
    }

    /// Remote control's Next belongs to the same client's PlayNow still fetching its items: it
    /// must not fence that request away, unlike a local skip.
    #[test]
    fn a_remote_skip_next_keeps_a_pending_remote_play() {
        let (_config, mut services) = services("remote-skip-unfenced");
        services.playback.start_for_test(item("local"), source());
        if let Some(state) = services.playback.now_playing_mut() {
            state.next = Some(item("next"));
        }
        pending_play_now(&mut services);
        assert_eq!(services.remote.placing.len(), 1);

        services.on_remote_playstate(PlaystateRequest {
            command: PlaystateCommand::NextTrack,
            seek_position_ticks: None,
        });
        assert_eq!(
            services.remote.placing.len(),
            1,
            "remote Next must not drop a same-client pending PlayNow"
        );
    }

    /// As `a_remote_skip_next_keeps_a_pending_remote_play`, for Previous.
    #[test]
    fn a_remote_skip_previous_keeps_a_pending_remote_play() {
        let (_config, mut services) = services("remote-previous-unfenced");
        services.playback.start_for_test(item("local"), source());
        if let Some(state) = services.playback.now_playing_mut() {
            state.position = Duration::ZERO;
            state.previous = Some(item("previous"));
        }
        pending_play_now(&mut services);
        assert_eq!(services.remote.placing.len(), 1);

        services.on_remote_playstate(PlaystateRequest {
            command: PlaystateCommand::PreviousTrack,
            seek_position_ticks: None,
        });
        assert_eq!(
            services.remote.placing.len(),
            1,
            "remote Previous must not drop a same-client pending PlayNow"
        );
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
}
