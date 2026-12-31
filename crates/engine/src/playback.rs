//! Playback sessions: negotiate with the server, run mpv, and report progress back.
//!
//! One session at a time. Starting a new one stops the current one. The session itself runs on
//! tokio and sends its updates through a [`task::channel`] that [`Services::tick`] drains into
//! the [`NowPlaying`] state the player page draws and controls.
//!
//! [`PlaybackManager`] is the part that needs nothing else: the sessions, the queue, the volume
//! and adjustments. What also involves SyncPlay (playing, the controls, switching tracks) is on
//! [`Services`], below, and asks SyncPlay through the seam in `syncplay.rs`.

use std::collections::{HashMap, VecDeque};
use std::panic::AssertUnwindSafe;
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use jellyfin::models::{
    BaseItemDto, BaseItemKind, ChapterInfo, ItemField, MediaSegmentDto, MediaSourceInfo, MediaStream, MediaStreamType,
    TrickplayInfo,
};
use jellyfin::{
    Client, PlayMethod, PlaybackInfoRequest, PlaybackOrder, PlaybackProxy, PlaybackReport, RepeatMode, Ticks,
};
use player::libmpv::{VideoImport, VideoOutput};
use player::{Cues, EndReason, Player, PlayerEvent};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};
use url::Url;

use crate::config::{Config, SkipActions, UnfinishedPlayback};
use crate::i18n::tr;
use crate::info::{self, Stats};
use crate::local_queue::LocalQueue;
use crate::markers::{self, Chapter, Segment};
use crate::platform;
use crate::runtime;
use crate::services::{AppEvent, Services};
use crate::session::{describe_core_error, describe_error};
use crate::syncplay::GroupRequest;
use crate::task::{self, Deadline};
use crate::toast::Toast;
use crate::track_languages::MediaLanguage;
use crate::tracks;
use crate::wake::Wake;
use tabbyfin_core::playback::{
    FencedSender, FencedSubscription, FinishedDisposition, LanguageTracks, LostDisposition, NegotiatedStream, OpenGate,
    OpenResource, Outgoing, PlayCommand, PlayOffer, PlaySpec, PlaybackEvent, PlaybackEventQueue, PlaybackSession,
    ReconnectTracks, Reporting, Retirement, SessionBook, SessionEndFacts, SessionFinalReport, SessionOutcome,
    StepQuiet, TerminalKind, VolumeOwner, cancel_open_before_player, classify_session_end,
    drop_end_timer as core_drop_end_timer, finished_disposition, hold_after_end as core_hold_after_end,
    lost_disposition, negotiate_tracks, open_resource, reconnect_options as core_reconnect_options,
    settle_session_outcome as core_settle_session_outcome, start_claim, subtitle_index,
};
use tabbyfin_core::tracks::{subtitle_number as mpv_subtitle_id, track_number as mpv_track_id};

pub use tabbyfin_core::playback::{
    AbLoop, Adjustments, Aspect, DEFAULT_SEEK_STEP, Picture, PlayOptions, SEEK_STEPS, SleepTimer, StreamInfo,
    SubtitleChoice, initial_player_volume, seek_step_or_default, step_volume, volume_level,
};

const PROGRESS_INTERVAL: Duration = Duration::from_secs(10);
/// The remembered player volume when there isn't one; system-owned volume comes from the shell.
const DEFAULT_VOLUME: f64 = 100.;

/// How far a volume key moves the volume, in percent.
pub const VOLUME_STEP: f64 = 5.;

fn system_volume() -> f64 {
    platform::get().system_volume().unwrap_or(DEFAULT_VOLUME)
}

fn set_system_volume(percent: f64) {
    platform::get().set_system_volume(percent);
}

/// How long quitting the app waits for a running session to report its stop. The next launch
/// reports it instead if this runs out (`report_unfinished`).
const EXIT_WAIT: Duration = Duration::from_secs(3);

/// Requests from the player UI to the running session.
#[derive(Debug, Clone)]
pub enum UiCommand {
    TogglePause,
    SetPause(bool),
    /// Playback speed, 1.0 is normal. SyncPlay's drift correction.
    SetSpeed(f64),
    SeekBy(f64),
    SeekTo(Duration),
    /// Percent, 0 to 100.
    SetVolume(f64),
    /// The phone's media stream volume changed under the app (a hardware key or the system
    /// panel), in percent: the session follows it in its state and reports without writing the
    /// stream back, which would report the stream again and echo. Android only, sent straight
    /// from the system-volume callback rather than through [`Services::control`].
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    SystemVolume(f64),
    SetMute(bool),
    /// Seconds.
    SetSubtitleDelay(f64),
    /// Seconds.
    SetAudioDelay(f64),
    SetSubtitleScale(f64),
    /// mpv's `sub-pos`, 100 at the bottom ([`Adjustments::subtitle_position`]).
    SetSubtitlePosition(u8),
    ToggleMute,
    /// Asks the player for the numbers behind the info overlay; the answer comes back as
    /// [`NowPlaying::player_stats`]. Only the local player has them, so it never goes to a group.
    PollInfo,
    Audio(i32),
    Subtitle(SubtitleChoice),
    /// The queue's repeat and shuffle, which the progress reports carry to the server.
    SetQueueModes(RepeatMode, PlaybackOrder),
    /// A subtitle the server downloaded while this plays: loaded into mpv and selected.
    AddSubtitle(Box<AddedSubtitle>),
    /// A second text track shown with the first (a stream index), or none.
    SetSecondarySubtitle(Option<i32>),
    SetAspect(Aspect),
    SetDeinterlace(bool),
    /// One frame forward (`true`) or back, while paused.
    FrameStep(bool),
    /// mpv's `ab-loop`: sets A, then B, then clears both.
    CycleAbLoop,
    Stop,
}

/// A subtitle added to the item while it plays (the search's download), with what the session
/// needs to number mpv's tracks again.
#[derive(Debug, Clone)]
pub struct AddedSubtitle {
    /// The new stream's index in `source`.
    pub index: i32,
    pub url: Url,
    pub title: String,
    pub language: Option<String>,
    /// The item's streams after the server's refresh.
    pub source: MediaSourceInfo,
    /// The external subtitles in the order mpv has them: the ones it had, then the new one
    /// (their indexes may have moved with the refresh).
    pub files: Vec<i32>,
}

/// What a finished session hands to the shell: core's final-report decision as one core-owned
/// value, plus the shell-typed error text behind a lost or failed outcome. Localized and engine
/// strings stay at the shell edge, so the text rides alongside the core carrier rather than in it.
struct SessionFinished {
    final_report: SessionFinalReport,
    error: Option<String>,
    /// The device can't decode the file, and the server hasn't been asked to convert it yet.
    undecodable: bool,
}

/// Session to UI messages.
enum SessionUpdate {
    Started {
        source: Box<MediaSourceInfo>,
        video: VideoOutput,
        audio: Option<i32>,
        subtitle: SubtitleChoice,
        stream: StreamInfo,
        picture: Box<Picture>,
    },
    /// Fetched after playback starts.
    Details(Box<Details>),
    /// The player's answer to [`UiCommand::PollInfo`].
    Stats(Box<Stats>),
    Player(PlayerEvent),
    /// A core-typed semantic event from the session's second fenced subscription; the app
    /// consumes only the transport-state subset (see [`NowPlaying::apply_semantic`]).
    Semantic(PlaybackEvent),
    /// `run_session` returned: the last message of a session. The completion carries core's
    /// final-report decision as one core-owned value (see [`SessionFinished`]). A panic in it is
    /// a failed session, with the reason in the log, never one raised on the UI thread.
    Finished(std::thread::Result<Result<SessionFinished, PlaybackError>>),
}

/// Another version (media source) of the playing item.
#[derive(Debug, Clone)]
pub struct Version {
    pub id: String,
    pub name: String,
}

#[derive(Default)]
struct Details {
    versions: Vec<Version>,
    trickplay: TrickplayTiles,
    previous: Option<BaseItemDto>,
    next: Option<BaseItemDto>,
    /// `next` is the following movie of a collection, which is offered but not autoplayed.
    next_in_collection: bool,
    chapters: Vec<Chapter>,
    segments: Vec<Segment>,
}

/// Trickplay tile sets by media source id, then thumbnail width (see [`crate::trickplay`]).
pub type TrickplayTiles = HashMap<String, HashMap<String, TrickplayInfo>>;

/// The sleep timer's minutes choices.
pub const SLEEP_MINUTES: [u64; 4] = [15, 30, 45, 60];

/// State of the embedded player, for the player page.
pub struct NowPlaying {
    /// The session this is the state of (the manager's generation when it started), so SyncPlay
    /// can tell a new session from the one it watches.
    pub session: u64,
    /// The playthrough of the item this session belongs to: a restart that continues it keeps the
    /// number, playing the item over again takes the next.
    pub playthrough: u64,
    pub item: BaseItemDto,
    pub source: MediaSourceInfo,
    pub video: VideoOutput,
    pub position: Duration,
    /// When `position` was reported, to extrapolate between mpv's (once a second) updates.
    pub position_at: Instant,
    /// The player has reported a position: until then `position` is the zero a session starts
    /// with, not where it resumes.
    pub position_known: bool,
    pub duration: Option<Duration>,
    pub paused: bool,
    /// Until the file has loaded.
    pub loading: bool,
    pub audio: Option<i32>,
    pub subtitle: SubtitleChoice,
    /// A second text track shown at the top of the picture with the first, if one is picked.
    /// Belongs to this item: the next starts without.
    pub secondary_subtitle: Option<i32>,
    /// libmpv plays this session; Media3 (Android) has no second subtitle, aspect modes and the
    /// like, so the player hides those.
    pub mpv: bool,
    /// How the picture fills the window. Belongs to this item.
    pub aspect: Aspect,
    /// mpv deinterlaces the picture: on from the start when the video stream is interlaced.
    pub deinterlace: bool,
    /// The user set `deinterlace`, so a restart keeps it instead of working it out again.
    pub deinterlace_chosen: bool,
    /// The loop between two points this item plays.
    pub ab_loop: AbLoop,
    pub volume: f64,
    pub muted: bool,
    pub adjustments: Adjustments,
    /// All versions of the item, once known; empty or one entry means there's nothing to
    /// switch to.
    pub versions: Vec<Version>,
    /// Seek-bar preview tiles, once known; empty if the server has none.
    pub trickplay: TrickplayTiles,
    /// The item before this one: the previous episode, or the previous movie of its
    /// collection.
    pub previous: Option<BaseItemDto>,
    /// The previous episode or movie of its collection, which `previous` falls back to when the
    /// queue has nothing played before this item.
    neighbour_previous: Option<BaseItemDto>,
    /// What plays next: the queue's next item, the following episode, or the following movie
    /// of the item's collection.
    pub next: Option<BaseItemDto>,
    /// `next` is the queue's front, not the following episode or movie.
    next_queued: bool,
    /// The following episode or movie, which `next` falls back to when the queue runs dry, and
    /// whether it's the next movie of a collection, which is offered but not autoplayed.
    following: Option<BaseItemDto>,
    following_in_collection: bool,
    /// The user dismissed the up-next card: don't play the next episode at the end.
    pub next_cancelled: bool,
    /// Play the next episode at the end (the setting, at session start).
    pub autoplay: bool,
    pub chapters: Vec<Chapter>,
    /// Intro, credits and similar, once known.
    pub segments: Vec<Segment>,
    /// What to do at each kind of segment (the setting, at session start).
    pub skip_actions: SkipActions,
    pub stream: StreamInfo,
    /// What the player reported at the last poll, while the info overlay asks.
    pub player_stats: Option<Stats>,
    /// The SyncPlay queue entry, while a group controls playback.
    pub group_item: Option<String>,
    /// Where playback resumed without asking, while the player may still offer to start over.
    pub resumed_from: Option<Duration>,
    /// Counts [`PlayerEvent::Restarted`]: playback resumed after loading or seeking.
    pub restarts: u64,
    /// The subtitle cues to draw, from a player that leaves them to the UI (Media3), and how
    /// many times they've changed.
    pub cues: Cues,
    pub cues_changed: u64,
    commands: PlayerCommands,
}

impl NowPlaying {
    /// Sends a command straight to this session's player, bypassing a SyncPlay group (SyncPlay's
    /// own scheduled commands), while this generation is live and current. Controls from the UI
    /// go through [`Services::control`]; a stale handle's command is not delivered.
    pub fn send(&self, command: UiCommand) {
        let _ = self.commands.send(command);
    }

    /// Where [`NowPlaying::send`] sends, for code that sends later from tokio: SyncPlay's
    /// scheduled commands, which mustn't wait for the UI's next frame. Sends to a session that
    /// has ended or been replaced go nowhere.
    pub fn commands(&self) -> PlayerCommands {
        self.commands.clone()
    }

    /// Where playback is now: the last position mpv reported, carried on for the time since while
    /// it plays.
    pub fn position_now(&self) -> Duration {
        tabbyfin_core::playback::extrapolate_position(
            self.position,
            self.position_at.elapsed(),
            self.paused,
            self.loading,
            self.adjustments.speed,
        )
    }

    /// The segment the skip button would skip, if one is playing. Credits are the up-next
    /// card's while it shows.
    pub fn skippable(&self) -> Option<Segment> {
        markers::skippable(&self.segments, self.position, &self.skip_actions, || {
            self.show_up_next()
        })
    }

    /// The segment to skip by itself right now, if the kind's action is Skip. Not before the
    /// player has said where playback is: a session resuming at 40:00 starts at zero, inside an
    /// intro that begins there, and skipping that would seek away from the resume point.
    pub fn auto_skippable(&self) -> Option<Segment> {
        markers::auto_skippable(
            &self.segments,
            self.position,
            &self.skip_actions,
            self.loading,
            self.position_known,
        )
    }

    /// Whether to show the up-next card: from the credits (or near the end) of an episode
    /// with a next one, unless dismissed.
    pub fn show_up_next(&self) -> bool {
        tabbyfin_core::playback::up_next_visible(
            self.next.is_some(),
            self.next_cancelled,
            self.loading,
            self.position,
            self.up_next_from(),
        )
    }

    /// Where the up-next card comes up: the credits' start, or a little before the end.
    pub fn up_next_from(&self) -> Option<Duration> {
        tabbyfin_core::playback::up_next_from(&self.segments, self.duration)
    }

    /// The resume point to offer starting over from: shown for the first ten seconds of playback
    /// from it, and gone after a seek elsewhere.
    pub fn resume_prompt(&self) -> Option<Duration> {
        tabbyfin_core::playback::resume_prompt(self.resumed_from, self.position, self.loading)
    }

    /// Whether the next item starts by itself at the end: the setting allows it, and it isn't a
    /// collection's next movie (a sequel isn't started without asking; the card offers it).
    pub fn autoplays(&self) -> bool {
        tabbyfin_core::playback::autoplay_allowed(self.autoplay, self.next_queued, self.following_in_collection)
    }

    /// What plays after this item ends by itself.
    fn autoplay_next(&self) -> Option<BaseItemDto> {
        self.next.clone().filter(|_| self.autoplays() && !self.next_cancelled)
    }

    /// What plays next now that the queue's front is `front`: that, or the following episode
    /// when the queue is empty.
    ///
    /// The item before this one is what the queue played before it, or the previous episode.
    fn follow_queue(&mut self, front: Option<&BaseItemDto>, played: Option<&BaseItemDto>) {
        self.next_queued = front.is_some();
        self.next = front.cloned().or_else(|| self.following.clone());
        self.previous = played.cloned().or_else(|| self.neighbour_previous.clone());
    }

    /// The picture choices a restart of this item keeps.
    fn picture(&self) -> Picture {
        Picture {
            source_id: self.source.id.clone(),
            aspect: self.aspect,
            deinterlace: self.deinterlace,
            deinterlace_chosen: self.deinterlace_chosen,
            secondary_subtitle: self.secondary_subtitle,
            ab_loop: self.ab_loop,
        }
    }

    /// What plays this item again as it plays now: the same version, audio and subtitle.
    fn track_options(&self) -> PlayOptions {
        PlayOptions {
            media_source_id: Some(self.source.id.clone()),
            audio_stream_index: self.audio,
            subtitle: self.subtitle,
            language_overrides: self.stream.language_overrides,
            convert: self.stream.converted,
            ..Default::default()
        }
    }

    pub fn is_transcoding(&self) -> bool {
        self.stream.method == PlayMethod::Transcode
    }

    /// The SyncPlay request a control becomes while a group controls playback; `None` for the
    /// ones that stay local (volume, tracks, delays).
    fn group_request(&self, command: &UiCommand) -> Option<GroupRequest> {
        match *command {
            UiCommand::TogglePause => Some(GroupRequest::SetPause(!self.paused)),
            UiCommand::SetPause(paused) => Some(GroupRequest::SetPause(paused)),
            UiCommand::SeekBy(seconds) => {
                let target = (self.position.as_secs_f64() + seconds).max(0.);
                Some(GroupRequest::Seek(Duration::from_secs_f64(target)))
            }
            UiCommand::SeekTo(position) => Some(GroupRequest::Seek(position)),
            UiCommand::Stop => Some(GroupRequest::Stop),
            _ => None,
        }
    }

    /// Applies the raw engine event's remaining UI fields: volume and cues. The transport-state
    /// fields moved to [`NowPlaying::apply_semantic`], so each field has exactly one writer.
    fn apply(&mut self, event: &PlayerEvent) {
        match event {
            PlayerEvent::Volume(volume) => self.volume = *volume,
            PlayerEvent::Cues(cues) => {
                self.cues = cues.clone();
                self.cues_changed += 1;
            }
            _ => {}
        }
    }

    /// Applies the core-typed transport-state events; the only writer of these fields (the raw
    /// [`NowPlaying::apply`] no longer touches them). Volume stays on the raw path because its
    /// origin policy differs by owner, and cues are not semantic by design.
    fn apply_semantic(&mut self, event: &PlaybackEvent) {
        match event {
            PlaybackEvent::FileLoaded => {
                self.loading = false;
                // Playback runs from here: the wait for a slow server isn't part of it. A group
                // goes by when the player itself last said where it is.
                if self.group_item.is_none() {
                    self.position_at = Instant::now();
                }
            }
            PlaybackEvent::Position(position) => {
                self.position = *position;
                self.position_known = true;
                self.position_at = Instant::now();
            }
            PlaybackEvent::Duration(duration) => self.duration = Some(*duration),
            PlaybackEvent::Paused(paused) => self.paused = *paused,
            PlaybackEvent::Muted(muted) => self.muted = *muted,
            PlaybackEvent::Restarted => self.restarts += 1,
            _ => {}
        }
    }

    /// Takes the details fetched after the start. `queued`: the play queue has items, which take
    /// the place of the next episode; `played`: what it played right before this item, which is
    /// the previous one.
    fn apply_details(&mut self, details: Details, queued: bool, played: Option<&BaseItemDto>) {
        self.versions = details.versions;
        self.trickplay = details.trickplay;
        self.neighbour_previous = details.previous;
        self.previous = played.cloned().or_else(|| self.neighbour_previous.clone());
        self.following = details.next;
        self.following_in_collection = details.next_in_collection;
        if !queued {
            self.next = self.following.clone();
        }
        self.chapters = details.chapters;
        self.segments = details.segments;
    }
}

/// The playback part of [`Services`]: the sessions, the local play queue, and what carries over
/// from one item to the next (volume, speed, subtitle size).
pub struct PlaybackManager {
    /// Wakes the UI when a session sends something, and for a reconnect that's due.
    wake: Wake,
    client: Client,
    /// The signed-in account ([`crate::config::SavedServer::credential_account`]).
    account: String,
    /// The session can report to the server. Offline it doesn't try: against a server that
    /// drops packets every report would wait out the connect timeout inside the session's
    /// loop, holding up pause and seek. A downloaded file's stop goes to `pending.json`.
    online: bool,
    /// Stops the running session when sent or dropped.
    stop: Option<oneshot::Sender<()>>,
    /// Running values in generation order, current-slot ownership, and the latest stop mark.
    /// `NowPlaying` transition state remains here in the shell.
    book: SessionBook<Running>,
    /// A session is running (from `play` until its end is handled).
    active: bool,
    /// A reconnect waiting to start after a lost stream. Stopping cancels it.
    reconnect: Option<Reconnect>,
    /// What plays after the current item ("Play all" on a playlist or collection). Takes the
    /// place of the next episode for the up-next card and autoplay.
    queue: LocalQueue,
    /// The item the last session was started for, which is the one before what starts next.
    started: Option<BaseItemDto>,
    /// Counts playthroughs: a session that doesn't continue the running one (`PlayOptions::
    /// continues`) starts the next.
    playthrough: u64,
    /// The running session's state, once it has started. A replaced session's stays until its
    /// successor starts, so the player has something to show meanwhile.
    now_playing: Option<NowPlaying>,
    volume: f64,
    muted: bool,
    adjustments: Adjustments,
    /// Seconds per seek key press, skip button and remote fast-forward (a setting).
    seek_step: f64,
    /// The item `adjustments` were made for; another one starts without the delays.
    adjusted_item: Option<String>,
    /// What the window's renderer can draw, which picks the player's video output. Pixels until
    /// the app sets it ([`PlaybackManager::set_video_import`]).
    video_import: VideoImport,
    sleep: Option<SleepTimer>,
}

/// A session from its start until its end is handled.
struct Running {
    generation: u64,
    item: BaseItemDto,
    /// Counts reconnects after a lost stream.
    attempt: usize,
    /// What it was started with, to reconnect with.
    options: PlayOptions,
    updates: FencedSubscription<Running, SessionUpdate>,
    /// The core-typed semantic events, fenced like `updates` and drained alongside them.
    semantic: FencedSubscription<Running, PlaybackEvent>,
    commands: mpsc::UnboundedSender<UiCommand>,
    /// What its [`NowPlaying`] starts with.
    volume: f64,
    muted: bool,
    adjustments: Adjustments,
    autoplay: bool,
    skip_actions: SkipActions,
    resumed_from: Option<Duration>,
    /// Plays through libmpv (see [`NowPlaying::mpv`]).
    mpv: bool,
}

/// A player command handle whose generation is checked again on every send, including clones
/// held by SyncPlay's tokio tasks.
#[derive(Clone)]
pub struct PlayerCommands(FencedSender<Running, UiCommand>);

impl PlayerCommands {
    pub fn send(&self, command: UiCommand) -> Result<(), UiCommand> {
        self.0.send(command)
    }

    fn send_live(&self, command: UiCommand) -> Result<(), UiCommand> {
        self.0.send_live(command)
    }
}

/// A session to start again after its stream was lost, once `due` fires.
struct Reconnect {
    due: Deadline,
    item: BaseItemDto,
    options: PlayOptions,
    attempt: usize,
}

impl PlaybackManager {
    /// The latest session ID. Ownership is checked separately through `book`.
    fn generation(&self) -> u64 {
        self.book.generation()
    }

    /// The manager for a signed-in session.
    pub fn new(wake: &Wake, client: Client, account: String) -> Self {
        let config = Config::load();
        // Local playback follows the platform's volume owner: the phone's media stream on
        // Android, or the remembered player volume elsewhere.
        let volume = match crate::config::platform_caps().volume_owner {
            VolumeOwner::Player => config.volume.unwrap_or(DEFAULT_VOLUME),
            VolumeOwner::SystemStream => system_volume(),
        };
        let adjustments = Adjustments {
            subtitle_scale: config.subtitle_scale.unwrap_or(1.),
            subtitle_position: config.subtitle_position.unwrap_or(Adjustments::BOTTOM),
            speed: config.default_speed.unwrap_or(1.),
            ..Adjustments::default()
        }
        .clamped();
        Self {
            wake: wake.clone(),
            client,
            account,
            online: true,
            stop: None,
            book: SessionBook::new(),
            active: false,
            reconnect: None,
            queue: LocalQueue::default(),
            started: None,
            playthrough: 0,
            now_playing: None,
            volume,
            muted: false,
            adjustments,
            seek_step: f64::from(seek_step_or_default(config.seek_step)),
            adjusted_item: None,
            video_import: VideoImport::Pixels,
            sleep: None,
        }
    }

    /// What the window's renderer can draw (`widgets::video::import`), for the sessions started
    /// from now on.
    /// The phone's media stream volume changed (Android): local playback follows the system
    /// stream rather than keeping a second volume, so the player's state and the server's next
    /// report follow it.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn system_volume_changed(&mut self, volume: f64) {
        if crate::config::platform_caps().volume_owner != VolumeOwner::SystemStream {
            return;
        }
        let volume = volume.clamp(0., 100.);
        if (self.volume - volume).abs() < 0.01 {
            return;
        }
        self.volume = volume;
        for generation in self.book.generations() {
            let _ = self.book.with_mut(generation, |session| session.volume = volume);
        }
        if let Some(state) = &mut self.now_playing {
            state.volume = volume;
            // The session task updates the server report; its player keeps full volume, and
            // the system stream stays the one that changes. A plain SetVolume would write the
            // stream back, and the write's own report would echo back into another write. A
            // superseded but live session still needs this follow-only value in its final report.
            let _ = state.commands.send_live(UiCommand::SystemVolume(volume));
        }
    }

    /// Stops the sessions from reporting to the server, for offline services.
    pub fn set_offline(&mut self) {
        self.online = false;
    }

    pub fn set_video_import(&mut self, import: VideoImport) {
        self.video_import = import;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Sets the subtitle size for the next items (the settings page; the player's menu goes
    /// through [`Services::adjust`]).
    pub fn set_subtitle_scale(&mut self, scale: f64) {
        self.adjustments = Adjustments {
            subtitle_scale: scale,
            ..self.adjustments
        }
        .clamped();
    }

    /// Sets the subtitle position for the next items, as [`Self::set_subtitle_scale`] sets the
    /// size.
    pub fn set_subtitle_position(&mut self, position: u8) {
        self.adjustments = Adjustments {
            subtitle_position: position,
            ..self.adjustments
        }
        .clamped();
    }

    /// Sets the speed the next items start at (the settings page).
    pub fn set_default_speed(&mut self, speed: f64) {
        self.adjustments = Adjustments {
            speed,
            ..self.adjustments
        }
        .clamped();
    }

    /// Seconds per seek key press, skip button and remote fast-forward.
    pub fn seek_step(&self) -> f64 {
        self.seek_step
    }

    /// Sets the seek step, in seconds (the settings page).
    pub fn set_seek_step(&mut self, seconds: Option<u32>) {
        self.seek_step = f64::from(seek_step_or_default(seconds));
    }

    /// What plays after the current item, in order.
    pub fn queued(&self) -> impl ExactSizeIterator<Item = &BaseItemDto> {
        self.queue.upcoming()
    }

    /// Forgets the queue (it went to the TV with a cast).
    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }

    /// The signed-in session's client.
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// The running session's state; `None` while loading, between sessions or reconnecting.
    pub fn now_playing(&self) -> Option<&NowPlaying> {
        self.now_playing.as_ref()
    }

    /// The running session's state, for the player page to change what's its own (dismissing
    /// the up-next card).
    pub fn now_playing_mut(&mut self) -> Option<&mut NowPlaying> {
        self.now_playing.as_mut()
    }

    /// Whether the sleep timer holds what comes after the end of the item `item_id`: nothing
    /// plays after it, neither the queue, nor autoplay, nor a repeat. Takes the timer, which
    /// this spends.
    fn hold_after_end(&mut self, item_id: &str) -> bool {
        core_hold_after_end(&mut self.sleep, item_id)
    }

    /// Drops the end-of-item sleep timer, which a playthrough's end or a stop takes with it.
    fn drop_end_timer(&mut self) {
        core_drop_end_timer(&mut self.sleep);
    }

    pub fn sleep(&self) -> Option<&SleepTimer> {
        self.sleep.as_ref()
    }

    /// Sets the sleep timer, or clears it with `None`.
    pub fn set_sleep(&mut self, sleep: Option<SleepTimer>) {
        self.sleep = sleep;
        self.wake.now();
    }

    /// Time left on a timed sleep timer.
    pub fn sleep_left(&self) -> Option<Duration> {
        match self.sleep {
            Some(SleepTimer::In(due)) => Some(due.saturating_duration_since(Instant::now())),
            _ => None,
        }
    }

    /// A session as if `item` had started playing `source`, with no player behind it, for the
    /// player page's tests: 12 minutes into 48, playing. Returns what the page sends it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn start_for_test(&mut self, item: BaseItemDto, source: MediaSourceInfo) -> mpsc::UnboundedReceiver<UiCommand> {
        self.playthrough += 1;
        self.start_continuing_for_test(item, source)
    }

    /// As [`PlaybackManager::start_for_test`], for a restart that continues the playthrough.
    #[cfg(any(test, feature = "test-support"))]
    pub fn start_continuing_for_test(
        &mut self,
        item: BaseItemDto,
        source: MediaSourceInfo,
    ) -> mpsc::UnboundedReceiver<UiCommand> {
        let (commands, received) = mpsc::unbounded_channel();
        let generation = self.book.start();
        self.active = true;
        self.started = Some(item.clone());
        self.now_playing = Some(NowPlaying {
            session: generation,
            playthrough: self.playthrough,
            item,
            source,
            video: VideoOutput::external(),
            position: Duration::from_secs(12 * 60),
            position_at: Instant::now(),
            position_known: true,
            duration: Some(Duration::from_secs(48 * 60)),
            paused: false,
            loading: false,
            audio: None,
            subtitle: SubtitleChoice::Auto,
            secondary_subtitle: None,
            mpv: true,
            aspect: Aspect::Fit,
            deinterlace: false,
            deinterlace_chosen: false,
            ab_loop: AbLoop::Off,
            volume: self.volume,
            muted: false,
            adjustments: self.adjustments,
            versions: Vec::new(),
            trickplay: TrickplayTiles::new(),
            previous: None,
            neighbour_previous: None,
            next: None,
            next_queued: false,
            following: None,
            following_in_collection: false,
            next_cancelled: false,
            autoplay: false,
            chapters: Vec::new(),
            segments: Vec::new(),
            skip_actions: SkipActions::default(),
            stream: StreamInfo::default(),
            player_stats: None,
            group_item: None,
            resumed_from: None,
            restarts: 0,
            cues: Cues::default(),
            cues_changed: 0,
            commands: PlayerCommands(self.book.fenced_sender(generation, commands)),
        });
        received
    }

    /// The state of the current session, not of one being replaced: commands sent to it reach
    /// a session that's still going.
    fn current(&self) -> Option<&NowPlaying> {
        self.now_playing
            .as_ref()
            .filter(|state| self.book.is_current(state.session))
    }

    /// Mutates the held `NowPlaying` only while `generation` owns the slot and the state belongs
    /// to it. The ownership check and mutation share one commit; the closure must not re-enter
    /// playback bookkeeping.
    fn update_current<T>(&mut self, generation: u64, update: impl FnOnce(&mut NowPlaying) -> T) -> Option<T> {
        let book = &self.book;
        let now_playing = &mut self.now_playing;
        book.commit_if_current(generation, || {
            now_playing
                .as_mut()
                .filter(|state| state.session == generation)
                .map(update)
        })
        .ok()
        .flatten()
    }

    /// Stops the current session, if any. Returns whether that cancelled a pending reconnect,
    /// which closes the player (a running session closes it when it ends).
    fn stop(&mut self) -> bool {
        self.stop = None;
        self.drop_end_timer();
        self.note_stop();
        self.reconnect.take().is_some()
    }

    /// Remembers that the user stopped the current session, for when its end arrives.
    fn note_stop(&mut self) {
        let generation = self.generation();
        self.book.note_stop(generation);
    }

    /// The user stopped the session numbered `generation`.
    fn was_stopped(&self, generation: u64) -> bool {
        self.book.was_stopped(generation)
    }

    /// Whether the current session's stop was noted, for the cast tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn stop_noted_for_test(&self) -> bool {
        self.was_stopped(self.generation())
    }

    /// The running half of a session, with nothing behind it, for the cast tests: it ends when
    /// [`Services::end_loading_for_test`] says so. After [`Self::start_for_test`] it belongs to
    /// that session; alone it's a new one, still loading.
    #[cfg(any(test, feature = "test-support"))]
    pub fn start_loading_for_test(&mut self, item: BaseItemDto) {
        let (_updates_tx, updates) = task::channel(&self.wake);
        let (_semantic_tx, semantic) = task::channel(&self.wake);
        let (commands, _received) = mpsc::unbounded_channel();
        if self.now_playing.is_none() {
            self.book.start();
        }
        let generation = self.generation();
        self.active = true;
        let updates = self.book.fenced_subscription(generation, updates);
        let semantic = self.book.fenced_subscription(generation, semantic);
        let running = Running {
            generation,
            item,
            attempt: 0,
            options: PlayOptions::default(),
            updates,
            semantic,
            commands,
            volume: self.volume,
            muted: false,
            adjustments: self.adjustments,
            mpv: true,
            autoplay: false,
            skip_actions: SkipActions::default(),
            resumed_from: None,
        };
        assert!(self.book.register(generation, running));
    }

    /// Takes the queue's front when `item` is it, moving the queue on; playing the same item
    /// again from elsewhere leaves it be, and playing anything else drops it, unless a SyncPlay
    /// group plays it. Loading the playing item again (another version, other tracks, software
    /// frames: `Services::reload`) and repeat one don't come through here, so they keep the
    /// queue even when it holds the same item next: Next must move past the first of two.
    fn advance_queue(&mut self, item: &BaseItemDto, options: &PlayOptions) {
        if self.queue.advance(item, self.started.as_ref()) {
            return;
        }
        let again = self.started.as_ref().is_some_and(|started| started.id == item.id);
        if !again && options.group_item.is_none() {
            self.queue.clear();
        }
    }

    /// Repeat, and whether the queue is shuffled.
    pub fn modes(&self) -> (RepeatMode, bool) {
        (self.queue.repeat, self.queue.is_shuffled())
    }

    /// What plays next, as the up-next card shows it: the item, and whether it's the queue's (the
    /// queue holding the item the series would play next anyway is still a new choice).
    fn next_id(&self) -> Option<(String, bool)> {
        let state = self.now_playing.as_ref()?;
        state.next.as_ref().map(|next| (next.id.clone(), state.next_queued))
    }

    /// Shows the playing item's `next` as the queue's front, or the following episode once the
    /// queue is empty. `solo`: the local queue's history is Previous (see
    /// [`Services::solo_playback`]), which a group's session never takes from it.
    fn refresh_next(&mut self, solo: bool) {
        let front = self.queue.front().cloned();
        let played = self.queue.last_played().cloned();
        if let Some(state) = &mut self.now_playing {
            let played = played.filter(|_| solo && state.group_item.is_none());
            state.follow_queue(front.as_ref(), played.as_ref());
        }
    }

    /// Starts a session; `attempt` counts reconnects after a lost stream.
    fn start_session(&mut self, item: &BaseItemDto, options: PlayOptions, attempt: usize) {
        self.reconnect = None;
        // An end-of-item timer belongs to the playthrough it was set in: a restart that continues
        // it keeps it, the item played again or another item takes it away.
        if !options.continues {
            self.drop_end_timer();
        }
        if !options.continues {
            self.playthrough += 1;
        }
        self.started = Some(item.clone());
        // Claim the new generation before dropping the previous sender, which stops that session;
        // it still reports its final position. `start_claim` pins that order in core: claim, then
        // cancel, then spawn and register.
        let (stop_tx, stop_rx) = oneshot::channel();
        start_claim(
            &mut self.book,
            |_| self.stop = Some(stop_tx),
            |generation, book| {
                self.active = true;
                let (volume, muted, import, online) = (self.volume, self.muted, self.video_import, self.online);
                let modes = self.queue.modes();
                if self.adjusted_item.as_ref() != Some(&item.id) {
                    self.adjustments = self.adjustments.for_next_item();
                    self.adjusted_item = Some(item.id.clone());
                }
                let mut adjustments = self.adjustments;
                if options.group_item.is_some() {
                    adjustments.speed = 1.;
                }
                let config = Config::load();
                let autoplay = config.autoplay_next_episode.unwrap_or(true);
                let skip_actions = config.skip_actions;
                let mpv = !cfg!(target_os = "android")
                    || config.android_player.unwrap_or_default().engine() == player::Engine::Mpv;
                let resumed_from = options.start.filter(|_| options.resumed);
                let (updates_tx, updates) = task::channel(&self.wake);
                let updates = book.fenced_subscription(generation, updates);
                let (semantic_tx, semantic) = task::channel(&self.wake);
                let semantic = book.fenced_subscription(generation, semantic);
                let (commands_tx, commands_rx) = mpsc::unbounded_channel();
                let fence = book.fenced_sender(generation, commands_tx.clone());

                {
                    let (client, item, account) = (self.client.clone(), item.clone(), self.account.clone());
                    let options = options.clone();
                    // Not a `Task`: a session outlives the services that started it (signing out stops
                    // it), so it can still report its stop.
                    runtime::detach(async move {
                        let channels = Channels {
                            stop: stop_rx,
                            updates: updates_tx.clone(),
                            semantic: semantic_tx,
                            commands: commands_rx,
                            fence,
                        };
                        let session = run_session(
                            client,
                            item,
                            options,
                            (volume, muted),
                            adjustments,
                            (account, online),
                            import,
                            modes,
                            channels,
                        );
                        let result = AssertUnwindSafe(session).catch_unwind().await;
                        let _ = updates_tx.send(SessionUpdate::Finished(result));
                    });
                }

                Running {
                    generation,
                    item: item.clone(),
                    attempt,
                    options,
                    updates,
                    semantic,
                    commands: commands_tx,
                    volume,
                    muted,
                    adjustments,
                    autoplay,
                    skip_actions,
                    resumed_from,
                    mpv,
                }
            },
        );
    }

    /// Everything the sessions sent since the last call, each with its session's generation.
    ///
    /// Ordering caveat: raw and semantic events from one engine instant travel on two channels
    /// and drain sequentially here, so they can reach the app in a different interleaving than
    /// the old single channel. Safe in this slice because the semantic consumer's fields
    /// (transport state) are disjoint from the raw-only fields (volume, cues); re-examine when
    /// volume moves to the semantic channel.
    fn drain(&mut self) -> Vec<(u64, SessionUpdate)> {
        let mut updates = Vec::new();
        for generation in self.book.generations() {
            let _ = self.book.with_mut(generation, |session| {
                let subscribed = session.updates.generation();
                debug_assert_eq!(generation, subscribed);
                updates.extend(session.updates.drain().map(|update| (subscribed, update)));
                let semantic = session.semantic.generation();
                debug_assert_eq!(generation, semantic);
                updates.extend(
                    session
                        .semantic
                        .drain()
                        .map(|event| (semantic, SessionUpdate::Semantic(event))),
                );
            });
        }
        updates
    }

    /// The reconnect to start now, once its delay is over.
    fn reconnect_due(&mut self) -> Option<Reconnect> {
        let reconnect = self.reconnect.as_mut()?;
        if reconnect.due.fire(&self.wake) {
            self.reconnect.take()
        } else {
            None
        }
    }

    /// Remembers the volume and subtitle size for the next launch.
    fn save_preferences(&self) {
        save_preferences(self.volume, self.adjustments);
    }

    /// Stops every session and lets them finish on tokio, reporting their stop, then saves the
    /// volume. Signals on the returned channel when they're all done.
    fn finish(&mut self) -> std::sync::mpsc::Receiver<()> {
        self.stop = None;
        self.reconnect = None;
        let (done_tx, done) = std::sync::mpsc::channel();
        let current = self.generation();
        let retired = self.book.retire_all();
        self.book.release(current);
        let sessions: Vec<Running> = retired
            .into_iter()
            .filter_map(|(_, retirement)| match retirement {
                Retirement::Registered(session) => Some(session),
                Retirement::Pending | Retirement::Absent => None,
            })
            .collect();
        if sessions.is_empty() {
            let _ = done_tx.send(());
            return done;
        }
        let (mut volume, adjustments) = (self.volume, self.adjustments);
        #[cfg(any(test, feature = "test-support"))]
        let saving = crate::testing::Saving::new();
        // Subscription delivery intentionally survives retire_all; only Finished or sender drop
        // ends this drain, so the final volume and report cannot be truncated by retirement.
        runtime::detach(async move {
            for mut session in sessions {
                while let Some(update) = session.updates.recv().await {
                    match update {
                        SessionUpdate::Player(PlayerEvent::Volume(level)) if session.generation == current => {
                            volume = level;
                        }
                        SessionUpdate::Finished(_) => break,
                        _ => {}
                    }
                }
            }
            #[cfg(any(test, feature = "test-support"))]
            if !saving.has_config_dir() {
                let _ = done_tx.send(());
                return;
            }
            save_preferences(volume, adjustments);
            let _ = done_tx.send(());
        });
        done
    }

    /// Quitting the app: stops playback, letting the sessions report it in the background.
    /// Returns what [`wait_for_exit`] waits on, if a session was running.
    pub fn stop_for_exit(&mut self) -> Option<std::sync::mpsc::Receiver<()>> {
        let running = self.book.has_registered();
        let done = self.finish();
        running.then_some(done)
    }
}

/// Waits (a little, [`EXIT_WAIT`] in all) for the sessions [`PlaybackManager::stop_for_exit`]
/// stopped to report it, since the process ends right after.
pub fn wait_for_exit(stopping: Vec<std::sync::mpsc::Receiver<()>>) {
    if stopping.is_empty() {
        return;
    }
    tracing::info!("stopping playback before quitting");
    let deadline = Instant::now() + EXIT_WAIT;
    for done in stopping {
        if done
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .is_err()
        {
            tracing::warn!("playback didn't stop in time; the next launch reports it");
            return;
        }
    }
}

/// Dropped with the signed-in session (after `Services::end` on sign-out, an expired session or
/// switching accounts): the running sessions stop, if `end` didn't already, and report it in
/// the background.
impl Drop for PlaybackManager {
    fn drop(&mut self) {
        drop(self.finish());
    }
}

/// Remembers the volume and subtitle size for the next launch. The update merges into the
/// latest settings, so a store queued since launch (volume, a playback choice) isn't overwritten
/// with the launch copy; the write itself stays off the UI thread. Nothing to change writes
/// nothing, so a session ending at the same volume touches no file.
fn save_preferences(volume: f64, adjustments: Adjustments) {
    let scale = Some(adjustments.subtitle_scale).filter(|&scale| scale != 1.);
    let position = Some(adjustments.subtitle_position).filter(|&position| position != Adjustments::BOTTOM);
    let config = Config::load();
    if config.volume == Some(volume) && config.subtitle_scale == scale && config.subtitle_position == position {
        return;
    }
    Config::update_store(|config| {
        config.volume = Some(volume);
        config.subtitle_scale = scale;
        config.subtitle_position = position;
    });
}

/// Playing, and the controls: these may go to a SyncPlay group or a cast instead of the local
/// player.
impl Services {
    /// A control from the player UI (or remote control). In a SyncPlay group, pause, seek and
    /// stop are requests to the group, which then commands every member; while casting they go
    /// to the TV. Stop with no session to send it to (waiting to reconnect, or the next one
    /// still loading) stops that instead.
    pub fn control(&mut self, command: UiCommand) {
        let stop = matches!(command, UiCommand::Stop);
        if stop {
            // A local or remote stop ends whatever remote control asked to play: a request
            // whose items are still arriving mustn't start after it, whichever output (cast,
            // SyncPlay group, local session or none) the stop goes to.
            self.remote.cancel_pending();
            self.playback.drop_end_timer();
        }
        if self.is_casting() {
            self.cast_control(command);
            return;
        }
        let Some(state) = self.playback.current() else {
            if stop {
                self.stop_playback();
            }
            return;
        };
        if state.group_item.is_some()
            && let Some(request) = state.group_request(&command)
        {
            self.group_request(request);
            return;
        }
        state.send(command);
        if stop {
            self.playback.note_stop();
        }
    }

    /// Stops the current session, if any, or a pending reconnect (closing the player). Also
    /// cancels a remote play whose items are still arriving: it mustn't start after the stop.
    pub fn stop_playback(&mut self) {
        self.remote.cancel_pending();
        if self.playback.stop() {
            self.events.push(AppEvent::PlaybackEnded);
        }
    }

    pub fn play(&mut self, item: &BaseItemDto, options: PlayOptions) {
        self.play_fenced(item, options, true);
    }

    fn play_fenced(&mut self, item: &BaseItemDto, options: PlayOptions, fence: bool) {
        if fence {
            self.remote.cancel_pending();
        }
        if self.is_casting() {
            self.cast_play(std::slice::from_ref(item), &options);
            return;
        }
        // Playing the queue's next item moves the queue on; playing anything else drops it.
        self.playback.advance_queue(item, &options);
        self.play_now(item, options);
    }

    /// Plays an item from its resume point, with default tracks (e.g. the next episode).
    pub fn play_from_resume(&mut self, item: &BaseItemDto) {
        self.play_fenced(item, resume_options(item), true);
    }

    /// [`Self::play_from_resume`] without the remote fence, for a remote client's own skip.
    fn play_from_resume_unfenced(&mut self, item: &BaseItemDto) {
        self.play_fenced(item, resume_options(item), false);
    }

    /// Plays `items` in order: the first now, the rest as a queue.
    pub fn play_all(&mut self, items: Vec<BaseItemDto>) {
        self.play_all_with(items, PlayOptions::default());
    }

    /// Plays the first of `items` from its resume point and the rest after it, as *Play from
    /// here* on an episode of a season or an entry of a playlist.
    pub fn play_from_here(&mut self, items: Vec<BaseItemDto>) {
        let Some(first) = items.first() else { return };
        let options = resume_options(first);
        self.play_all_with(items, options);
    }

    /// Plays `items` in order, the first with `options`. A SyncPlay group gets them as its
    /// new queue instead, from the start; a cast plays them on the TV.
    pub fn play_all_with(&mut self, items: Vec<BaseItemDto>, options: PlayOptions) {
        // Something played here outranks a remote play still fetching its items.
        self.remote.cancel_pending();
        self.place_all(items, options);
    }

    /// [`Self::play_all_with`] without the fence: what a remote play places once its items
    /// arrived, so the requests sent right behind it still follow it.
    pub fn place_all(&mut self, items: Vec<BaseItemDto>, options: PlayOptions) {
        if self.is_casting() {
            self.cast_play(&items, &options);
            return;
        }
        let mut items = VecDeque::from(items);
        let Some(first) = items.pop_front() else { return };
        if self.in_group() {
            let mut all = vec![first];
            all.extend(items);
            self.group_start_items(&all);
            return;
        }
        self.playback.queue.start(items);
        self.play_now(&first, options);
    }

    /// Adds `items` to the queue: right after the playing item with `next`, otherwise at the
    /// end. With nothing playing they play now.
    pub fn enqueue(&mut self, items: Vec<BaseItemDto>, next: bool) {
        self.remote.cancel_pending();
        self.enqueue_placed(items, next);
    }

    /// [`Self::enqueue`] without the fence, for a remote play's `PlayNext`/`PlayLast`.
    pub fn enqueue_placed(&mut self, items: Vec<BaseItemDto>, next: bool) {
        if self.is_casting() {
            self.cast_enqueue(&items, next);
            return;
        }
        if self.in_group() {
            self.group_enqueue(&items, next);
            return;
        }
        let playback = &mut self.playback;
        // A reconnect that waits is the playback going on: its queue is the one to add to.
        if !playback.active && playback.reconnect.is_none() {
            self.place_all(items, PlayOptions::default());
            return;
        }
        let was_next = playback.next_id();
        if next {
            playback.queue.push_next(items);
        } else {
            playback.queue.push_last(items);
        }
        // The queue takes the place of the next episode for the up-next card and autoplay, and
        // a new next item undoes dismissing the card: the dismissal was for the one before.
        playback.refresh_next(true);
        if playback.next_id() != was_next
            && let Some(state) = &mut playback.now_playing
        {
            state.next_cancelled = false;
        }
    }

    /// Whether the local queue is what plays: not a SyncPlay group's queue and not a TV's. Only
    /// then is what it played before the playing item the one Previous goes back to.
    fn solo_playback(&self) -> bool {
        !self.in_group() && !self.is_casting()
    }

    /// [`PlaybackManager::refresh_next`] for the state of the group and the cast now.
    pub fn refresh_next(&mut self) {
        let solo = self.solo_playback();
        self.playback.refresh_next(solo);
    }

    /// Sets what the queue does at the end of an item (the panel's repeat button, or remote
    /// control). In a SyncPlay group it's the group's, set on the server; while casting it's the
    /// TV's, which has no such control.
    pub fn set_repeat(&mut self, mode: RepeatMode) {
        if self.is_casting() {
            return;
        }
        if self.in_group() {
            self.syncplay.set_repeat(mode);
            return;
        }
        self.playback.queue.repeat = mode;
        self.queue_modes_changed();
    }

    /// Off, all, one.
    pub fn cycle_repeat(&mut self) {
        let next = if self.in_group() {
            self.syncplay.repeat_mode().next()
        } else {
            self.playback.queue.repeat.next()
        };
        self.set_repeat(next);
    }

    /// Shuffles what's queued, or puts it back in order (the panel's shuffle button, or remote
    /// control). A group's and a cast's, as [`Services::set_repeat`].
    pub fn set_shuffle(&mut self, on: bool) {
        if self.is_casting() {
            return;
        }
        if self.in_group() {
            self.syncplay.set_shuffle(on);
            return;
        }
        self.playback.queue.set_shuffle(on);
        self.queue_modes_changed();
    }

    pub fn toggle_shuffle(&mut self) {
        let on = !self.playback.queue.is_shuffled();
        self.set_shuffle(on);
    }

    /// The modes changed: the session reports them, and the up-next card follows the new order.
    fn queue_modes_changed(&mut self) {
        let (repeat, order) = self.playback.queue.modes();
        if let Some(state) = self.playback.current() {
            state.send(UiCommand::SetQueueModes(repeat, order));
        }
        self.refresh_next();
    }

    /// Takes the queue's entry at `index` out, from the player's queue panel.
    pub fn queue_remove(&mut self, index: usize) {
        if self.playback.queue.remove(index).is_some() {
            self.refresh_next();
        }
    }

    /// Moves the queue's entry at `index` up (`-1`) or down (`1`). Returns where it went.
    pub fn queue_move(&mut self, index: usize, by: isize) -> Option<usize> {
        let to = self.playback.queue.move_entry(index, by)?;
        self.refresh_next();
        Some(to)
    }

    /// The running session playing to its end, as the session reports it, for tests of what
    /// follows. Returns the item a new session was started for, if one was.
    #[cfg(any(test, feature = "test-support"))]
    pub fn end_for_test(&mut self) -> Option<String> {
        self.end_with_for_test(PlayOptions::default())
    }

    /// As [`Services::end_for_test`], for a session that was started with `options`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn end_with_for_test(&mut self, options: PlayOptions) -> Option<String> {
        self.end_session_for_test(Ok(Ended::Finished), options)
    }

    #[cfg(any(test, feature = "test-support"))]
    fn end_session_for_test(&mut self, result: Result<Ended, PlaybackError>, options: PlayOptions) -> Option<String> {
        let state = self.playback.now_playing()?;
        let generation = self.playback.generation();
        let (commands, _) = mpsc::unbounded_channel();
        let (_, updates) = task::channel(&self.playback.wake);
        let (_, semantic) = task::channel(&self.playback.wake);
        let updates = self.playback.book.fenced_subscription(generation, updates);
        let semantic = self.playback.book.fenced_subscription(generation, semantic);
        let running = Running {
            generation,
            item: state.item.clone(),
            attempt: 0,
            options,
            updates,
            semantic,
            commands,
            volume: self.playback.volume,
            muted: false,
            adjustments: Adjustments::default(),
            mpv: true,
            autoplay: true,
            skip_actions: SkipActions::default(),
            resumed_from: None,
        };
        if self.playback.book.with_mut(generation, |_| ()).is_none() {
            assert!(self.playback.book.register(generation, running));
        }
        self.session_ended(generation, result);
        (self.playback.generation() != generation)
            .then(|| self.playback.started.as_ref().map(|item| item.id.clone()))
            .flatten()
    }

    /// The running session's stream dropping, which waits to reconnect.
    #[cfg(any(test, feature = "test-support"))]
    pub fn lose_for_test(&mut self) {
        let lost = Ended::Lost {
            position: Ticks::from(Duration::from_secs(60)),
            message: "the test dropped it".into(),
            crashed: false,
        };
        self.end_session_for_test(Ok(lost), PlayOptions::default());
    }

    /// An event from the running session's player, as the session forwards it: the raw update,
    /// plus the core-typed semantic event for the transport-state subset the app now consumes on
    /// the semantic channel (mirroring `run_session`'s two sends; volume and cues stay raw).
    #[cfg(any(test, feature = "test-support"))]
    pub fn player_event_for_test(&mut self, event: PlayerEvent) {
        let generation = self.playback.generation();
        self.on_session_update(generation, SessionUpdate::Player(event.clone()));
        let semantic = match &event {
            PlayerEvent::FileLoaded => Some(PlaybackEvent::FileLoaded),
            PlayerEvent::Position(position) => Some(PlaybackEvent::Position(*position)),
            PlayerEvent::Duration(duration) => Some(PlaybackEvent::Duration(*duration)),
            PlayerEvent::Paused(paused) => Some(PlaybackEvent::Paused(*paused)),
            PlayerEvent::Muted(muted) => Some(PlaybackEvent::Muted(*muted)),
            PlayerEvent::Restarted => Some(PlaybackEvent::Restarted),
            _ => None,
        };
        if let Some(event) = semantic {
            self.on_session_update(generation, SessionUpdate::Semantic(event));
        }
    }

    /// A reconnect is waiting to start.
    #[cfg(any(test, feature = "test-support"))]
    pub fn reconnect_pending_for_test(&self) -> bool {
        self.playback.reconnect.is_some()
    }

    /// What the waiting reconnect starts with.
    #[cfg(any(test, feature = "test-support"))]
    pub fn reconnect_options_for_test(&self) -> Option<PlayOptions> {
        self.playback
            .reconnect
            .as_ref()
            .map(|reconnect| reconnect.options.clone())
    }

    /// The item the last session was started for, and what it was started with.
    #[cfg(any(test, feature = "test-support"))]
    pub fn last_started_for_test(&self) -> (Option<String>, Option<PlayOptions>) {
        let options = self
            .playback
            .book
            .generations()
            .into_iter()
            .rev()
            .find_map(|generation| {
                self.playback
                    .book
                    .with_mut(generation, |session| session.options.clone())
            });
        (self.playback.started.as_ref().map(|item| item.id.clone()), options)
    }

    /// Plays the queue's entry at `index` now. What's before it counts as played.
    pub fn queue_jump(&mut self, index: usize) {
        if self.is_casting() || self.in_group() {
            return;
        }
        let previous = self.playback.started.clone();
        let Some(item) = self.playback.queue.jump(index, previous.as_ref()) else {
            return;
        };
        self.remote.cancel_pending();
        self.play_now(&item, resume_options(&item));
    }

    /// Starts a session for `item` without touching the local queue (`play` moves that first).
    /// What loads the playing item again comes through here.
    pub fn play_now(&mut self, item: &BaseItemDto, options: PlayOptions) {
        if self.is_casting() {
            self.cast_play(std::slice::from_ref(item), &options);
            return;
        }
        // In a SyncPlay group, starting something means giving the group a new queue; the
        // server then has every member (this one included) load it.
        if options.group_item.is_none() && self.in_group() {
            let start = options.start.map(Ticks::from).unwrap_or_default();
            self.group_start_queue(item, start);
            return;
        }
        self.playback.start_session(item, options, 0);
    }

    /// Plays the next episode (or queued item, or movie of the collection) now; in a SyncPlay
    /// group, moves the group to the next entry of its queue.
    pub fn play_next(&mut self) {
        self.play_next_fenced(true);
    }

    /// Remote control's Next: it belongs to the same client's pending PlayNow, so it mustn't
    /// fence that request while its items are still arriving.
    pub fn play_next_unfenced(&mut self) {
        self.play_next_fenced(false);
    }

    fn play_next_fenced(&mut self, fence: bool) {
        // Skipping is a choice made here and now: a remote play still fetching its items is
        // stale and mustn't start over or after it.
        if fence {
            self.remote.cancel_pending();
        }
        if self.is_casting() {
            self.cast_skip(true);
            return;
        }
        // The group's queue moves on, for everyone; the series' next episode would replace it.
        if self.in_group() {
            self.group_skip(true);
            return;
        }
        if let Some(next) = self.playback.now_playing().and_then(|state| state.next.clone()) {
            if fence {
                self.play_from_resume(&next);
            } else {
                self.play_from_resume_unfenced(&next);
            }
        }
    }

    /// Plays the previous item from its resume point: what the queue played before this one,
    /// keeping the queue (this item is next again), or else the previous episode (or movie of
    /// the collection). In a SyncPlay group, moves the group to the previous entry of its queue.
    pub fn play_previous(&mut self) {
        self.play_previous_fenced(true);
    }

    /// Remote control's Previous, unfenced for the same reason as [`Self::play_next_unfenced`].
    pub fn play_previous_unfenced(&mut self) {
        self.play_previous_fenced(false);
    }

    fn play_previous_fenced(&mut self, fence: bool) {
        // As play_next: a remote play still on its way is stale once the user skips.
        if fence {
            self.remote.cancel_pending();
        }
        if self.is_casting() {
            self.cast_skip(false);
            return;
        }
        if self.in_group() {
            self.group_skip(false);
            return;
        }
        if let Some(current) = self.playback.started.clone()
            && let Some(previous) = self.playback.queue.step_back(&current)
        {
            self.refresh_next();
            self.play_now(&previous, resume_options(&previous));
            return;
        }
        if let Some(previous) = self.playback.now_playing().and_then(|state| state.previous.clone()) {
            if fence {
                self.play_from_resume(&previous);
            } else {
                self.play_from_resume_unfenced(&previous);
            }
        }
    }

    /// Whether [`Self::play_next`] (`forward`) or [`Self::play_previous`] has somewhere to go, which
    /// is what the player's Next and Previous buttons show on. In a SyncPlay group that is an entry
    /// of the group's queue, as those two move it; otherwise the series' neighbouring episode (or
    /// collection movie, or queued item) of the item playing.
    pub fn can_skip(&self, forward: bool) -> bool {
        if self.in_group() {
            return self.group_can_skip(forward);
        }
        self.playback.now_playing().is_some_and(|state| {
            if forward {
                state.next.is_some()
            } else {
                state.previous.is_some()
            }
        })
    }

    /// Plays from the beginning instead of the resume point.
    pub fn start_over(&mut self) {
        let Some(state) = self.playback.now_playing.as_mut() else {
            return;
        };
        state.resumed_from = None;
        self.control(UiCommand::SeekTo(Duration::ZERO));
    }

    /// Switches the audio track. A transcode carries only the chosen track, so it restarts
    /// at the current position.
    pub fn change_audio(&mut self, index: i32) {
        if self.is_casting() {
            self.cast_control(UiCommand::Audio(index));
            return;
        }
        let Some(state) = self.playback.now_playing.as_mut() else {
            return;
        };
        if state.audio == Some(index) {
            // Still an explicit choice: report it from now on, without restarting. A transcode
            // takes the same idempotent command to report the index it already carries.
            state.stream.language_overrides.audio = false;
            state.send(UiCommand::Audio(index));
            return;
        }
        state.audio = Some(index);
        state.stream.language_overrides.audio = false;
        if state.is_transcoding() {
            self.restart();
        } else {
            state.send(UiCommand::Audio(index));
        }
    }

    /// Switches subtitles. A transcode restarts if a burned-in subtitle has to go, or the new
    /// one has to be burned in.
    pub fn change_subtitle(&mut self, choice: SubtitleChoice) {
        if self.is_casting() {
            self.cast_control(UiCommand::Subtitle(choice));
            return;
        }
        let Some(state) = self.playback.now_playing.as_mut() else {
            return;
        };
        if state.subtitle == choice {
            // Still an explicit choice: report it from now on, without restarting.
            state.stream.language_overrides.subtitle = false;
            state.send(UiCommand::Subtitle(choice));
            return;
        }
        state.subtitle = choice;
        state.stream.language_overrides.subtitle = false;
        // The same track can't be both.
        if let SubtitleChoice::Stream(index) = choice
            && state.secondary_subtitle == Some(index)
        {
            state.secondary_subtitle = None;
            state.send(UiCommand::SetSecondarySubtitle(None));
        }
        let as_file = match choice {
            SubtitleChoice::Stream(index) => state.stream.subtitle_files.contains(&index),
            SubtitleChoice::Off | SubtitleChoice::Auto => true,
        };
        if state.is_transcoding() && (state.stream.burned_subtitle.is_some() || !as_file) {
            self.restart();
        } else {
            state.send(UiCommand::Subtitle(choice));
        }
    }

    /// Takes in a subtitle the server downloaded for `item_id`, if that still plays: `sources`
    /// are the item's versions as the server lists them now. Direct play loads it into mpv
    /// and selects it with no restart; a transcode restarts with it chosen, as any switch to a
    /// subtitle the stream doesn't carry does. Returns whether it was taken in.
    pub fn add_downloaded_subtitle(&mut self, item_id: &str, sources: &[MediaSourceInfo]) -> bool {
        self.add_subtitle(item_id, sources, None)
    }

    /// Takes in a subtitle LAPSE corrected for `item_id`, if that still plays. `sources` are the
    /// item's versions as the server lists them after the rescan. With *Select corrected subtitle
    /// automatically* off (the config's `subtitle_sync_auto_select`), the current track and
    /// session are left alone and this still reports the sync as taken in. Otherwise it selects
    /// the corrected track on the playing version, reloading at the current position if the
    /// updated streams cannot be mapped to the files already loaded in the player. With *Reset
    /// manual subtitle delay after sync* on (the default), the delay is cleared first, since it
    /// made up for the old file's timing; audio delay is always kept.
    pub fn apply_synced_subtitle(&mut self, item_id: &str, sources: &[MediaSourceInfo], output_path: &str) -> bool {
        let config = Config::load();
        if !config.subtitle_sync_auto_select() {
            return true;
        }
        if self.is_casting() || self.in_group() {
            return false;
        }
        let Some((source_id, transcoding, paused, options)) = self
            .playback
            .now_playing()
            .filter(|state| state.item.id == item_id && !state.stream.from_disk && state.group_item.is_none())
            .map(|state| {
                (
                    state.source.id.clone(),
                    state.is_transcoding(),
                    state.paused,
                    state.track_options(),
                )
            })
        else {
            return false;
        };
        let Some(track) = sources
            .iter()
            .find(|source| source.id == source_id)
            .and_then(|source| tracks::external_subtitle(source, output_path))
        else {
            return false;
        };
        // Any manual delay made up for the old file's timing; the corrected one needs none. A
        // reload starts the next session without it, and adding the file in place clears it now.
        // The setting keeps it instead, for a viewer who wants the new file at the old offset.
        if config.subtitle_sync_reset_delay()
            && let Some(adjustments) = self.playback.now_playing().map(|state| Adjustments {
                subtitle_delay: 0.,
                ..state.adjustments
            })
        {
            self.adjust(adjustments);
        }
        let options = PlayOptions {
            subtitle: SubtitleChoice::Stream(track.index),
            start_paused: paused,
            ..options
        };
        if transcoding || !self.add_subtitle(item_id, sources, Some(output_path)) {
            self.remap_secondary_for_reload(item_id, sources);
            self.reload(options);
        }
        true
    }

    /// The reload path does not go through [`Services::add_subtitle`], so it follows the second
    /// subtitle by file itself before the new session carries the choice over.
    fn remap_secondary_for_reload(&mut self, item_id: &str, sources: &[MediaSourceInfo]) {
        let Some(state) = self.playback.now_playing_mut().filter(|state| state.item.id == item_id) else {
            return;
        };
        let Some(new) = sources.iter().find(|source| source.id == state.source.id) else {
            return;
        };
        let old_files = state.stream.subtitle_files.clone();
        let previous = state.secondary_subtitle;
        let remapped = previous.and_then(|secondary| {
            let old = old_files.iter().find_map(|&index| {
                (index == secondary)
                    .then(|| state.source.media_streams.iter().find(|stream| stream.index == index))
                    .flatten()
            })?;
            new.media_streams
                .iter()
                .find(|stream| stream.kind == MediaStreamType::Subtitle && subtitle_key(stream) == subtitle_key(old))
                .map(|stream| stream.index)
        });
        state.secondary_subtitle = remapped;
    }

    fn add_subtitle(&mut self, item_id: &str, sources: &[MediaSourceInfo], expected_path: Option<&str>) -> bool {
        if self.is_casting() {
            return false;
        }
        let client = self.session.client.clone();
        let Some(state) = self
            .playback
            .now_playing
            .as_mut()
            .filter(|state| state.item.id == item_id)
        else {
            return false;
        };
        let Some(new) = sources.iter().find(|source| source.id == state.source.id) else {
            return false;
        };
        let old_files = state.stream.subtitle_files.clone();
        let Some((added, files)) = added_subtitle(&state.source, &old_files, new, expected_path) else {
            return false;
        };
        let index = added.index;
        state.stream.language_overrides.subtitle = false;
        // Adding one beside the others can move their indexes: follow the second subtitle by
        // its file to wherever it is now, or drop it if the refresh lost it.
        let previous_secondary = state.secondary_subtitle;
        let secondary = previous_secondary.and_then(|secondary| {
            let remapped = old_files
                .iter()
                .position(|&file| file == secondary)
                .and_then(|at| files.get(at).copied())
                .unwrap_or(secondary);
            new.media_streams
                .iter()
                .any(|stream| stream.index == remapped && stream.kind == MediaStreamType::Subtitle)
                .then_some(remapped)
        });
        state.secondary_subtitle = secondary;
        if state.is_transcoding() {
            state.source = new.clone();
            state.subtitle = SubtitleChoice::Stream(index);
            self.restart();
            return true;
        }
        let command = UiCommand::AddSubtitle(Box::new(AddedSubtitle {
            index,
            url: client.subtitle_url(item_id, &new.id, added),
            title: added.display_title.clone().unwrap_or_else(|| "External".into()),
            language: added.language.clone(),
            source: new.clone(),
            files: files.clone(),
        }));
        state.source = new.clone();
        state.stream.subtitle_files = files;
        state.subtitle = SubtitleChoice::Stream(index);
        state.send(command);
        if secondary != previous_secondary {
            // After the file is in, so the session has the new track list to look it up in.
            state.send(UiCommand::SetSecondarySubtitle(secondary));
        }
        true
    }

    /// Shows a second text track (a stream index) with the first, or none. mpv draws it at the
    /// top; a transcode only has the tracks the server sends as files.
    pub fn change_secondary_subtitle(&mut self, index: Option<i32>) {
        if self.is_casting() {
            return;
        }
        let Some(state) = self.playback.now_playing.as_mut() else {
            return;
        };
        if !state.mpv || state.secondary_subtitle == index {
            return;
        }
        state.secondary_subtitle = index;
        state.send(UiCommand::SetSecondarySubtitle(index));
    }

    /// Sets how the picture fills the window (the player's menu and key). Not on a TV.
    pub fn set_aspect(&mut self, aspect: Aspect) {
        if self.is_casting() {
            return;
        }
        let Some(state) = self.playback.now_playing.as_mut() else {
            return;
        };
        if state.aspect == aspect {
            return;
        }
        state.aspect = aspect;
        state.send(UiCommand::SetAspect(aspect));
    }

    /// Steps one frame forward or back, while paused (the keys `.` and `,`). Not in a SyncPlay
    /// group, where the position is the group's, nor on a TV or without mpv.
    pub fn frame_step(&mut self, forward: bool) {
        if self.is_casting() {
            return;
        }
        let Some(state) = self.playback.current() else {
            return;
        };
        if state.mpv && state.paused && state.group_item.is_none() {
            state.send(UiCommand::FrameStep(forward));
        }
    }

    /// Sets the loop's start, then its end, then clears it (the key `L`). The same limits as
    /// [`Services::frame_step`]: a loop jumps back on its own, which the group wouldn't follow.
    pub fn cycle_ab_loop(&mut self) {
        if self.is_casting() {
            return;
        }
        let Some(state) = self.playback.now_playing.as_ref() else {
            return;
        };
        if !state.mpv || state.group_item.is_some() || !self.playback.book.is_current(state.session) {
            return;
        }
        let Some(state) = self.playback.now_playing.as_mut() else {
            return;
        };
        state.ab_loop = state.ab_loop.next(state.position_now());
        state.send(UiCommand::CycleAbLoop);
    }

    /// Turns mpv's deinterlacing on or off (the player's menu). mpv only, and not on a TV.
    pub fn set_deinterlace(&mut self, on: bool) {
        if self.is_casting() {
            return;
        }
        let Some(state) = self.playback.now_playing.as_mut() else {
            return;
        };
        if !state.mpv || state.deinterlace == on {
            return;
        }
        state.deinterlace = on;
        state.deinterlace_chosen = true;
        state.send(UiCommand::SetDeinterlace(on));
    }

    /// Applies changes from the settings menu. Speed stays at normal in a SyncPlay group,
    /// whose drift correction uses it.
    pub fn adjust(&mut self, adjustments: Adjustments) {
        let Some(state) = self.playback.now_playing.as_mut() else {
            return;
        };
        let mut new = adjustments.clamped();
        if state.group_item.is_some() {
            new.speed = 1.;
        }
        let old = state.adjustments;
        if new == old {
            return;
        }
        state.adjustments = new;
        let changes = [
            (new.speed != old.speed).then_some(UiCommand::SetSpeed(new.speed)),
            (new.subtitle_delay != old.subtitle_delay).then_some(UiCommand::SetSubtitleDelay(new.subtitle_delay)),
            (new.audio_delay != old.audio_delay).then_some(UiCommand::SetAudioDelay(new.audio_delay)),
            (new.subtitle_scale != old.subtitle_scale).then_some(UiCommand::SetSubtitleScale(new.subtitle_scale)),
            (new.subtitle_position != old.subtitle_position)
                .then_some(UiCommand::SetSubtitlePosition(new.subtitle_position)),
        ];
        for command in changes.into_iter().flatten() {
            state.send(command);
        }
        self.playback.adjustments = new;
    }

    /// The window couldn't import the player's GPU frames (`Video::import_failed`): plays on
    /// from here with software frames, which always show, and keeps to them for the rest of the
    /// sign-in, since the import would fail again.
    pub fn fall_back_to_pixels(&mut self) {
        if self.playback.video_import == VideoImport::Pixels {
            return;
        }
        tracing::warn!("video: switching to software frames");
        self.playback.set_video_import(VideoImport::Pixels);
        self.restart();
    }

    /// Plays the same version again from the current position with the current tracks.
    fn restart(&mut self) {
        let Some(state) = self.playback.now_playing() else {
            return;
        };
        let options = PlayOptions {
            start: Some(state.position),
            picture: Some(state.picture()),
            ..state.track_options()
        };
        self.reload(options);
    }

    /// Loads the playing item again here only, e.g. in another version: at the current
    /// position, or `options.start`. In a SyncPlay group the others wait meanwhile
    /// (`SyncPlay::reload`), rather than the group getting a new queue as when something new is
    /// played.
    pub fn reload(&mut self, mut options: PlayOptions) {
        // Reloading here outranks a remote play still fetching its items.
        self.remote.cancel_pending();
        if self.is_casting() {
            self.cast_reload(options);
            return;
        }
        let Some(state) = self.playback.now_playing() else {
            return;
        };
        options.start = options.start.or(Some(state.position));
        options.continues = true;
        // The same file with other tracks still can't be decoded here; another version may be.
        if options.media_source_id.as_ref().is_none_or(|id| *id == state.source.id) {
            options.convert |= state.stream.converted;
        }
        if options.picture.is_none() {
            options.picture = Some(state.picture());
        }
        let item = state.item.clone();
        if state.group_item.is_some() {
            self.group_reload(&item, options);
        } else {
            // Not `play`: the queue stays as it is, whatever it holds.
            self.play_now(&item, options);
        }
    }

    /// Takes in what the sessions sent, and starts a reconnect that's due. From
    /// [`Services::tick`], so it goes on while the window is hidden.
    pub fn tick_playback(&mut self) {
        if let Some(volume) = platform::get().take_system_volume() {
            self.playback.system_volume_changed(volume);
        }
        for (generation, update) in self.playback.drain() {
            self.on_session_update(generation, update);
        }
        self.tick_sleep();
        if let Some(reconnect) = self.playback.reconnect_due() {
            let Reconnect {
                item, options, attempt, ..
            } = reconnect;
            self.playback.start_session(&item, options, attempt);
        }
    }

    /// Whether the player offers a sleep timer: not in a SyncPlay group, where the pause it
    /// makes would be every member's, and the end of an item is the server's to follow.
    pub fn sleep_timer_offered(&self) -> bool {
        !self.in_group()
            && !self
                .playback
                .now_playing()
                .is_some_and(|state| state.group_item.is_some())
    }

    /// Fires the sleep timer when it's due: pauses (so the position is reported and kept) and holds
    /// autoplay of what comes after this item. A timer with nothing playing or on its way is
    /// dropped, and so is one in a SyncPlay group, where a pause is every member's. One that
    /// comes due between sessions (a reconnect waits, the next item loads) waits for the next.
    fn tick_sleep(&mut self) {
        if self.playback.sleep.is_none() {
            return;
        }
        if !self.sleep_timer_offered()
            || (!self.playback.active && self.playback.reconnect.is_none() && self.playback.now_playing.is_none())
        {
            self.playback.sleep = None;
            return;
        }
        let Some(SleepTimer::In(due)) = self.playback.sleep else {
            return;
        };
        let now = Instant::now();
        if now < due {
            self.playback.wake.after(due - now);
            return;
        }
        // The pause goes to a live session, or to the TV; with neither it would be dropped.
        if !self.is_casting() && self.playback.current().is_none() {
            return;
        }
        self.playback.sleep = None;
        if let Some(state) = self.playback.now_playing_mut() {
            state.autoplay = false;
        }
        self.control(UiCommand::SetPause(true));
        self.toast(Toast::info(tr!("player-sleep-paused")));
    }

    fn on_session_update(&mut self, generation: u64, update: SessionUpdate) {
        let solo = self.solo_playback();
        let playback = &mut self.playback;
        match update {
            SessionUpdate::Started {
                source,
                video,
                audio,
                subtitle,
                stream,
                picture,
            } => {
                // Construction and assignment share the ownership commit, so a replaced or
                // unregistered session's player never shows.
                let playthrough = playback.playthrough;
                let book = &playback.book;
                let queue = &playback.queue;
                let now_playing = &mut playback.now_playing;
                if book
                    .commit_with_current(generation, move |running| {
                        let state = NowPlaying {
                            session: generation,
                            playthrough,
                            item: running.item.clone(),
                            source: *source,
                            video,
                            position: Duration::ZERO,
                            position_at: Instant::now(),
                            position_known: false,
                            duration: None,
                            paused: false,
                            loading: true,
                            audio,
                            subtitle,
                            secondary_subtitle: picture.secondary_subtitle,
                            mpv: running.mpv,
                            aspect: picture.aspect,
                            deinterlace: picture.deinterlace,
                            deinterlace_chosen: picture.deinterlace_chosen,
                            ab_loop: picture.ab_loop,
                            volume: running.volume,
                            muted: running.muted,
                            adjustments: running.adjustments,
                            versions: Vec::new(),
                            trickplay: TrickplayTiles::new(),
                            // What the local queue played, for a solo session only.
                            previous: queue
                                .last_played()
                                .filter(|_| solo && running.options.group_item.is_none())
                                .cloned(),
                            neighbour_previous: None,
                            // Read when the session starts, not when it was asked for: a remote play
                            // next or last queued while it was loading counts too.
                            next: queue.front().cloned(),
                            next_queued: !queue.is_empty(),
                            following: None,
                            following_in_collection: false,
                            next_cancelled: false,
                            autoplay: running.autoplay,
                            chapters: Vec::new(),
                            segments: Vec::new(),
                            skip_actions: running.skip_actions,
                            stream,
                            player_stats: None,
                            group_item: running.options.group_item.clone(),
                            resumed_from: running.resumed_from,
                            restarts: 0,
                            cues: Cues::default(),
                            cues_changed: 0,
                            commands: PlayerCommands(book.fenced_sender(generation, running.commands.clone())),
                        };
                        *now_playing = Some(state);
                    })
                    .is_err()
                {
                    return;
                }
                // Only a successful commit produces the shell's start side effects.
                self.events.push(AppEvent::PlaybackStarted);
                self.group_playback_started();
            }
            SessionUpdate::Details(details) => {
                // Items queued since the start (remote control) count too.
                let queued = !playback.queue.is_empty();
                let played = playback.queue.last_played().cloned();
                let _ = playback.update_current(generation, |state| {
                    let played = played.filter(|_| solo && state.group_item.is_none());
                    state.apply_details(*details, queued, played.as_ref());
                });
            }
            SessionUpdate::Stats(stats) => {
                let _ = playback.update_current(generation, |state| state.player_stats = Some(*stats));
            }
            SessionUpdate::Player(event) => {
                let book = &playback.book;
                let volume = &mut playback.volume;
                let muted = &mut playback.muted;
                let now_playing = &mut playback.now_playing;
                let _ = book.commit_if_current(generation, || {
                    match &event {
                        PlayerEvent::Volume(level)
                            if crate::config::platform_caps().volume_owner == VolumeOwner::Player =>
                        {
                            *volume = *level;
                        }
                        PlayerEvent::Muted(value) => *muted = *value,
                        _ => {}
                    }
                    // On Android the player's own volume stays at full: the system stream's
                    // volume is the player's.
                    if crate::config::platform_caps().volume_owner == VolumeOwner::SystemStream
                        && matches!(&event, PlayerEvent::Volume(_))
                    {
                        return;
                    }
                    if let Some(state) = now_playing.as_mut().filter(|state| state.session == generation) {
                        state.apply(&event);
                    }
                });
            }
            SessionUpdate::Semantic(event) => {
                // The core-typed transport-state subset, each field's only writer; volume and
                // cues stay on the raw Player arm above.
                let book = &playback.book;
                let now_playing = &mut playback.now_playing;
                let _ = book.commit_if_current(generation, || {
                    if let Some(state) = now_playing.as_mut().filter(|state| state.session == generation) {
                        state.apply_semantic(&event);
                    }
                });
            }
            SessionUpdate::Finished(result) => {
                let result = result.unwrap_or_else(|panic| {
                    // A session must not take the window down with it: its panic is a failed
                    // session, and the log holds why.
                    let reason = panic
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("(no message)");
                    tracing::error!("the playback session panicked: {reason}");
                    Err(PlaybackError::Message(tr!("player-session-failed")))
                });
                // The final-report decision crossed as one core-owned value; the shell derives
                // its app-typed result from the core fields here, at the receiving edge.
                let result = result.and_then(ended_from_finished);
                self.session_ended(generation, result);
            }
        }
    }

    /// The end of the session [`PlaybackManager::start_loading_for_test`] started, as a stop.
    #[cfg(any(test, feature = "test-support"))]
    pub fn end_loading_for_test(&mut self) {
        let current = self.playback.generation();
        self.session_ended(current, Ok(Ended::Stopped));
    }

    fn session_ended(&mut self, generation: u64, result: Result<Ended, PlaybackError>) {
        // Retire and take the value before any side effect, so duplicate completion is a no-op.
        // Slot ownership deliberately stays until the end handling below has finished.
        let running = match self.playback.book.retire(generation) {
            Retirement::Registered(running) => running,
            Retirement::Pending => {
                tracing::warn!(generation, "playback session finished before registration");
                return;
            }
            Retirement::Absent => return,
        };
        self.playback.save_preferences();
        // A downloaded file's playback writes its new watch state to the item's `item.json` on
        // its way out; the Downloads page's own copy follows.
        self.downloads.refresh_item(&running.item.id);
        // Watched state and resume points may have changed.
        self.user_data += 1;
        // A newer session took over (another item, version or episode); its player is
        // already showing. The retiring session still gets the side effects above and its own
        // release attempt, which cannot release the successor's slot.
        if !self.playback.book.is_current(generation) {
            self.playback.book.release(generation);
            return;
        }
        let stopped = self.playback.was_stopped(generation);
        let playback = &mut self.playback;
        playback.active = false;
        let result = settle(result, stopped);
        // The sleep timer's end of the item: nothing plays after it, whatever the queue and the
        // repeat mode would do. The queue stays as it was.
        let held = matches!(result, Ok(Ended::Finished)) && playback.hold_after_end(&running.item.id);
        // Whatever ends the playthrough ends the timer with it; a reconnect goes on with it.
        let lost = lost_disposition(running.options.group_item.is_some(), running.attempt);
        let goes_on = match &result {
            Ok(Ended::Lost { .. }) => lost.keeps_end_timer(),
            Ok(Ended::Undecodable { .. }) => true,
            _ => false,
        };
        if !goes_on {
            playback.drop_end_timer();
        }
        // What a reconnect keeps of the picture choices.
        let picture = playback.current().map(NowPlaying::picture);
        // Repeat one plays it again as it played, from its start.
        let replay = playback
            .current()
            .map(NowPlaying::track_options)
            .unwrap_or_else(|| PlayOptions {
                media_source_id: running.options.media_source_id.clone(),
                audio_stream_index: running.options.audio_stream_index,
                subtitle: running.options.subtitle,
                ..Default::default()
            });
        // The session's last state: what plays next, and the tracks a reconnect keeps.
        let last = playback
            .now_playing
            .take()
            .filter(|state| state.session == running.generation);
        let next = last.as_ref().and_then(|state| state.autoplay_next());
        let group_item = running.options.group_item.clone();
        match result {
            Ok(Ended::Finished) => {
                let disposition = finished_disposition(
                    group_item.as_deref(),
                    held,
                    || self.cast.owns_player(),
                    &mut self.playback.queue,
                    &running.item,
                    next,
                );
                match disposition {
                    // In a group, every member reports the end and the server moves the queue on
                    // (once); the next item then comes as a queue update.
                    FinishedDisposition::GroupFinished(group_item) => {
                        self.group_item_ended(&group_item);
                        self.events.push(AppEvent::PlaybackEnded);
                    }
                    FinishedDisposition::Replay => {
                        tracing::info!(item = %running.item.name, "repeating the item");
                        // Not `play`: the queue stays, even holding this item next. A remote play
                        // still fetching its items is stale now that playback moved on.
                        self.remote.cancel_pending();
                        self.play_now(&running.item, replay);
                    }
                    FinishedDisposition::Next(next) => {
                        tracing::info!(next = %next.name, "playing the next episode");
                        self.play_from_resume(&next);
                    }
                    // The queue is made again from what played, so the first of it plays without
                    // asking the queue to move on.
                    FinishedDisposition::Restart(first) => {
                        tracing::info!(first = %first.name, "repeating the queue");
                        self.remote.cancel_pending();
                        self.play_now(&first, PlayOptions::default());
                    }
                    // A cast/TV owns the player, so its page stays up.
                    FinishedDisposition::KeepPlayer => {}
                    FinishedDisposition::Ended => self.events.push(AppEvent::PlaybackEnded),
                }
            }
            Ok(Ended::Lost {
                position,
                message,
                crashed,
            }) => match lost {
                // Keep the player up and try again from where it stopped.
                LostDisposition::Reconnect(delay) => {
                    tracing::warn!(attempt = running.attempt, ?delay, "stream lost: {message}");
                    let notice = if crashed {
                        tr!("player-restarting")
                    } else {
                        tr!("player-reconnecting")
                    };
                    self.toast(Toast::info(notice));
                    let mut due = Deadline::default();
                    due.set(delay);
                    self.playback.reconnect = Some(Reconnect {
                        due,
                        item: running.item,
                        options: PlayOptions {
                            continues: true,
                            picture: picture.or_else(|| running.options.picture.clone()),
                            ..reconnect_options(running.options, position, last.as_ref())
                        },
                        attempt: running.attempt + 1,
                    });
                }
                LostDisposition::GiveUp => {
                    tracing::warn!("stream lost for good: {message}");
                    let error = if crashed {
                        tr!("player-crashing")
                    } else {
                        tr!("player-connection-lost")
                    };
                    self.toast(Toast::error(error));
                    // A group's item isn't reconnected (the group is waiting on this member); the
                    // member can't keep up, so it leaves rather than hold the others.
                    self.terminal_end(TerminalKind::Failed, group_item.as_deref());
                }
            },
            // The same file would fail again, so the server converts it from here on.
            Ok(Ended::Undecodable { position, message }) => {
                tracing::warn!("asking the server to convert the item: {message}");
                self.toast(Toast::info(tr!("player-converting")));
                let options = PlayOptions {
                    convert: true,
                    continues: true,
                    picture: picture.or_else(|| running.options.picture.clone()),
                    ..reconnect_options(running.options, position, last.as_ref())
                };
                self.playback.start_session(&running.item, options, running.attempt);
            }
            // The TV has the player: a handover, or a cast playing or starting (the stopped local
            // session's end can come after the user played something on the TV). Its page stays up.
            Ok(Ended::Stopped) => self.terminal_end(TerminalKind::Stopped, group_item.as_deref()),
            Err(err) => {
                let unauthorized = matches!(err, PlaybackError::Unauthorized);
                let message = match err {
                    PlaybackError::Unauthorized => describe_error(&jellyfin::Error::Unauthorized),
                    PlaybackError::Message(message) => message,
                };
                tracing::warn!("playback failed: {message}");
                // The toast goes first: a 401 ends the session on the next event, and the
                // toast is what says why playback stopped.
                self.toast(Toast::error(message));
                if unauthorized {
                    self.handle_error(&jellyfin::Error::Unauthorized);
                }
                // The group's item never started: this member would stay "buffering".
                self.terminal_end(TerminalKind::Failed, group_item.as_deref());
            }
        }
        // Release only after the end handling: replay/autoplay may already have claimed a newer
        // generation, and release_if_current deliberately leaves that newer owner alone.
        self.playback.book.release(generation);
    }
}

/// Plays `item` from its resume point, with the player offering to start over.
fn resume_options(item: &BaseItemDto) -> PlayOptions {
    let start = item
        .user_data
        .as_ref()
        .map(|d| d.playback_position_ticks)
        .filter(|t| t.0 > 0);
    let resumed = start.is_some();
    PlayOptions {
        start: start.map(Duration::from),
        resumed,
        ..Default::default()
    }
}

/// Why a session failed: a refused token ends the signed-in session like any other 401,
/// anything else is only a message to show.
#[derive(Debug)]
enum PlaybackError {
    Unauthorized,
    Message(String),
}

impl PlaybackError {
    fn message(&self) -> String {
        match self {
            Self::Unauthorized => describe_error(&jellyfin::Error::Unauthorized),
            Self::Message(message) => message.clone(),
        }
    }
}

impl std::fmt::Display for PlaybackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl From<String> for PlaybackError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

impl From<tabbyfin_core::CoreError> for PlaybackError {
    fn from(error: tabbyfin_core::CoreError) -> Self {
        if error.code == "unauthorized" {
            Self::Unauthorized
        } else {
            Self::Message(describe_core_error(&error))
        }
    }
}

/// Keeps a refused token typed so the session can end through [`Services::handle_error`].
fn playback_error(err: &jellyfin::Error) -> PlaybackError {
    if matches!(err, jellyfin::Error::Unauthorized) {
        PlaybackError::Unauthorized
    } else {
        PlaybackError::Message(describe_error(err))
    }
}

/// How a session ended without an error.
enum Ended {
    /// Played to the end.
    Finished,
    Stopped,
    /// The stream failed (or ended early) after playback had started, at `position`: likely
    /// the network, so worth retrying.
    Lost {
        position: Ticks,
        message: String,
        /// The player process crashed, rather than the stream failing.
        crashed: bool,
    },
    /// The device can't decode the file, at `position`: worth having the server convert it.
    Undecodable {
        position: Ticks,
        message: String,
    },
}

/// Adds the shell's existing error text and wire position to core's UI-independent classification.
/// A lost stream keeps its engine message and original `Ticks` (no lossy round-trip through
/// `Duration`); a clean early EOF keeps the existing fallback text.
fn ended_from_outcome(
    outcome: SessionOutcome,
    wire_position: Ticks,
    error: Option<String>,
) -> Result<Ended, PlaybackError> {
    match outcome {
        SessionOutcome::Finished => Ok(Ended::Finished),
        SessionOutcome::Stopped => Ok(Ended::Stopped),
        SessionOutcome::Lost { crashed, .. } => Ok(Ended::Lost {
            position: wire_position,
            message: error.unwrap_or_else(|| "the stream ended early".into()),
            crashed,
        }),
        SessionOutcome::Failed => Err(error.expect("core only classifies an existing error as failed").into()),
    }
}

/// A session that ended before its event loop ran: no start report went out, so core's
/// unstarted completion carries the outcome with no server stop due.
fn unstarted_finished(outcome: SessionOutcome) -> SessionFinished {
    let final_report = Reporting::default()
        .take_session_final(outcome, PlaybackReport::default())
        .expect("a fresh reporting takes its final report exactly once");
    SessionFinished {
        final_report,
        error: None,
        undecodable: false,
    }
}

/// The shell's app-typed result, derived from the core-owned finished payload at the receiving
/// edge: the final-report decision crossed the channel whole, so the [`Ended`] mapping happens
/// here rather than in the session task.
fn ended_from_finished(finished: SessionFinished) -> Result<Ended, PlaybackError> {
    let SessionFinished {
        final_report,
        error,
        undecodable,
    } = finished;
    let position = final_report.report().position;
    match (final_report.outcome(), error) {
        (SessionOutcome::Lost { .. } | SessionOutcome::Failed, Some(message)) if undecodable => {
            Ok(Ended::Undecodable { position, message })
        }
        (outcome, error) => ended_from_outcome(outcome, position, error),
    }
}

/// How a session's end counts: one the user stopped is a stop, whatever the stream was doing
/// when it quit. Without it a lost stream would reconnect, and the end of a file would play the
/// next episode, after the user had left.
fn settle(result: Result<Ended, PlaybackError>, stopped: bool) -> Result<Ended, PlaybackError> {
    result.map(|ended| {
        let outcome = match &ended {
            Ended::Finished => SessionOutcome::Finished,
            Ended::Stopped => SessionOutcome::Stopped,
            Ended::Lost { position, crashed, .. } => SessionOutcome::Lost {
                position: Duration::from(*position),
                crashed: *crashed,
            },
            Ended::Undecodable { position, .. } => SessionOutcome::Lost {
                position: Duration::from(*position),
                crashed: false,
            },
        };
        // Only the outcome crosses core; the original wire value survives unless a stop wins.
        match core_settle_session_outcome(outcome, stopped) {
            SessionOutcome::Stopped => Ended::Stopped,
            _ => ended,
        }
    })
}

/// What a reconnect after a lost stream plays: from `position`, on the version and tracks the
/// dying session `last` had. A track switched during playback (direct play only sends a
/// command) isn't in the options the session started with.
fn reconnect_options(options: PlayOptions, position: Ticks, last: Option<&NowPlaying>) -> PlayOptions {
    let last = last.map(|state| ReconnectTracks {
        media_source_id: state.source.id.clone(),
        audio_stream_index: state.audio,
        subtitle: state.subtitle,
        language_overrides: state.stream.language_overrides,
    });
    core_reconnect_options(options, Duration::from(position), last)
}

struct Channels {
    stop: oneshot::Receiver<()>,
    updates: task::Sender<SessionUpdate>,
    /// The core-typed semantic events, sent right after each `PlaybackEventQueue::push`.
    semantic: task::Sender<PlaybackEvent>,
    commands: mpsc::UnboundedReceiver<UiCommand>,
    fence: FencedSender<Running, UiCommand>,
}

/// The item as mpv's window title and the shell's now-playing line show it.
pub fn title(item: &BaseItemDto) -> String {
    match (item.kind, &item.series_name) {
        (BaseItemKind::Episode, Some(series)) => {
            let label = tabbyfin_i18n::item_text::episode_label(item);
            format!("{series} {label} - {}", item.name)
        }
        _ => item.name.clone(),
    }
}

/// How an external subtitle is told from the others when the server's list of streams is read
/// again: by its file, or by its labels when it has none (a downloaded copy's).
fn subtitle_key(stream: &MediaStream) -> (Option<&str>, Option<&str>, Option<&str>, Option<&str>) {
    match stream.path.as_deref() {
        Some(path) => (Some(path), None, None, None),
        None => (
            None,
            stream.display_title.as_deref(),
            stream.language.as_deref(),
            stream.codec.as_deref(),
        ),
    }
}

/// The external subtitle `new` has that `old` didn't, and `files` (the externals in mpv's
/// order) renumbered for `new`, with the new one last. Adding a subtitle file can move the
/// others' indexes, so they're matched by [`subtitle_key`] rather than by index. `expected_path`
/// asks for that exact file to be the one added (the synced sidecar); `None` takes whatever
/// appeared. `None` when nothing was added.
fn added_subtitle<'a>(
    old: &MediaSourceInfo,
    old_files: &[i32],
    new: &'a MediaSourceInfo,
    expected_path: Option<&str>,
) -> Option<(&'a MediaStream, Vec<i32>)> {
    let mut unmatched: Vec<&MediaStream> = new
        .media_streams
        .iter()
        .filter(|s| s.kind == MediaStreamType::Subtitle && s.is_external_file())
        .collect();
    let mut files = Vec::with_capacity(old_files.len() + 1);
    for stream in old_files
        .iter()
        .filter_map(|&index| old.media_streams.iter().find(|s| s.index == index))
    {
        let at = unmatched.iter().position(|s| subtitle_key(s) == subtitle_key(stream))?;
        files.push(unmatched.remove(at).index);
    }
    let added = *unmatched.first()?;
    if expected_path.is_some_and(|path| unmatched.len() != 1 || added.path.as_deref() != Some(path)) {
        return None;
    }
    files.push(added.index);
    Some((added, files))
}

/// mpv's id for the subtitle with Jellyfin stream `index`. A transcode has only the tracks sent as
/// files, in the order they were added.
fn subtitle_track(source: &MediaSourceInfo, stream: &StreamInfo, index: i32) -> Option<usize> {
    if stream.method == PlayMethod::Transcode {
        stream.subtitle_files.iter().position(|&i| i == index).map(|i| i + 1)
    } else {
        mpv_subtitle_id(source, &stream.subtitle_files, index)
    }
}

/// The downloaded copy of `item`, when the account has one and the version asked for is the
/// one that was downloaded. The lookup reads the disk, so it goes to a blocking thread.
async fn local_media(
    account: &str,
    item: &BaseItemDto,
    media_source_id: Option<&str>,
) -> Option<crate::downloads::LocalMedia> {
    let (account, item_id) = (account.to_owned(), item.id.clone());
    let local = tokio::task::spawn_blocking(move || crate::downloads::find_local(&account, &item_id))
        .await
        .unwrap_or_else(|err| {
            tracing::warn!("couldn't look for a downloaded copy: {err}");
            None
        })?;
    match media_source_id {
        Some(id) if id != local.source.id => None,
        _ => Some(local),
    }
}

/// Subtitles mpv loads as separate files: external ones when direct playing; when
/// transcoding, those the server sends as files (embedded text subtitles included).
fn subtitle_files(
    client: &Client,
    item_id: &str,
    source: &MediaSourceInfo,
    method: PlayMethod,
) -> Vec<(MediaStream, Url)> {
    source
        .media_streams
        .iter()
        .filter(|s| s.kind == MediaStreamType::Subtitle)
        .filter_map(|stream| {
            let url = match method {
                PlayMethod::DirectPlay if stream.is_external_file() => client.subtitle_url(item_id, &source.id, stream),
                PlayMethod::Transcode if stream.delivery_method.as_deref() == Some("External") => {
                    match client.transcode_url(stream.delivery_url.as_deref()?) {
                        Ok(url) => url,
                        Err(err) => {
                            tracing::warn!(index = stream.index, "leaving out a subtitle: {err}");
                            return None;
                        }
                    }
                }
                _ => return None,
            };
            Some((stream.clone(), url))
        })
        .collect()
}

async fn start_player(
    import: VideoImport,
) -> Result<(Player, mpsc::UnboundedReceiver<PlayerEvent>, VideoOutput), String> {
    let engine = Config::load().android_player.unwrap_or_default().engine();
    Player::spawn(import, engine).await.map_err(|err| match err {
        player::Error::LibmpvUnavailable(reason) if cfg!(target_os = "android") => {
            tracing::warn!("libmpv unavailable: {reason}");
            tr!("player-mpv-android")
        }
        player::Error::LibmpvUnavailable(reason) => {
            tracing::warn!("libmpv unavailable: {reason}");
            if cfg!(target_os = "macos") {
                tr!("player-mpv-missing-macos")
            } else if cfg!(windows) {
                // A dev build's DLLs come from `mise run dev:assets`, not an installer.
                if cfg!(debug_assertions) {
                    tr!("player-mpv-missing-windows-dev")
                } else {
                    tr!("player-mpv-missing-windows")
                }
            } else {
                tr!("player-mpv-missing-linux")
            }
        }
        err => tr!("player-start-failed", error = err.to_string()),
    })
}

/// A downloaded copy's chapters and segments, for the player's controls when the server can't
/// answer (`details`).
type LocalMarkers = (Vec<ChapterInfo>, Vec<MediaSegmentDto>);

/// Versions, chapters, segments and the next episode, for the player's controls. Failures
/// only lose those controls; a downloaded item's own chapters and segments stand in when the
/// server can't be asked (offline, or the connection dropped), so the chapter marks and skip
/// buttons work either way. `local` is what `run_session` already found on disk.
async fn details(client: &Client, item: &BaseItemDto, local: Option<LocalMarkers>) -> Details {
    let (full, segments, neighbours) = tokio::join!(
        client.item(
            &item.id,
            &[ItemField::MediaSources, ItemField::Chapters, ItemField::Trickplay]
        ),
        client.media_segments(&item.id),
        neighbours(client, item),
    );
    let full = full
        .inspect_err(|err| tracing::warn!("couldn't load versions and chapters: {err}"))
        .ok();
    let neighbours = neighbours
        .inspect_err(|err| tracing::warn!("couldn't find the previous and next items: {err}"))
        .unwrap_or_default();
    let sources = full.as_ref().map(|f| f.media_sources.clone()).unwrap_or_default();
    let (local_chapters, local_segments) = local.unwrap_or_default();
    let chapters = match full.as_ref().map(|f| f.chapters.as_slice()) {
        Some(chapters) if !chapters.is_empty() => markers::chapters(chapters),
        _ => markers::chapters(&local_chapters),
    };
    let segments = match segments.inspect_err(|err| tracing::warn!("couldn't load media segments: {err}")) {
        Ok(segments) if !segments.is_empty() => markers::from_server(&segments),
        _ if !local_segments.is_empty() => markers::from_server(&local_segments),
        _ => markers::from_chapters(&chapters, item.run_time_ticks.map(Duration::from)),
    };
    let versions = sources
        .iter()
        .enumerate()
        .map(|(i, source)| {
            let number = i + 1;
            Version {
                id: source.id.clone(),
                name: source
                    .name
                    .clone()
                    .unwrap_or_else(|| tr!("player-version-number", number = number)),
            }
        })
        .collect();
    Details {
        versions,
        trickplay: full.map(|full| full.trickplay).unwrap_or_default(),
        previous: neighbours.previous,
        next: neighbours.next,
        next_in_collection: neighbours.in_collection,
        chapters,
        segments,
    }
}

#[derive(Default)]
struct Neighbours {
    previous: Option<BaseItemDto>,
    next: Option<BaseItemDto>,
    /// They're movies of the item's collection, not episodes.
    in_collection: bool,
}

/// The episodes around an episode, across seasons; or for a movie, the movies around it in
/// its first collection, in the collection page's order.
async fn neighbours(client: &Client, item: &BaseItemDto) -> jellyfin::Result<Neighbours> {
    match (item.kind, &item.series_id) {
        (BaseItemKind::Episode, Some(series_id)) => {
            let episodes = client.episodes(series_id, None, &[]).await?.items;
            let (previous, next) = adjacent(episodes, &item.id);
            Ok(Neighbours {
                previous,
                next,
                in_collection: false,
            })
        }
        (BaseItemKind::Movie | BaseItemKind::Video, _) => {
            let Some(collection) = client.item_collections(&item.id).await?.into_iter().next() else {
                return Ok(Neighbours::default());
            };
            let mut movies = crate::item_menu::collection_items(client, &collection.id, &[]).await?;
            movies.retain(|movie| matches!(movie.kind, BaseItemKind::Movie | BaseItemKind::Video));
            let (previous, next) = adjacent(movies, &item.id);
            Ok(Neighbours {
                previous,
                next,
                in_collection: true,
            })
        }
        _ => Ok(Neighbours::default()),
    }
}

/// The items before and after the one with `id`, if it's there.
fn adjacent(mut items: Vec<BaseItemDto>, id: &str) -> (Option<BaseItemDto>, Option<BaseItemDto>) {
    let Some(index) = items.iter().position(|item| item.id == id) else {
        return (None, None);
    };
    let next = (index + 1 < items.len()).then(|| items.remove(index + 1));
    let previous = index.checked_sub(1).map(|i| items.swap_remove(i));
    (previous, next)
}

/// How long a connection measurement is reused.
const BITRATE_TEST_TTL: Duration = Duration::from_secs(10 * 60);
/// The share of the measured speed to stream at, leaving room for other traffic and dips.
const BITRATE_HEADROOM: f64 = 0.8;
/// Measured above this, the connection isn't the limit: no cap.
const BITRATE_NO_LIMIT: u64 = 200_000_000;

/// The last connection measurement: when, and the cap it gave (`None`: no limit).
static MEASURED_BITRATE: std::sync::Mutex<Option<(Instant, Option<u64>)>> = std::sync::Mutex::new(None);

/// The bitrate cap for the next playback: the setting, or with *Automatic* a measurement of
/// the connection (reused for a while).
async fn max_bitrate(client: &Client) -> Option<u64> {
    let config = Config::load();
    if !config.automatic_bitrate.unwrap_or(false) {
        return config.max_streaming_bitrate;
    }
    if let Some((at, cap)) = *MEASURED_BITRATE.lock().unwrap()
        && at.elapsed() < BITRATE_TEST_TTL
    {
        return cap;
    }
    let cap = match measure_bitrate(client).await {
        Ok(bits) => {
            let cap = (bits < BITRATE_NO_LIMIT).then_some((bits as f64 * BITRATE_HEADROOM) as u64);
            tracing::info!(measured_mbps = bits / 1_000_000, cap_mbps = ?cap.map(|c| c / 1_000_000), "connection measured");
            cap
        }
        Err(err) => {
            // Without a measurement, fall back to the fixed setting.
            tracing::warn!("couldn't measure the connection: {err}");
            return config.max_streaming_bitrate;
        }
    };
    *MEASURED_BITRATE.lock().unwrap() = Some((Instant::now(), cap));
    cap
}

/// What a conversion for a device that can't decode the file gets at most: plenty for its 1080p
/// H.264, where the server would otherwise aim for the original's bitrate.
const CONVERTED_BITRATE: u64 = 20_000_000;

/// Like the web client: a small download first, and a bigger one when that was quick, so a
/// fast connection isn't judged by its latency.
async fn measure_bitrate(client: &Client) -> jellyfin::Result<u64> {
    let small = client.bitrate_test(500_000).await?;
    if small < 10_000_000 {
        return Ok(small);
    }
    client.bitrate_test(3_000_000).await
}

/// How long a start waits for the metadata behind a configured language default. A server
/// slower than this falls back to what the item already carries, so the default never holds
/// playback at the client's request timeout.
const LANGUAGE_LOOKUP_BUDGET: Duration = Duration::from_secs(3);

/// The metadata a language default needs, bounded by `budget` when it has to ask the server.
/// Offline, or when the lookup runs out of time, the item and its saved series answer instead.
async fn language_metadata(
    client: &Client,
    item: &BaseItemDto,
    saved_series: Option<&BaseItemDto>,
    online: bool,
    budget: Duration,
) -> Option<MediaLanguage> {
    if !online {
        return MediaLanguage::from_items(item, saved_series);
    }
    match tokio::time::timeout(budget, MediaLanguage::load(client, item, saved_series)).await {
        Ok(media) => media,
        Err(_) => {
            tracing::debug!("track language metadata took too long; using what the item has");
            MediaLanguage::from_items(item, saved_series)
        }
    }
}

/// The one start position shared by negotiation and the initial report seed. Keeping the
/// `Duration`→`Ticks` conversion here prevents those two open-path consumers from drifting.
fn playback_start_position(options: &PlayOptions) -> Option<Ticks> {
    options.start.map(Ticks::from)
}

/// Runs one playback from negotiation to the final stop report. Returns a user-facing error.
#[allow(clippy::too_many_arguments)]
async fn run_session(
    client: Client,
    item: BaseItemDto,
    options: PlayOptions,
    (volume, muted): (f64, bool),
    adjustments: Adjustments,
    (account, online): (String, bool),
    import: VideoImport,
    (repeat_mode, playback_order): (RepeatMode, PlaybackOrder),
    mut channels: Channels,
) -> Result<SessionFinished, PlaybackError> {
    // Offline, nothing goes to the server: each call would only wait to fail.
    let send = |result| {
        if online {
            report_or_log(result, "progress")
        }
    };
    let start_position = playback_start_position(&options);
    // A downloaded copy plays from disk, with no negotiation and no auth header; the server
    // still hears about the playback, since the reports below are the same.
    // One the device can't decode comes converted from the server instead.
    let local = if options.convert {
        None
    } else {
        local_media(&account, &item, options.media_source_id.as_deref()).await
    };
    let from_disk = local.is_some();
    let config = Config::load();
    let settings = &config.track_languages;
    // What the item already says is enough for most defaults; only the server can add tags,
    // genres or a series when the item came from a list, so that lookup is bounded (below).
    let (metadata, saved_series) = local
        .as_ref()
        .map_or((&item, None), |local| (&local.item, local.series.as_ref()));
    let wants_languages = settings.applies_to(
        metadata,
        options.audio_stream_index.is_none(),
        options.subtitle == SubtitleChoice::Auto,
    );
    // What the player's chapter marks and skip buttons fall back to when the server can't be
    // asked; the lookup is done already, so `details` doesn't have to wait for it.
    let local_markers = local
        .as_ref()
        .map(|local| (local.item.chapters.clone(), local.segments.clone()));
    let (source, url, method, subtitle_files, play_session_id, language_tracks) = match &local {
        Some(local) => {
            tracing::info!(item = %item.name, path = %local.path.display(), "playing a downloaded file");
            let url = Url::from_file_path(&local.path)
                .map_err(|()| tr!("player-download-path", path = local.path.display().to_string()))?;
            // The copy brought its metadata, so a downloaded file never asks the server for it.
            let media = wants_languages
                .then(|| MediaLanguage::from_items(metadata, saved_series))
                .flatten();
            let language_tracks = LanguageTracks::select(settings, media.as_ref(), &local.source, &options, |stream| {
                !stream.is_external || local.subtitles.iter().any(|(index, _)| *index == stream.index)
            });
            (
                local.source.clone(),
                url,
                PlayMethod::DirectPlay,
                local.subtitle_files(),
                None,
                language_tracks,
            )
        }
        None => {
            let cap = max_bitrate(&client).await;
            let req = PlaybackInfoRequest {
                media_source_id: options.media_source_id.clone(),
                start_position,
                audio_stream_index: options.audio_stream_index,
                subtitle_stream_index: subtitle_index(options.subtitle),
                max_streaming_bitrate: if options.convert {
                    Some(cap.map_or(CONVERTED_BITRATE, |cap| cap.min(CONVERTED_BITRATE)))
                } else {
                    cap
                },
                prefer_hevc: config.prefer_hevc.unwrap_or(false),
                prefer_av1: config.prefer_av1.unwrap_or(false),
                passthrough_eac3: config.passthrough_eac3.unwrap_or(false),
                convert: options.convert,
            };
            // The metadata lookup runs alongside the negotiation and can't hold the start: a
            // slow request falls back to what the item has.
            let languages = async {
                if wants_languages {
                    language_metadata(&client, &item, None, online, LANGUAGE_LOOKUP_BUDGET).await
                } else {
                    None
                }
            };
            let (info, media) = tokio::join!(client.playback_info(&item.id, &req), languages);
            let info = info.map_err(|err| playback_error(&err))?;
            let (
                NegotiatedStream {
                    source,
                    url,
                    method,
                    play_session_id,
                },
                language_tracks,
            ) = negotiate_tracks(&client, &item.id, req, info, |source| {
                LanguageTracks::select(settings, media.as_ref(), source, &options, |_| true)
            })
            .await?;
            let subtitle_files = subtitle_files(&client, &item.id, &source, method);
            (source, url, method, subtitle_files, play_session_id, language_tracks)
        }
    };
    if cancel_open_before_player(
        &mut channels.stop,
        &channels.fence,
        &client,
        method,
        play_session_id.as_deref(),
    )
    .await
    {
        tracing::info!(item = %item.name, "playback start stopped before the player opened");
        return Ok(unstarted_finished(SessionOutcome::Stopped));
    }
    // The player fetches stream URLs itself, so they go through a loopback proxy that adds the
    // Authorization header for the server's origin only: a header set on the player would ride
    // along on every request it makes, including any a playlist or redirect points at another
    // host. A downloaded file needs no auth and keeps its file:// URLs.
    let proxy = match open_resource(
        async {
            if from_disk {
                Ok(PlaybackProxy::Direct)
            } else {
                client
                    .stream_proxy()
                    .await
                    .map(PlaybackProxy::Loopback)
                    .map_err(|err| tr!("player-stream-open-failed", error = err.to_string()))
            }
        },
        &mut channels.stop,
        &channels.fence,
        &client,
        method,
        play_session_id.as_deref(),
    )
    .await?
    {
        OpenResource::Ready(proxy) => proxy,
        OpenResource::Stopped => {
            tracing::info!(item = %item.name, "playback start stopped before player creation");
            return Ok(unstarted_finished(SessionOutcome::Stopped));
        }
    };
    let PlaySpec {
        mut source,
        url,
        method,
        play_session_id,
        audio,
        subtitle,
        subtitle_files,
        mut stream,
        picture,
        ..
    } = PlaySpec::resolve(
        PlayOffer {
            source,
            url,
            method,
            play_session_id,
            subtitle_files,
            from_disk,
            language_audio: language_tracks.audio,
            language_subtitle: language_tracks.subtitle,
        },
        &options,
    );
    let url = proxy.wrap(&url);
    let subtitle_files: Vec<(MediaStream, Url)> = subtitle_files
        .into_iter()
        .map(|(stream, url)| (stream, proxy.wrap(&url)))
        .collect();
    let (player, mut events, video) = match open_resource(
        start_player(import),
        &mut channels.stop,
        &channels.fence,
        &client,
        method,
        play_session_id.as_deref(),
    )
    .await?
    {
        OpenResource::Ready(started) => started,
        OpenResource::Stopped => {
            tracing::info!(item = %item.name, "playback start stopped before player setup");
            return Ok(unstarted_finished(SessionOutcome::Stopped));
        }
    };
    let session = player::PlayerSession::new(player, crate::config::platform_caps().volume_owner);
    let player = session.player();
    let mut open = OpenGate {
        stop: &mut channels.stop,
        fence: &channels.fence,
        client: &client,
        method,
        play_session_id: play_session_id.as_deref(),
    };
    macro_rules! open_step {
        ($mutation:expr) => {
            match open.run($mutation).await {
                Ok(OpenResource::Ready(value)) => Ok(value),
                Ok(OpenResource::Stopped) => {
                    tracing::info!(item = %item.name, "playback start stopped during player setup");
                    return Ok(unstarted_finished(SessionOutcome::Stopped));
                }
                Err(error) => Err(error),
            }
        };
    }

    // Track choices are options, so they're set before loading the file. A transcode has
    // just the chosen audio track and no embedded subtitles.
    let direct = method == PlayMethod::DirectPlay;
    if let Some(aid) = audio
        .filter(|_| direct)
        .and_then(|index| mpv_track_id(&source, MediaStreamType::Audio, index))
    {
        open_step!(player.set_property("aid", aid)).map_err(|err| err.to_string())?;
    }
    let file_selected = match subtitle {
        // The server's default, when it sends that one as a file.
        SubtitleChoice::Auto if !direct => source
            .default_subtitle_stream_index
            .filter(|index| stream.subtitle_files.contains(index)),
        SubtitleChoice::Auto => None,
        SubtitleChoice::Off => {
            open_step!(player.set_property("sid", "no")).map_err(|err| err.to_string())?;
            None
        }
        SubtitleChoice::Stream(index) => match mpv_track_id(&source, MediaStreamType::Subtitle, index) {
            Some(sid) if direct => {
                open_step!(player.set_property("sid", sid)).map_err(|err| err.to_string())?;
                None
            }
            // A file: no embedded track until it's added and selected after loading.
            _ => {
                open_step!(player.set_property("sid", "no")).map_err(|err| err.to_string())?;
                Some(index)
            }
        },
    };

    if options.start_paused {
        open_step!(player.set_property("pause", true)).map_err(|err| err.to_string())?;
    }
    // The audio output before the volume: `volume-max` sets how far the volume goes. On
    // Android the system's media stream is the volume, so the player stays at full.
    let config = Config::load();
    let audio_plan = open_step!(async { Ok::<_, String>(player::audio_plan(player, config.audio_settings()).await) })?;
    for step in &audio_plan.steps {
        open_step!(async {
            player::apply_audio_step(player, step).await;
            Ok::<(), String>(())
        })?;
    }
    let player_volume = initial_player_volume(crate::config::platform_caps().volume_owner, volume, config.volume_max());
    open_step!(player.set_property("volume", player_volume)).map_err(|err| err.to_string())?;
    open_step!(player.set_property("mute", muted)).map_err(|err| err.to_string())?;
    // Cosmetic, so a property this mpv doesn't have is skipped: before 0.38 there's no
    // `sub-border-style`, and a visible `sub-back-color` draws the box on its own.
    for (name, value) in player::subtitle_properties(
        config.subtitle_color.unwrap_or_default(),
        config.subtitle_style.unwrap_or_default(),
    ) {
        if let Err(err) = open_step!(player.set_property(name, value)) {
            tracing::debug!("mpv didn't take {name}={value}: {err}");
        }
    }
    // Cosmetic too: a setting that fails leaves subtitles where mpv puts them.
    if let Err(err) = open_step!(player.set_property("sub-pos", i64::from(adjustments.subtitle_position))) {
        tracing::debug!("mpv didn't take sub-pos: {err}");
    }
    // Before the file loads, like the rest, so the first frame is already deinterlaced.
    open_step!(player.set_property("deinterlace", picture.deinterlace)).map_err(|err| err.to_string())?;
    // A restart of the item keeps how its picture fills the window; a new item starts at Fit.
    if picture.aspect != Aspect::Fit {
        let mut result: player::Result<()> = Ok(());
        for step in player::aspect_plan(picture.aspect, player.is_media3()) {
            result = open_step!(player::apply_aspect_step(player, step));
            if result.is_err() {
                break;
            }
        }
        if let Err(err) = result {
            tracing::debug!("couldn't set the aspect {}: {err}", player::media3_mode(picture.aspect));
        }
    }
    for (name, value) in [
        ("speed", adjustments.speed),
        ("sub-delay", adjustments.subtitle_delay),
        ("audio-delay", adjustments.audio_delay),
        ("sub-scale", adjustments.subtitle_scale),
    ] {
        open_step!(player.set_property(name, value)).map_err(|err| err.to_string())?;
    }

    let media_title = title(&item);
    if player.is_media3() {
        open_step!(player.load(url.as_str(), Some(media_title), options.start))
            .map_err(|err| tr!("player-stream-open-failed", error = err.to_string()))?;
    } else {
        let mut result: player::Result<()> = Ok(());
        for step in player::mpv_load_plan(url.as_str(), Some(media_title.as_str()), options.start) {
            result = open_step!(player.load_step(step));
            if result.is_err() {
                break;
            }
        }
        result.map_err(|err| tr!("player-stream-open-failed", error = err.to_string()))?;
    }
    if open.stopped().await {
        tracing::info!(item = %item.name, "playback start stopped before the started update");
        return Ok(unstarted_finished(SessionOutcome::Stopped));
    }

    let _ = channels.updates.send(SessionUpdate::Started {
        source: Box::new(source.clone()),
        video,
        audio,
        subtitle,
        stream: stream.clone(),
        picture: Box::new(picture.clone()),
    });
    let details_task = {
        let (client, item, updates) = (client.clone(), item.clone(), channels.updates.clone());
        tokio::spawn(async move {
            let details = details(&client, &item, local_markers).await;
            let _ = updates.send(SessionUpdate::Details(Box::new(details)));
        })
    };

    let mut report = PlaybackReport {
        item_id: item.id.clone(),
        media_source_id: source.id.clone(),
        play_session_id: play_session_id.clone(),
        position: start_position.unwrap_or_default(),
        audio_stream_index: audio.filter(|_| !stream.language_overrides.audio),
        subtitle_stream_index: subtitle_index(subtitle).filter(|_| !stream.language_overrides.subtitle),
        play_method: method,
        volume_level: volume_level(volume),
        is_muted: muted,
        repeat_mode,
        playback_order,
        ..Default::default()
    };
    let mut reporting = Reporting::default();
    let mut semantic_events = PlaybackEventQueue::default();
    // Stepping frames pauses and resumes mpv each time; the server hears of it from the next
    // progress report instead of a pair for every frame.
    let mut step_quiet = StepQuiet::default();
    let mut finished = false;
    let mut error = None;
    let mut undecodable = false;
    let mut duration = None;
    let mut ticker = tokio::time::interval(PROGRESS_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            event = events.recv() => {
                let Some(event) = event else { break };
                tracing::trace!(?event, "player event");
                // The player's own volume stays at full on Android; the system stream's volume
                // is the one the app follows and reports.
                if crate::config::platform_caps().volume_owner == VolumeOwner::SystemStream
                    && matches!(&event, PlayerEvent::Volume(_))
                {
                    continue;
                }
                let _ = channels.updates.send(SessionUpdate::Player(event.clone()));
                // Translate before the raw match so `Exited` enters the semantic stream. Raw cues,
                // video, and engine-specific handling stay here; the loop breaks after the drain.
                if let Some(event) = session.translate_event(&event) {
                    // The queue takes a clone so the app's semantic channel carries the same
                    // event right after the push, keeping one delivery order on both; the send
                    // is not gated by the queue's post-`Exited` refusal — delivery stays
                    // unfiltered, like the raw updates.
                    let pushed = semantic_events.push(event.clone());
                    let _ = channels.semantic.send(event);
                    if let Err(event) = pushed {
                        tracing::warn!(?event, "semantic event arrived after the session exited");
                    }
                }
                match &event {
                    // External subtitles go in before the start report.
                    PlayerEvent::FileLoaded => {
                        for (stream, url) in &subtitle_files {
                            let title = stream.display_title.as_deref().unwrap_or("External");
                            let select = file_selected == Some(stream.index);
                            if let Err(err) = player.add_subtitle(url.as_str(), title, stream.language.as_deref(), select).await {
                                tracing::warn!("couldn't add subtitle: {err}");
                            }
                        }
                        // What a restart of the item keeps, once there are tracks to pick from.
                        if let Some(sid) = picture
                            .secondary_subtitle
                            .and_then(|index| subtitle_track(&source, &stream, index))
                            && let Err(err) = player.set_property("secondary-sid", sid).await
                        {
                            tracing::warn!("couldn't show the second subtitle again: {err}");
                        }
                        let (a, b) = match picture.ab_loop {
                            AbLoop::Off => (None, None),
                            AbLoop::A(a) => (Some(a), None),
                            AbLoop::Loop(a, b) => (Some(a), Some(b)),
                        };
                        for (name, point) in [("ab-loop-a", a), ("ab-loop-b", b)] {
                            if let Some(point) = point
                                && let Err(err) = player.set_property(name, point.as_secs_f64()).await
                            {
                                tracing::warn!("couldn't set the loop again: {err}");
                            }
                        }
                    }
                    PlayerEvent::Duration(length) => duration = Some(*length),
                    PlayerEvent::EndFile(EndReason::Eof) if !reporting.stopping() => finished = true,
                    PlayerEvent::EndFile(EndReason::Error(message)) => {
                        // Not in a group, whose others wait on this member.
                        undecodable = online
                            && !options.convert
                            && options.group_item.is_none()
                            && player::is_undecodable(message);
                        error = Some(tr!("player-play-failed", error = message));
                    }
                    PlayerEvent::Exited => {}
                    _ => {}
                }
                for semantic in semantic_events.drain() {
                    let quiet = step_quiet.hushes(&semantic, tokio::time::Instant::now());
                    let outgoing = reporting.on_event(&semantic, &mut report, tokio::time::Instant::now());
                    match outgoing {
                        Outgoing::Start => {
                            if online {
                                report_or_log(client.report_playback_start(&report).await, "start");
                            }
                            save_unfinished(Some(&report), &account);
                        }
                        Outgoing::Progress if online && !quiet => send(client.report_playback_progress(&report).await),
                        Outgoing::Progress => {}
                        Outgoing::Nothing => {}
                    }
                }
                if reporting.exited() {
                    break;
                }
            }
            Some(command) = channels.commands.recv() => {
                if matches!(command, UiCommand::PollInfo) {
                    let values = player.properties(&info::PROPERTIES).await;
                    let _ = channels.updates.send(SessionUpdate::Stats(Box::new(Stats::parse(&values))));
                    continue;
                }
                if let UiCommand::AddSubtitle(added) = &command {
                    tracing::debug!(index = added.index, "adding an external subtitle");
                } else {
                    tracing::debug!(?command, "player command");
                }
                step_quiet_command(&mut step_quiet, &command, tokio::time::Instant::now());
                let send_now = command_report(&reporting, &command);
                let system_volume_event = match (crate::config::platform_caps().volume_owner, &command) {
                    (VolumeOwner::SystemStream, UiCommand::SetVolume(volume) | UiCommand::SystemVolume(volume)) => {
                        session.system_volume_event(*volume)
                    }
                    _ => None,
                };
                if let Some(event) = system_volume_event {
                    let pushed = semantic_events.push(event.clone());
                    let _ = channels.semantic.send(event);
                    if let Err(event) = pushed {
                        tracing::warn!(?event, "system volume arrived after the session exited");
                    }
                }
                if let UiCommand::AddSubtitle(added) = &command {
                    // Added later, so its URL is wrapped here rather than above.
                    let url = proxy.wrap(&added.url);
                    match player.add_subtitle(url.as_str(), &added.title, added.language.as_deref(), true).await {
                        Ok(()) => {
                            source = added.source.clone();
                            stream.subtitle_files = added.files.clone();
                            report.subtitle_stream_index = Some(added.index);
                        }
                        Err(err) => tracing::warn!("couldn't add the downloaded subtitle: {err}"),
                    }
                }
                if let Err(err) = apply_command(&session, &source, &stream, &mut report, command).await {
                    tracing::warn!("player command failed: {err}");
                }
                for event in semantic_events.drain() {
                    // The synthetic observation only feeds the batched report; it never writes
                    // the stream again. SetVolume itself was applied exactly once above.
                    reporting.on_event(&event, &mut report, tokio::time::Instant::now());
                }
                if online && send_now == Outgoing::Progress {
                    send(client.report_playback_progress(&report).await);
                }
            }
            _ = tokio::time::sleep_until(reporting.volume_due().unwrap_or_else(tokio::time::Instant::now)), if reporting.volume_due().is_some() => {
                reporting.volume_reported();
                if online {
                    send(client.report_playback_progress(&report).await);
                }
            }
            _ = ticker.tick(), if reporting.started() => {
                reporting.volume_reported();
                if online {
                    send(client.report_playback_progress(&report).await);
                }
                save_unfinished(Some(&report), &account);
            }
            _ = &mut channels.stop, if !reporting.stopping() => {
                // Replaced by a new session or signed out: ask the engine to quit and keep going
                // until it exits, so the final position gets reported.
                reporting.request_stop();
                let _ = session.command(PlayCommand::Stop).await;
            }
        }
    }

    details_task.abort();
    let started = reporting.started();
    let outcome = classify_session_end(SessionEndFacts {
        position: Duration::from(report.position),
        duration,
        started,
        stopping: reporting.stopping(),
        finished,
        failed: error.is_some(),
        crashed: error
            .as_deref()
            .is_some_and(|message| message.ends_with(player::HOST_CRASHED)),
    });
    // The local watch state and the session result use the same classification, so a completed
    // download cannot drift from the end the UI and reconnect logic see.
    let completed = matches!(outcome, SessionOutcome::Finished);
    let final_report = reporting
        .take_session_final(outcome, report)
        .expect("the session loop takes its final report exactly once");
    let report = final_report.report();
    if final_report.send_stop() {
        let reported = online && {
            let stopped = client.report_playback_stopped(report).await;
            let reported = stopped.is_ok();
            report_or_log(stopped, "stop");
            reported
        };
        save_unfinished(None, &account);
        if from_disk {
            // A downloaded file's watch state is the app's to keep: the server may not be there
            // to hold it. `item.json` gets the new position right away (so the next offline
            // start resumes there), and the stop report that didn't go out waits in
            // `pending.json` for the server's next answer.
            let (account, item_id, media_source_id) =
                (account.clone(), report.item_id.clone(), report.media_source_id.clone());
            let position = report.position;
            let played_at = (!reported).then(|| jellyfin::time::format_utc(std::time::SystemTime::now()));
            let written = tokio::task::spawn_blocking(move || {
                crate::downloads::record_progress(&account, &item_id, position, completed);
                if let Some(played_at) = played_at {
                    crate::downloads::add_pending(
                        &account,
                        crate::downloads::PendingReport {
                            item_id,
                            media_source_id,
                            position_ticks: position,
                            played_at,
                        },
                    );
                }
            })
            .await;
            if let Err(err) = written {
                tracing::warn!("couldn't save the downloaded item's watch state: {err}");
            }
        }
    }
    if let (PlayMethod::Transcode, Some(id)) = (method, &play_session_id) {
        report_or_log(client.stop_transcoding(id).await, "transcode stop");
    }
    tracing::info!(item = %item.name, position = report.position.as_secs_f64(), "playback ended");
    // The final-report decision crosses to the shell as one core-owned value; the app-typed
    // `Ended` mapping happens at the receiving edge, in `ended_from_finished`.
    Ok(SessionFinished {
        final_report,
        error,
        undecodable,
    })
}

/// A frame step starts core's quiet window. A pause, unpause or seek the user asks for ends it,
/// since what follows is theirs and the server should hear of it (a Space right after a `.`
/// would otherwise leave it showing "paused" until the next periodic report).
fn step_quiet_command(quiet: &mut StepQuiet, command: &UiCommand, now: tokio::time::Instant) {
    match command {
        UiCommand::FrameStep(_) => quiet.frame_step(now),
        UiCommand::TogglePause | UiCommand::SetPause(_) | UiCommand::SeekBy(_) | UiCommand::SeekTo(_) => {
            quiet.cancel();
        }
        _ => {}
    }
}

/// App commands that change what the reports carry are reported once applied. Volume and mute
/// are reported from semantic engine events instead, batched by core's `Reporting`.
fn command_report(reporting: &Reporting, command: &UiCommand) -> Outgoing {
    match command {
        UiCommand::TogglePause
        | UiCommand::SetPause(_)
        | UiCommand::SeekBy(_)
        | UiCommand::SeekTo(_)
        | UiCommand::Audio(_)
        | UiCommand::Subtitle(_)
        | UiCommand::SetQueueModes(..)
        | UiCommand::AddSubtitle(_) => reporting.progress(),
        _ => Outgoing::Nothing,
    }
}

#[derive(Debug)]
enum CommandError {
    Player(player::Error),
    Core(tabbyfin_core::CoreError),
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Player(error) => std::fmt::Display::fmt(error, f),
            Self::Core(error) => std::fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for CommandError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Player(error) => Some(error),
            Self::Core(error) => Some(error),
        }
    }
}

impl From<player::Error> for CommandError {
    fn from(error: player::Error) -> Self {
        Self::Player(error)
    }
}

impl From<tabbyfin_core::CoreError> for CommandError {
    fn from(error: tabbyfin_core::CoreError) -> Self {
        Self::Core(error)
    }
}

/// The transport subset crosses the semantic session seam; everything else stays on the raw path.
fn into_play_command(command: UiCommand) -> Result<PlayCommand, UiCommand> {
    match command {
        UiCommand::TogglePause => Ok(PlayCommand::TogglePause),
        UiCommand::SetPause(paused) => Ok(PlayCommand::SetPaused(paused)),
        UiCommand::SetSpeed(speed) => Ok(PlayCommand::SetSpeed(speed)),
        UiCommand::SeekBy(seconds) => Ok(PlayCommand::SeekBy(seconds)),
        UiCommand::SeekTo(position) => Ok(PlayCommand::SeekTo(position)),
        UiCommand::SetVolume(volume) => Ok(PlayCommand::SetVolume(volume)),
        UiCommand::SetMute(muted) => Ok(PlayCommand::SetMuted(muted)),
        UiCommand::ToggleMute => Ok(PlayCommand::ToggleMute),
        UiCommand::Stop => Ok(PlayCommand::Stop),
        command => Err(command),
    }
}

/// The same transport subset back to the app's command, for core-originated remote requests.
pub fn from_play_command(command: PlayCommand) -> UiCommand {
    match command {
        PlayCommand::TogglePause => UiCommand::TogglePause,
        PlayCommand::SetPaused(paused) => UiCommand::SetPause(paused),
        PlayCommand::SetSpeed(speed) => UiCommand::SetSpeed(speed),
        PlayCommand::SeekBy(seconds) => UiCommand::SeekBy(seconds),
        PlayCommand::SeekTo(position) => UiCommand::SeekTo(position),
        PlayCommand::SetVolume(volume) => UiCommand::SetVolume(volume),
        PlayCommand::SetMuted(muted) => UiCommand::SetMute(muted),
        PlayCommand::ToggleMute => UiCommand::ToggleMute,
        PlayCommand::Stop => UiCommand::Stop,
    }
}

fn player_result(result: player::Result<()>) -> Result<(), CommandError> {
    result.map_err(CommandError::Player)
}

async fn apply_command(
    session: &player::PlayerSession,
    source: &MediaSourceInfo,
    stream: &StreamInfo,
    report: &mut PlaybackReport,
    command: UiCommand,
) -> Result<(), CommandError> {
    // The platform write happens before the semantic conversion: the adapter rejects engine
    // volume under system ownership, and writing it here too would echo the stream change.
    if let UiCommand::SetVolume(volume) = &command
        && crate::config::platform_caps().volume_owner == VolumeOwner::SystemStream
    {
        set_system_volume(*volume);
        return Ok(());
    }
    let command = match into_play_command(command) {
        Ok(command) => return session.command(command).await.map_err(CommandError::Core),
        Err(command) => command,
    };
    let player = session.player();
    match command {
        UiCommand::TogglePause
        | UiCommand::SetPause(_)
        | UiCommand::SetSpeed(_)
        | UiCommand::SeekBy(_)
        | UiCommand::SeekTo(_)
        | UiCommand::SetVolume(_)
        | UiCommand::SetMute(_)
        | UiCommand::ToggleMute
        | UiCommand::Stop => unreachable!("transport commands return through PlaybackSession above"),
        // The stream already changed; run_session's system_volume path follows it in the
        // report. Writing it back here would echo: the write reports the stream again, and its
        // steps don't round-trip through percent.
        UiCommand::SystemVolume(_) => Ok(()),
        UiCommand::SetSubtitleDelay(seconds) => player_result(player.set_property("sub-delay", seconds).await),
        UiCommand::SetAudioDelay(seconds) => player_result(player.set_property("audio-delay", seconds).await),
        UiCommand::SetSubtitleScale(scale) => player_result(player.set_property("sub-scale", scale).await),
        UiCommand::SetSubtitlePosition(position) => {
            player_result(player.set_property("sub-pos", i64::from(position)).await)
        }
        // A transcode restarts for a new audio track instead (`NowPlaying::change_audio`), but an
        // idempotent command still names the track in the session's reports.
        UiCommand::Audio(index) if stream.method == PlayMethod::Transcode => {
            report.audio_stream_index = Some(index);
            Ok(())
        }
        UiCommand::Audio(index) => {
            if let Some(aid) = mpv_track_id(source, MediaStreamType::Audio, index) {
                player.set_property("aid", aid).await?;
                report.audio_stream_index = Some(index);
            }
            Ok(())
        }
        UiCommand::Subtitle(choice) => {
            let sid = match choice {
                SubtitleChoice::Stream(index) => subtitle_track(source, stream, index).map(|id| json!(id)),
                SubtitleChoice::Off => Some(json!("no")),
                SubtitleChoice::Auto => Some(json!("auto")),
            };
            let selectable = sid.is_some();
            if let Some(sid) = sid {
                player.set_property("sid", sid).await?;
            }
            // A transcode's burned-in track has no mpv track to select, but it is still what the
            // session reports when the user picks it.
            if selectable || stream.method == PlayMethod::Transcode {
                report.subtitle_stream_index = subtitle_index(choice);
            }
            Ok(())
        }
        UiCommand::SetQueueModes(repeat_mode, playback_order) => {
            report.repeat_mode = repeat_mode;
            report.playback_order = playback_order;
            Ok(())
        }
        // The session takes it in itself, since it renumbers its tracks.
        UiCommand::AddSubtitle(_) => Ok(()),
        UiCommand::SetSecondarySubtitle(index) => {
            let sid = match index {
                Some(index) => subtitle_track(source, stream, index).map(|id| json!(id)),
                None => Some(json!("no")),
            };
            match sid {
                Some(sid) => player_result(player.set_property("secondary-sid", sid).await),
                None => Ok(()),
            }
        }
        UiCommand::SetAspect(aspect) => player_result(player::apply_aspect(player, aspect).await),
        UiCommand::SetDeinterlace(on) => player_result(player.set_property("deinterlace", on).await),
        UiCommand::FrameStep(true) => player_result(player.command(json!(["frame-step"])).await),
        UiCommand::FrameStep(false) => player_result(player.command(json!(["frame-back-step"])).await),
        UiCommand::CycleAbLoop => player_result(player.command(json!(["ab-loop"])).await),
        UiCommand::PollInfo => Ok(()),
    }
}

/// Remembers the running playback in the config (or forgets it when it ends), so a crash
/// can be reported on the next launch.
fn save_unfinished(report: Option<&PlaybackReport>, account: &str) {
    let unfinished_playback = report.map(|report| UnfinishedPlayback {
        account: Some(account.to_owned()),
        item_id: report.item_id.clone(),
        media_source_id: report.media_source_id.clone(),
        play_session_id: report.play_session_id.clone(),
        position_ticks: report.position.0,
    });
    if let Err(err) = Config::update(|config| config.unfinished_playback = unfinished_playback) {
        tracing::warn!("failed to save config: {err:#}");
    }
}

/// On launch: if the last run ended mid-playback (a crash), tell the server where it stopped,
/// so the resume point is right and the session doesn't look like it's still playing. Only
/// the account that was playing reports it; it waits for that one to sign in otherwise.
pub fn report_unfinished(client: &Client, account: &str) {
    // Only the account that was playing has anything to report: another account's launch leaves
    // the file alone. (The value is saved synchronously, so a read-only load sees it.)
    let matches = |unfinished: &UnfinishedPlayback| unfinished.account.as_deref().is_none_or(|a| a == account);
    if !Config::load().unfinished_playback.as_ref().is_some_and(matches) {
        return;
    }
    // The update merges into the latest settings, so a store queued since launch isn't
    // overwritten with the copy this launch read; the write stays off the UI thread.
    let mut unfinished = None;
    Config::update_store(|config| {
        unfinished = config.unfinished_playback.take_if(|unfinished| matches(unfinished));
    });
    let Some(unfinished) = unfinished else {
        return;
    };
    let report = PlaybackReport {
        item_id: unfinished.item_id,
        media_source_id: unfinished.media_source_id,
        play_session_id: unfinished.play_session_id,
        position: Ticks(unfinished.position_ticks),
        ..Default::default()
    };
    tracing::warn!(item = %report.item_id, position = report.position.as_secs_f64(), "the last playback didn't end cleanly; reporting its stop");
    let client = client.clone();
    runtime::detach(async move { report_or_log(client.report_playback_stopped(&report).await, "stop") });
}

fn report_or_log(result: jellyfin::Result<()>, what: &str) {
    if let Err(err) = result {
        tracing::warn!("playback {what} report failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{MediaSourceInfo, MediaStream, MediaStreamType};

    use std::time::Duration;

    use jellyfin::models::BaseItemDto;
    use jellyfin::{Client, PlayMethod, PlaybackInfoRequest, PlaybackReport, Ticks};
    use player::PlayerEvent;
    use tabbyfin_core::playback::{
        PlayCommand, PlaybackEvent as SemanticEvent, PlaybackEventQueue, SessionBook, SessionOutcome, VolumeEvent,
        VolumeOrigin,
    };
    use tokio::sync::mpsc;

    use super::{
        Channels, Ended, OpenGate, OpenResource, Outgoing, PlayOptions, PlaybackError, PlaybackManager, Reporting,
        Retirement, Running, SessionFinished, SessionUpdate, Stats, StepQuiet, SubtitleChoice, UiCommand, Version,
        added_subtitle, adjacent, cancel_open_before_player, command_report, ended_from_finished, ended_from_outcome,
        from_play_command, into_play_command, open_resource, playback_error, playback_start_position,
        reconnect_options, run_session, settle, step_quiet_command, step_volume, unstarted_finished, volume_level,
    };
    use crate::wake::Wake;

    fn semantic_volume(percent: f64) -> SemanticEvent {
        SemanticEvent::Volume(VolumeEvent {
            percent,
            origin: VolumeOrigin::Engine,
        })
    }

    struct DropResource(std::sync::Arc<std::sync::atomic::AtomicBool>);

    impl Drop for DropResource {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[test]
    fn transport_commands_cross_the_semantic_seam() {
        let cases = [
            (UiCommand::TogglePause, PlayCommand::TogglePause),
            (UiCommand::SetPause(true), PlayCommand::SetPaused(true)),
            (UiCommand::SetSpeed(1.25), PlayCommand::SetSpeed(1.25)),
            (UiCommand::SeekBy(-2.5), PlayCommand::SeekBy(-2.5)),
            (
                UiCommand::SeekTo(Duration::from_secs(5)),
                PlayCommand::SeekTo(Duration::from_secs(5)),
            ),
            (UiCommand::SetVolume(120.), PlayCommand::SetVolume(120.)),
            (UiCommand::SetMute(true), PlayCommand::SetMuted(true)),
            (UiCommand::ToggleMute, PlayCommand::ToggleMute),
            (UiCommand::Stop, PlayCommand::Stop),
        ];
        for (command, expected) in cases {
            let actual = into_play_command(command).unwrap_or_else(|_| panic!("transport command stayed raw"));
            assert_eq!(actual, expected);
            let round_trip = from_play_command(actual);
            assert_eq!(
                into_play_command(round_trip).unwrap_or_else(|_| panic!("transport command stayed raw")),
                expected,
                "the semantic command did not round-trip through the app adapter"
            );
        }
        for command in [
            UiCommand::SystemVolume(50.),
            UiCommand::SetSubtitleDelay(1.),
            UiCommand::PollInfo,
        ] {
            assert!(
                into_play_command(command).is_err(),
                "non-transport command crossed the seam"
            );
        }
    }

    #[tokio::test]
    async fn start_position_is_shared_by_negotiation_and_the_report_seed() {
        use serde_json::Value;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        for (start, expected) in [(Some(Duration::from_millis(90_500)), Some(905_000_000)), (None, None)] {
            let options = PlayOptions {
                start,
                ..Default::default()
            };
            let position = playback_start_position(&options);
            assert_eq!(position.map(|ticks| ticks.0), expected);
            let report = PlaybackReport {
                position: position.unwrap_or_default(),
                ..Default::default()
            };
            assert_eq!(report.position.0, expected.unwrap_or_default());

            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/Items/movie/PlaybackInfo"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"MediaSources": []})))
                .expect(1)
                .mount(&server)
                .await;
            let client = Client::new(&server.uri(), crate::session::client_info("open-start-position")).unwrap();
            client
                .playback_info(
                    "movie",
                    &PlaybackInfoRequest {
                        start_position: position,
                        ..Default::default()
                    },
                )
                .await
                .expect("playback info");
            let requests = server.received_requests().await.expect("recorded requests");
            let body: Value = serde_json::from_slice(&requests[0].body).expect("a JSON request");
            assert_eq!(body.get("StartTimeTicks").and_then(Value::as_i64), expected, "{body}");
        }
    }

    #[tokio::test]
    async fn open_cancellation_is_nonblocking_and_cleans_up_only_a_requested_transcode() {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/Videos/ActiveEncodings"))
            .and(query_param("deviceId", "open-cancel"))
            .and(query_param("playSessionId", "session"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), crate::session::client_info("open-cancel")).unwrap();
        let mut book = SessionBook::<Running>::new();
        let generation = book.start();
        let (commands_tx, _commands_rx) = mpsc::unbounded_channel::<UiCommand>();
        let fence = book.fenced_sender(generation, commands_tx);

        // A pending stop is not consumed: the event loop can still await it after this check.
        let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();
        assert!(
            !cancel_open_before_player(&mut stop_rx, &fence, &client, PlayMethod::Transcode, Some("session")).await
        );
        stop_tx.send(()).expect("the receiver is still pending");
        stop_rx.await.expect("the pending stop remains usable");

        // Replacing a session drops its stop sender; a negotiated transcode is still cleaned up.
        let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();
        drop(stop_tx);
        assert!(cancel_open_before_player(&mut stop_rx, &fence, &client, PlayMethod::Transcode, Some("session")).await);

        // An explicit stop of a direct play has no active encoding to delete.
        let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();
        stop_tx.send(()).expect("the receiver is live");
        assert!(
            cancel_open_before_player(&mut stop_rx, &fence, &client, PlayMethod::DirectPlay, Some("session")).await
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn supersession_closes_the_open_gate_without_a_stop_signal() {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/Videos/ActiveEncodings"))
            .and(query_param("deviceId", "open-superseded"))
            .and(query_param("playSessionId", "session"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), crate::session::client_info("open-superseded")).unwrap();
        let mut book = SessionBook::<Running>::new();
        let first = book.start();
        let (commands_tx, _commands_rx) = mpsc::unbounded_channel::<UiCommand>();
        let fence = book.fenced_sender(first, commands_tx);
        let _second = book.start();
        let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();

        assert!(
            cancel_open_before_player(&mut stop_rx, &fence, &client, PlayMethod::Transcode, Some("session")).await,
            "the newer generation closes the old open even while its stop is pending"
        );
        stop_tx
            .send(())
            .expect("the superseded open did not consume the pending stop");
        stop_rx.await.expect("the pending stop remains usable");
        server.verify().await;
    }

    #[tokio::test]
    async fn supersession_during_resource_creation_drops_it_and_stops() {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/Videos/ActiveEncodings"))
            .and(query_param("deviceId", "open-resource"))
            .and(query_param("playSessionId", "session"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), crate::session::client_info("open-resource")).unwrap();
        let mut book = SessionBook::<Running>::new();
        let first = book.start();
        let (commands_tx, _commands_rx) = mpsc::unbounded_channel::<UiCommand>();
        let fence = book.fenced_sender(first, commands_tx);
        let (_stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let resource_dropped = dropped.clone();
        let task_client = client.clone();

        let task = tokio::spawn(async move {
            open_resource(
                async move {
                    started_tx.send(()).expect("the factory reports its await point");
                    release_rx.await.expect("the factory is released");
                    Ok::<DropResource, String>(DropResource(resource_dropped))
                },
                &mut stop_rx,
                &fence,
                &task_client,
                PlayMethod::Transcode,
                Some("session"),
            )
            .await
        });
        started_rx.await.expect("the factory reached its await point");
        let _second = book.start();
        release_tx.send(()).expect("the factory can finish");

        let result = task
            .await
            .expect("the open task did not panic")
            .expect("the open failed");
        assert!(matches!(result, OpenResource::Stopped));
        assert!(
            dropped.load(std::sync::atomic::Ordering::SeqCst),
            "the resource created before supersession was dropped, not used"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn resource_gate_preserves_current_results_and_suppresses_stale_errors() {
        let client = Client::new("http://127.0.0.1:1", crate::session::client_info("open-resource-error")).unwrap();
        let mut book = SessionBook::<Running>::new();
        let first = book.start();
        let (commands_tx, _commands_rx) = mpsc::unbounded_channel::<UiCommand>();
        let stale_fence = book.fenced_sender(first, commands_tx);
        let second = book.start();
        let (current_tx, _current_rx) = mpsc::unbounded_channel::<UiCommand>();
        let current_fence = book.fenced_sender(second, current_tx);
        let (_stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();

        let stale = open_resource(
            async { Err::<(), String>("stale creation error".into()) },
            &mut stop_rx,
            &stale_fence,
            &client,
            PlayMethod::DirectPlay,
            None,
        )
        .await;
        assert!(matches!(stale, Ok(OpenResource::Stopped)));

        let current = open_resource(
            async { Err::<(), String>("current creation error".into()) },
            &mut stop_rx,
            &current_fence,
            &client,
            PlayMethod::DirectPlay,
            None,
        )
        .await;
        assert!(matches!(current, Err(error) if error == "current creation error"));

        let ready = open_resource(
            async { Ok::<_, String>(42) },
            &mut stop_rx,
            &current_fence,
            &client,
            PlayMethod::DirectPlay,
            None,
        )
        .await;
        assert!(matches!(ready, Ok(OpenResource::Ready(42))));
    }

    #[tokio::test]
    async fn mutation_gate_preserves_current_results_and_errors() {
        let client = Client::new(
            "http://127.0.0.1:1",
            crate::session::client_info("open-mutation-current"),
        )
        .unwrap();
        let mut book = SessionBook::<Running>::new();
        let generation = book.start();
        let (commands_tx, _commands_rx) = mpsc::unbounded_channel::<UiCommand>();
        let fence = book.fenced_sender(generation, commands_tx);
        let (_stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();
        let mut open = OpenGate {
            stop: &mut stop_rx,
            fence: &fence,
            client: &client,
            method: PlayMethod::DirectPlay,
            play_session_id: None,
        };
        let mut calls = 0;

        let ready = open
            .run(async {
                calls += 1;
                Ok::<_, String>(42)
            })
            .await;
        assert!(matches!(ready, Ok(OpenResource::Ready(42))));
        let error = open
            .run(async {
                calls += 1;
                Err::<(), String>("current mutation error".into())
            })
            .await;
        assert!(matches!(error, Err(error) if error == "current mutation error"));
        assert_eq!(calls, 2, "both current mutations ran exactly once");
    }

    #[tokio::test]
    async fn supersession_before_a_mutation_skips_it_and_cleans_up() {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/Videos/ActiveEncodings"))
            .and(query_param("deviceId", "open-mutation-stale"))
            .and(query_param("playSessionId", "session"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), crate::session::client_info("open-mutation-stale")).unwrap();
        let mut book = SessionBook::<Running>::new();
        let first = book.start();
        let (commands_tx, _commands_rx) = mpsc::unbounded_channel::<UiCommand>();
        let fence = book.fenced_sender(first, commands_tx);
        let _second = book.start();
        let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();
        let mut called = false;

        {
            let mut open = OpenGate {
                stop: &mut stop_rx,
                fence: &fence,
                client: &client,
                method: PlayMethod::Transcode,
                play_session_id: Some("session"),
            };
            let result = open
                .run(async {
                    called = true;
                    Ok::<(), String>(())
                })
                .await;
            assert!(matches!(result, Ok(OpenResource::Stopped)));
        }
        assert!(!called, "the stale open never started the mutation");
        stop_tx
            .send(())
            .expect("the stale pre-check did not consume the pending stop");
        stop_rx.await.expect("the pending stop remains usable");
        server.verify().await;
    }

    #[tokio::test]
    async fn supersession_during_a_mutation_drops_its_result() {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/Videos/ActiveEncodings"))
            .and(query_param("deviceId", "open-mutation-during"))
            .and(query_param("playSessionId", "session"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), crate::session::client_info("open-mutation-during")).unwrap();
        let mut book = SessionBook::<Running>::new();
        let first = book.start();
        let (commands_tx, _commands_rx) = mpsc::unbounded_channel::<UiCommand>();
        let fence = book.fenced_sender(first, commands_tx);
        let (_stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let resource_dropped = dropped.clone();
        let task_client = client.clone();

        let task = tokio::spawn(async move {
            let mut open = OpenGate {
                stop: &mut stop_rx,
                fence: &fence,
                client: &task_client,
                method: PlayMethod::Transcode,
                play_session_id: Some("session"),
            };
            open.run(async move {
                started_tx.send(()).expect("the mutation reports its await point");
                release_rx.await.expect("the mutation is released");
                Ok::<DropResource, String>(DropResource(resource_dropped))
            })
            .await
        });
        started_rx.await.expect("the mutation reached its await point");
        let _second = book.start();
        release_tx.send(()).expect("the mutation can finish");

        let result = task
            .await
            .expect("the mutation task did not panic")
            .expect("the stale mutation error was not suppressed");
        assert!(matches!(result, OpenResource::Stopped));
        assert!(
            dropped.load(std::sync::atomic::Ordering::SeqCst),
            "the result produced before supersession was dropped, not used"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn supersession_during_a_mutation_suppresses_its_error() {
        let client = Client::new("http://127.0.0.1:1", crate::session::client_info("open-mutation-error")).unwrap();
        let mut book = SessionBook::<Running>::new();
        let first = book.start();
        let (commands_tx, _commands_rx) = mpsc::unbounded_channel::<UiCommand>();
        let fence = book.fenced_sender(first, commands_tx);
        let (_stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let task_client = client.clone();

        let task = tokio::spawn(async move {
            let mut open = OpenGate {
                stop: &mut stop_rx,
                fence: &fence,
                client: &task_client,
                method: PlayMethod::DirectPlay,
                play_session_id: None,
            };
            open.run(async move {
                started_tx.send(()).expect("the mutation reports its await point");
                release_rx.await.expect("the mutation is released");
                Err::<(), String>("stale mutation error".into())
            })
            .await
        });
        started_rx.await.expect("the mutation reached its await point");
        let _second = book.start();
        release_tx.send(()).expect("the mutation can finish");

        let result = task.await.expect("the mutation task did not panic");
        assert!(matches!(result, Ok(OpenResource::Stopped)));
    }

    #[tokio::test]
    async fn a_stop_during_negotiation_returns_stopped_before_started_or_reports() {
        let _config = crate::testing::ConfigDir::new("playback-cancel-during-open");
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Items/movie/PlaybackInfo"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({
                        "MediaSources": [{
                            "Id": "source",
                            "Container": "mkv",
                            "MediaStreams": [],
                            "SupportsDirectPlay": true
                        }],
                        "PlaySessionId": "session"
                    }))
                    .set_delay(Duration::from_secs(2)),
            )
            .expect(1)
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), crate::session::client_info("open-cancel-during")).unwrap();
        let wake = Wake::default();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let (updates_tx, mut updates) = crate::task::channel(&wake);
        let (semantic_tx, _semantic) = crate::task::channel(&wake);
        let mut book = SessionBook::<Running>::new();
        let generation = book.start();
        let (commands_tx, commands_rx) = tokio::sync::mpsc::unbounded_channel();
        let fence = book.fenced_sender(generation, commands_tx);

        let mut session = tokio::spawn(run_session(
            client,
            item("movie"),
            PlayOptions::default(),
            (100., false),
            Default::default(),
            ("account".into(), true),
            player::libmpv::VideoImport::Pixels,
            (Default::default(), Default::default()),
            Channels {
                stop: stop_rx,
                updates: updates_tx,
                semantic: semantic_tx,
                commands: commands_rx,
                fence,
            },
        ));
        let mut observed = false;
        for _ in 0..100 {
            if !server.received_requests().await.expect("recorded requests").is_empty() {
                observed = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        drop(stop_tx);
        let result = match tokio::time::timeout(Duration::from_secs(5), &mut session).await {
            Ok(result) => result.expect("the session task panicked"),
            Err(_) => {
                session.abort();
                let _ = session.await;
                panic!("the cancelled open did not finish");
            }
        };
        assert!(observed, "negotiation did not start");
        let finished = result.expect("the cancelled open ended in an error");
        assert_eq!(finished.final_report.outcome(), SessionOutcome::Stopped);
        assert!(
            !finished.final_report.send_stop(),
            "no start report went out, so no server stop is due"
        );
        assert!(
            updates.drain().next().is_none(),
            "a cancelled open sends no Started update"
        );
        let requests = server.received_requests().await.expect("recorded requests");
        assert_eq!(
            requests.len(),
            1,
            "negotiation is the only server request: {requests:?}"
        );
        assert_eq!(requests[0].url.path(), "/Items/movie/PlaybackInfo");
        server.verify().await;
    }

    #[tokio::test]
    async fn a_language_override_pins_the_version_and_keeps_an_explicit_subtitle_choice() {
        use jellyfin::{Client, PlayMethod, PlaybackInfoRequest};
        use serde_json::json;
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        use super::{LanguageTracks, negotiate_tracks};
        use crate::track_languages::{MediaLanguage, Preference, TrackLanguages};

        let movie = serde_json::from_value(json!({"Id": "movie", "Type": "Movie"})).unwrap();
        let movie_language = MediaLanguage::from_items(&movie, None).unwrap();
        let mut prefs = TrackLanguages::default();
        prefs.movie.audio = Some(Preference::Language("ja".into()));
        prefs.movie.subtitles = Some(Preference::Language("en".into()));
        let options = PlayOptions {
            subtitle: SubtitleChoice::Off,
            ..Default::default()
        };

        for delivered in [true, false] {
            let server = MockServer::start().await;
            let client = Client::new(&server.uri(), crate::session::client_info("track-defaults")).unwrap();
            let response = |id, audio| {
                json!({
                    "PlaySessionId": id,
                    "MediaSources": [{
                        "Id": "version", "SupportsTranscoding": true, "DefaultAudioStreamIndex": audio,
                        "DefaultSubtitleStreamIndex": -1,
                        "TranscodingUrl": format!("/Videos/movie/master.m3u8?AudioStreamIndex={audio}"),
                        "MediaStreams": [
                            {"Index": 1, "Type": "Audio", "Language": "eng"},
                            {"Index": 2, "Type": "Audio", "Language": "jpn"},
                            {"Index": 3, "Type": "Subtitle", "Language": "eng"}
                        ]
                    }]
                })
            };
            Mock::given(method("POST"))
                .and(path("/Items/movie/PlaybackInfo"))
                .and(body_partial_json(json!({
                    "MediaSourceId": "version", "AudioStreamIndex": 2, "SubtitleStreamIndex": -1
                })))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(response("retry", if delivered { 2 } else { 1 })),
                )
                .expect(1)
                .mount(&server)
                .await;
            let (stream, picks) = negotiate_tracks(
                &client,
                "movie",
                PlaybackInfoRequest {
                    subtitle_stream_index: Some(-1),
                    ..Default::default()
                },
                serde_json::from_value(response("initial", 1)).unwrap(),
                |source| LanguageTracks::select(&prefs, Some(&movie_language), source, &options, |_| true),
            )
            .await
            .unwrap();
            assert_eq!(stream.method, PlayMethod::Transcode);
            assert_eq!(
                stream.play_session_id.as_deref(),
                Some(if delivered { "retry" } else { "initial" })
            );
            assert_eq!(picks.audio, delivered.then_some(2));
            assert_eq!(picks.subtitle, None, "explicit subtitle choice wins");
        }
    }

    #[tokio::test]
    async fn a_delivered_audio_survives_a_subtitle_the_server_could_not_deliver() {
        use jellyfin::{Client, PlayMethod, PlaybackInfoRequest};
        use serde_json::json;
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        use super::{LanguageTracks, negotiate_tracks};
        use crate::track_languages::{MediaLanguage, Preference, TrackLanguages};

        let movie = serde_json::from_value(json!({"Id": "movie", "Type": "Movie"})).unwrap();
        let movie_language = MediaLanguage::from_items(&movie, None).unwrap();
        let mut prefs = TrackLanguages::default();
        prefs.movie.audio = Some(Preference::Language("ja".into()));
        prefs.movie.subtitles = Some(Preference::Off);
        let options = PlayOptions::default();

        let server = MockServer::start().await;
        let client = Client::new(&server.uri(), crate::session::client_info("track-defaults")).unwrap();
        // The retry brings the Japanese audio but keeps a PGS subtitle it would encode even
        // though Off was asked for. Only that one override is lost.
        let retry = json!({
            "PlaySessionId": "retry",
            "MediaSources": [{
                "Id": "version", "SupportsTranscoding": true,
                "DefaultAudioStreamIndex": 2, "DefaultSubtitleStreamIndex": 3,
                "TranscodingUrl": "/Videos/movie/master.m3u8?AudioStreamIndex=2",
                "MediaStreams": [
                    {"Index": 1, "Type": "Audio", "Language": "eng"},
                    {"Index": 2, "Type": "Audio", "Language": "jpn"},
                    {"Index": 3, "Type": "Subtitle", "Language": "eng"},
                    {"Index": 4, "Type": "Subtitle", "Language": "eng", "DeliveryMethod": "Encode"}
                ]
            }]
        });
        let initial = json!({
            "PlaySessionId": "initial",
            "MediaSources": [{
                "Id": "version", "SupportsTranscoding": true,
                "DefaultAudioStreamIndex": 1, "DefaultSubtitleStreamIndex": 3,
                "TranscodingUrl": "/Videos/movie/master.m3u8?AudioStreamIndex=1",
                "MediaStreams": [
                    {"Index": 1, "Type": "Audio", "Language": "eng"},
                    {"Index": 2, "Type": "Audio", "Language": "jpn"},
                    {"Index": 3, "Type": "Subtitle", "Language": "eng"}
                ]
            }]
        });
        Mock::given(method("POST"))
            .and(path("/Items/movie/PlaybackInfo"))
            .and(body_partial_json(json!({
                "MediaSourceId": "version", "AudioStreamIndex": 2, "SubtitleStreamIndex": -1
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(retry))
            .expect(1)
            .mount(&server)
            .await;
        let (stream, picks) = negotiate_tracks(
            &client,
            "movie",
            PlaybackInfoRequest::default(),
            serde_json::from_value(initial).unwrap(),
            |source| LanguageTracks::select(&prefs, Some(&movie_language), source, &options, |_| true),
        )
        .await
        .unwrap();
        assert_eq!(stream.method, PlayMethod::Transcode);
        assert_eq!(stream.play_session_id.as_deref(), Some("retry"));
        assert_eq!(picks.audio, Some(2), "the audio that arrived is kept");
        assert_eq!(picks.subtitle, None, "the subtitle that didn't is dropped");
    }

    /// An override that picks the server's own default needs no second request, but it stays the
    /// device's choice so session reports don't overwrite Jellyfin's remembered one.
    #[tokio::test]
    async fn an_override_equal_to_the_server_default_stays_marked_without_renegotiating() {
        use jellyfin::{Client, PlayMethod, PlaybackInfoRequest};
        use serde_json::json;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        use super::{LanguageTracks, negotiate_tracks};
        use crate::track_languages::{MediaLanguage, Preference, TrackLanguages};

        let movie = serde_json::from_value(json!({"Id": "movie", "Type": "Movie"})).unwrap();
        let movie_language = MediaLanguage::from_items(&movie, None).unwrap();
        let mut prefs = TrackLanguages::default();
        prefs.movie.audio = Some(Preference::Language("en".into()));
        let options = PlayOptions::default();
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Items/movie/PlaybackInfo"))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), crate::session::client_info("track-defaults")).unwrap();
        let initial = json!({
            "PlaySessionId": "initial",
            "MediaSources": [{
                "Id": "version", "SupportsDirectPlay": true,
                "DefaultAudioStreamIndex": 1, "DefaultSubtitleStreamIndex": -1,
                "MediaStreams": [
                    {"Index": 1, "Type": "Audio", "Language": "eng"},
                    {"Index": 2, "Type": "Audio", "Language": "jpn"}
                ]
            }]
        });
        let (stream, picks) = negotiate_tracks(
            &client,
            "movie",
            PlaybackInfoRequest::default(),
            serde_json::from_value(initial).unwrap(),
            |source| LanguageTracks::select(&prefs, Some(&movie_language), source, &options, |_| true),
        )
        .await
        .unwrap();
        assert_eq!(stream.method, PlayMethod::DirectPlay);
        assert_eq!(stream.play_session_id.as_deref(), Some("initial"));
        assert_eq!(picks.audio, Some(1), "still the device's choice");
        assert_eq!(picks.subtitle, None);
    }

    /// A slow metadata request can't hold the start: the budget expires and the item's own
    /// metadata answers instead.
    #[tokio::test]
    async fn language_metadata_gives_up_and_uses_the_item_when_the_server_is_slow() {
        use jellyfin::Client;
        use serde_json::json;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        use super::language_metadata;
        use crate::track_languages::MediaKind;

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/Items/movie"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(Duration::from_secs(30))
                    .set_body_json(json!({"Id": "movie", "Type": "Movie", "Tags": ["Anime"]})),
            )
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), crate::session::client_info("track-defaults")).unwrap();
        let item: BaseItemDto = serde_json::from_value(json!({"Id": "movie", "Type": "Movie"})).unwrap();
        let media = language_metadata(&client, &item, None, true, Duration::from_millis(50))
            .await
            .expect("the item's own classification");
        assert_eq!(media.kind, MediaKind::Movie, "the slow Anime tag never arrived");
    }

    /// A pick that matched the first offer's default needs no retry itself, but it stays the
    /// device's choice when the retry for the other track fails or delivers neither.
    #[tokio::test]
    async fn a_pick_that_matched_the_server_default_survives_a_failed_retry() {
        use jellyfin::{Client, PlayMethod, PlaybackInfoRequest};
        use serde_json::json;
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        use super::{LanguageTracks, negotiate_tracks};
        use crate::track_languages::{MediaLanguage, Preference, TrackLanguages};

        let movie = serde_json::from_value(json!({"Id": "movie", "Type": "Movie"})).unwrap();
        let movie_language = MediaLanguage::from_items(&movie, None).unwrap();
        let mut prefs = TrackLanguages::default();
        prefs.movie.audio = Some(Preference::Language("en".into()));
        prefs.movie.subtitles = Some(Preference::Language("fr".into()));
        let options = PlayOptions::default();
        let initial = json!({
            "PlaySessionId": "initial",
            "MediaSources": [{
                "Id": "version", "SupportsDirectPlay": true,
                "DefaultAudioStreamIndex": 1, "DefaultSubtitleStreamIndex": -1,
                "MediaStreams": [
                    {"Index": 1, "Type": "Audio", "Language": "eng"},
                    {"Index": 2, "Type": "Audio", "Language": "jpn"},
                    {"Index": 3, "Type": "Subtitle", "Language": "fre", "IsExternal": true}
                ]
            }]
        });
        // A retry that carries neither the audio the pick matched nor the French subtitles.
        let neither = json!({
            "PlaySessionId": "retry",
            "MediaSources": [{
                "Id": "version", "SupportsDirectPlay": true,
                "DefaultAudioStreamIndex": 2, "DefaultSubtitleStreamIndex": -1,
                "MediaStreams": [{"Index": 2, "Type": "Audio", "Language": "jpn"}]
            }]
        });

        for retry in [None, Some(neither)] {
            let server = MockServer::start().await;
            let client = Client::new(&server.uri(), crate::session::client_info("track-defaults")).unwrap();
            let response = retry.map_or_else(
                || ResponseTemplate::new(500),
                |body| ResponseTemplate::new(200).set_body_json(body),
            );
            Mock::given(method("POST"))
                .and(path("/Items/movie/PlaybackInfo"))
                .and(body_partial_json(
                    json!({"MediaSourceId": "version", "SubtitleStreamIndex": 3}),
                ))
                .respond_with(response)
                .expect(1)
                .mount(&server)
                .await;
            let (stream, picks) = negotiate_tracks(
                &client,
                "movie",
                PlaybackInfoRequest::default(),
                serde_json::from_value(initial.clone()).unwrap(),
                |source| LanguageTracks::select(&prefs, Some(&movie_language), source, &options, |_| true),
            )
            .await
            .unwrap();
            assert_eq!(stream.method, PlayMethod::DirectPlay);
            assert_eq!(stream.play_session_id.as_deref(), Some("initial"));
            assert_eq!(picks.audio, Some(1), "it matched the first offer's own default");
            assert_eq!(picks.subtitle, None, "the retry-dependent pick is dropped");
        }
    }

    #[test]
    fn nothing_is_reported_before_the_start() {
        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        let now = tokio::time::Instant::now();
        for event in [SemanticEvent::Paused(true), SemanticEvent::Seeked, semantic_volume(40.)] {
            assert_eq!(reporting.on_event(&event, &mut report, now), Outgoing::Nothing);
        }
        assert_eq!(command_report(&reporting, &UiCommand::SeekBy(10.)), Outgoing::Nothing);
        // The start report carries what changed meanwhile, so no volume report is pending.
        assert!(report.is_paused && report.volume_level == 40);
        assert_eq!(reporting.volume_due(), None);
        assert_eq!(
            reporting.on_event(&SemanticEvent::FileLoaded, &mut report, now),
            Outgoing::Start
        );
    }

    #[test]
    fn queued_final_position_reaches_reporting_before_exited() {
        let mut queue = PlaybackEventQueue::default();
        for event in [
            SemanticEvent::FileLoaded,
            SemanticEvent::Position(Duration::from_secs(42)),
            SemanticEvent::Exited,
        ] {
            queue.push(event).expect("the sequence is still running");
        }

        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        let now = tokio::time::Instant::now();
        let mut starts = 0;
        for event in queue.drain() {
            if reporting.on_event(&event, &mut report, now) == Outgoing::Start {
                starts += 1;
            }
        }
        assert_eq!(starts, 1);
        assert_eq!(report.position, Ticks(420_000_000));
        assert!(queue.is_exited());
        assert!(reporting.exited());
        assert_eq!(queue.drain().count(), 0);
        assert!(reporting.take_final_report());
        assert!(!reporting.take_final_report());
    }

    #[test]
    fn pauses_seeks_and_track_changes_report_progress() {
        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        let now = tokio::time::Instant::now();
        reporting.on_event(&SemanticEvent::FileLoaded, &mut report, now);
        assert_eq!(
            reporting.on_event(&SemanticEvent::Paused(true), &mut report, now),
            Outgoing::Progress
        );
        assert!(report.is_paused);
        assert_eq!(
            reporting.on_event(&SemanticEvent::Seeked, &mut report, now),
            Outgoing::Progress
        );
        let position = SemanticEvent::Position(Duration::from_secs(5));
        assert_eq!(reporting.on_event(&position, &mut report, now), Outgoing::Nothing);
        assert_eq!(Duration::from(report.position), Duration::from_secs(5));
        assert_eq!(command_report(&reporting, &UiCommand::Audio(2)), Outgoing::Progress);
        assert_eq!(command_report(&reporting, &UiCommand::SetSpeed(1.5)), Outgoing::Nothing);
        assert_eq!(
            command_report(&reporting, &UiCommand::SetVolume(50.)),
            Outgoing::Nothing
        );
        // Following the system stream rides the batched volume report, like the player's own events.
        assert_eq!(
            command_report(&reporting, &UiCommand::SystemVolume(50.)),
            Outgoing::Nothing
        );
    }

    #[test]
    fn the_queues_modes_are_reported_once_applied() {
        use jellyfin::{PlaybackOrder, RepeatMode};

        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        let command = UiCommand::SetQueueModes(RepeatMode::RepeatAll, PlaybackOrder::Shuffle);
        // Before the start report, which carries the modes itself.
        assert_eq!(command_report(&reporting, &command), Outgoing::Nothing);
        reporting.on_event(&SemanticEvent::FileLoaded, &mut report, tokio::time::Instant::now());
        assert_eq!(command_report(&reporting, &command), Outgoing::Progress);
    }

    fn stream(index: i32, kind: MediaStreamType, is_external: bool) -> MediaStream {
        serde_json::from_value(serde_json::json!({
            "Index": index,
            "Type": kind.as_str(),
            "IsExternal": is_external,
        }))
        .unwrap()
    }

    fn source() -> MediaSourceInfo {
        let source: MediaSourceInfo = serde_json::from_value(serde_json::json!({ "Id": "s" })).unwrap();
        MediaSourceInfo {
            media_streams: vec![
                stream(0, MediaStreamType::Subtitle, true),
                stream(1, MediaStreamType::Video, false),
                stream(2, MediaStreamType::Audio, false),
                stream(3, MediaStreamType::Audio, false),
                stream(4, MediaStreamType::Subtitle, false),
                stream(5, MediaStreamType::Subtitle, true),
            ],
            ..source
        }
    }

    #[test]
    fn a_frame_steps_pause_and_seek_go_unreported_but_the_users_own_are_not() {
        use tokio::time::Instant;

        let now = Instant::now();
        let later = |millis| now + Duration::from_millis(millis);
        let (pause, seek) = (SemanticEvent::Paused(false), SemanticEvent::Seeked);
        let mut quiet = StepQuiet::default();
        assert!(!quiet.hushes(&pause, now), "no step, no quiet");

        step_quiet_command(&mut quiet, &UiCommand::FrameStep(true), now);
        assert!(quiet.hushes(&pause, later(100)) && quiet.hushes(&seek, later(100)));
        assert!(
            !quiet.hushes(&semantic_volume(50.), later(100)),
            "only the pause and the seek"
        );
        assert!(!quiet.hushes(&pause, later(700)), "and not for long");

        // A pause, unpause or seek the user asks for inside the window ends it: its echo is
        // reported, as is the one after it.
        for command in [
            UiCommand::TogglePause,
            UiCommand::SetPause(false),
            UiCommand::SeekBy(10.),
            UiCommand::SeekTo(Duration::from_secs(5)),
        ] {
            step_quiet_command(&mut quiet, &UiCommand::FrameStep(true), now);
            step_quiet_command(&mut quiet, &command, later(50));
            assert!(!quiet.hushes(&pause, later(100)), "{command:?}");
            assert!(!quiet.hushes(&seek, later(100)), "{command:?}");
        }
        // Other commands leave it be.
        step_quiet_command(&mut quiet, &UiCommand::FrameStep(false), now);
        step_quiet_command(&mut quiet, &UiCommand::SetVolume(40.), later(50));
        assert!(quiet.hushes(&seek, later(100)));
    }

    fn external(index: i32, path: &str) -> MediaStream {
        let mut stream = stream(index, MediaStreamType::Subtitle, true);
        stream.path = Some(path.into());
        stream
    }

    #[test]
    fn a_downloaded_subtitle_is_found_among_moved_indexes() {
        let with = |streams: Vec<MediaStream>| MediaSourceInfo {
            media_streams: streams,
            ..source()
        };
        let old = with(vec![
            stream(0, MediaStreamType::Video, false),
            external(1, "m.en.srt"),
            external(2, "m.pt.srt"),
        ]);
        // `m.es.srt` sorts between the two, so the Portuguese one moves up.
        let new = with(vec![
            stream(0, MediaStreamType::Video, false),
            external(1, "m.en.srt"),
            external(2, "m.es.srt"),
            external(3, "m.pt.srt"),
        ]);
        let (added, files) = added_subtitle(&old, &[1, 2], &new, None).expect("a new subtitle");
        assert_eq!((added.index, files), (2, vec![1, 3, 2]));
        // Nothing new: the same list again.
        assert!(added_subtitle(&old, &[1, 2], &old, None).is_none());
    }

    #[test]
    fn a_boosted_volume_reports_as_full() {
        assert_eq!(volume_level(player::MAX_VOLUME), 100);
        assert_eq!(volume_level(125.), 100);
    }

    /// A step up stops on 100% before it goes past, and goes on from there; without the boost
    /// 100% is the top.
    #[test]
    fn a_volume_step_stops_on_100_before_the_boost() {
        assert_eq!(step_volume(98., 5., 150.), 100.);
        assert_eq!(step_volume(100., 5., 150.), 105.);
        assert_eq!(step_volume(148., 5., 150.), 150.);
        assert_eq!(step_volume(105., -5., 150.), 100.);
        assert_eq!(step_volume(100., 5., 100.), 100.);
        assert_eq!(step_volume(2., -5., 100.), 0.);
    }

    #[test]
    fn the_reported_volume_is_a_whole_percent() {
        assert_eq!(volume_level(54.6), 55);
        assert_eq!(volume_level(100.4), 100);
        assert_eq!(volume_level(-3.), 0);
        assert_eq!(volume_level(150.), 100);
    }

    #[test]
    fn adjacent_items() {
        let item = |id: &str| -> jellyfin::models::BaseItemDto {
            serde_json::from_value(serde_json::json!({ "Id": id, "Name": id })).expect("item")
        };
        let ids = |pair: (
            Option<jellyfin::models::BaseItemDto>,
            Option<jellyfin::models::BaseItemDto>,
        )| { (pair.0.map(|i| i.id), pair.1.map(|i| i.id)) };
        let items = || vec![item("a"), item("b"), item("c")];
        assert_eq!(ids(adjacent(items(), "b")), (Some("a".into()), Some("c".into())));
        assert_eq!(ids(adjacent(items(), "a")), (None, Some("b".into())));
        assert_eq!(ids(adjacent(items(), "c")), (Some("b".into()), None));
        assert_eq!(ids(adjacent(items(), "x")), (None, None));
    }

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id })).expect("item")
    }

    fn manager() -> PlaybackManager {
        crate::testing::assert_config_dir();
        let client = jellyfin::Client::new("http://localhost:1/", crate::session::client_info("test")).expect("client");
        PlaybackManager::new(&Wake::default(), client, "account".into())
    }

    fn running(manager: &PlaybackManager, generation: u64, id: &str) -> Running {
        running_with_updates(manager, generation, id).0
    }

    fn running_with_updates(
        manager: &PlaybackManager,
        generation: u64,
        id: &str,
    ) -> (Running, crate::task::Sender<SessionUpdate>) {
        let (running, updates, _semantic) = running_with_semantic(manager, generation, id);
        (running, updates)
    }

    fn running_with_semantic(
        manager: &PlaybackManager,
        generation: u64,
        id: &str,
    ) -> (
        Running,
        crate::task::Sender<SessionUpdate>,
        crate::task::Sender<SemanticEvent>,
    ) {
        let (commands, _) = tokio::sync::mpsc::unbounded_channel();
        let (updates_tx, updates) = crate::task::channel(&manager.wake);
        let (semantic_tx, semantic) = crate::task::channel(&manager.wake);
        let updates = manager.book.fenced_subscription(generation, updates);
        let semantic = manager.book.fenced_subscription(generation, semantic);
        (
            Running {
                generation,
                item: item(id),
                attempt: 0,
                options: PlayOptions::default(),
                updates,
                semantic,
                commands,
                volume: 100.,
                muted: false,
                adjustments: Default::default(),
                autoplay: false,
                skip_actions: Default::default(),
                resumed_from: None,
                mpv: true,
            },
            updates_tx,
            semantic_tx,
        )
    }

    fn queued(manager: &PlaybackManager) -> Vec<String> {
        manager.queued().map(|item| item.id.clone()).collect()
    }

    /// Play all on a season: A plays, B, C and D wait.
    fn playing_a_season() -> PlaybackManager {
        let mut manager = manager();
        manager.queue.push_last(["b", "c", "d"].map(item).into());
        manager.start_for_test(item("a"), source());
        manager
    }

    #[test]
    fn loading_the_playing_item_again_keeps_the_queue() {
        // A version switch, a transcode's audio change, a burned-in subtitle and the fall back
        // to software frames all play the same item again, from `Services::reload`, which starts
        // the session without asking the queue to advance.
        let _config = crate::testing::ConfigDir::new("playback-reload-keeps-queue");
        let mut manager = playing_a_season();
        manager.start_session(&item("a"), PlayOptions::default(), 0);
        assert_eq!(queued(&manager), ["b", "c", "d"]);
    }

    #[test]
    fn next_moves_past_the_same_item_queued_twice_in_a_row() {
        let _config = crate::testing::ConfigDir::new("playback-next-moves-past-the-same-item-queued-twi");
        // Play all on [A, A, B]: A plays with [A, B] waiting.
        let mut manager = manager();
        manager.queue.push_last(["a", "b"].map(item).into());
        manager.start_for_test(item("a"), source());
        // Next plays the queue's front, the second A, whose own next is B.
        manager.advance_queue(&item("a"), &PlayOptions::default());
        assert_eq!(queued(&manager), ["b"]);
        manager.start_for_test(item("a"), source());
        // Next again reaches B.
        manager.advance_queue(&item("b"), &PlayOptions::default());
        assert!(queued(&manager).is_empty());
    }

    #[test]
    fn playing_something_else_moves_or_drops_the_queue() {
        let _config = crate::testing::ConfigDir::new("playback-playing-something-else-moves-or-drops-th");
        let mut manager = playing_a_season();
        manager.advance_queue(&item("b"), &PlayOptions::default());
        assert_eq!(queued(&manager), ["c", "d"], "the queue's front moves it on");
        manager.advance_queue(&item("x"), &PlayOptions::default());
        assert!(queued(&manager).is_empty(), "anything else drops it");

        // A SyncPlay group has its own queue; this one stays out of it.
        let mut manager = playing_a_season();
        let group = PlayOptions {
            group_item: Some("entry".into()),
            ..PlayOptions::default()
        };
        manager.advance_queue(&item("x"), &group);
        assert_eq!(queued(&manager), ["b", "c", "d"]);
    }

    #[test]
    fn a_reconnect_keeps_the_tracks_switched_during_playback() {
        let _config = crate::testing::ConfigDir::new("playback-a-reconnect-keeps-the-tracks-switched-du");
        let mut manager = manager();
        manager.start_for_test(item("a"), source());
        let started = PlayOptions {
            start: Some(Duration::ZERO),
            resumed: true,
            ..PlayOptions::default()
        };
        // The session started on its default tracks; the user then switched both (direct play
        // only sends a command, so the options it started with don't know).
        let state = manager.now_playing_mut().expect("the session");
        state.audio = Some(3);
        state.subtitle = SubtitleChoice::Stream(4);

        let position = Ticks::from(Duration::from_secs(90));
        let options = reconnect_options(started.clone(), position, manager.now_playing());
        assert_eq!(options.start, Some(Duration::from(position)));
        assert!(!options.resumed);
        assert_eq!(options.media_source_id.as_deref(), Some("s"));
        assert_eq!(options.audio_stream_index, Some(3));
        assert_eq!(options.subtitle, SubtitleChoice::Stream(4));

        // Without the session's state (it never started), the options stand.
        let kept = PlayOptions {
            audio_stream_index: Some(2),
            subtitle: SubtitleChoice::Off,
            ..started
        };
        let options = reconnect_options(kept, position, None);
        assert_eq!(options.audio_stream_index, Some(2));
        assert_eq!(options.subtitle, SubtitleChoice::Off);
    }

    fn lost() -> Result<Ended, PlaybackError> {
        Ok(Ended::Lost {
            position: Ticks(1),
            message: "gone".into(),
            crashed: false,
        })
    }

    #[test]
    fn core_session_outcomes_keep_shell_messages_and_wire_position() {
        let lost = ended_from_outcome(
            SessionOutcome::Lost {
                position: Duration::from_millis(90_500),
                crashed: true,
            },
            // The shell's original wire value wins, even if it is not exactly representable after
            // a Duration round-trip.
            Ticks(905_000_001),
            Some("engine detail".into()),
        )
        .expect("a lost outcome");
        let Ended::Lost {
            position,
            message,
            crashed,
        } = lost
        else {
            panic!("a lost outcome must stay lost");
        };
        assert_eq!(position, Ticks(905_000_001));
        assert_eq!(message, "engine detail");
        assert!(crashed);

        let early = ended_from_outcome(
            SessionOutcome::Lost {
                position: Duration::from_secs(90),
                crashed: false,
            },
            Ticks(900_000_000),
            None,
        )
        .expect("a clean early EOF");
        let Ended::Lost { message, .. } = early else {
            panic!("a clean early EOF must stay lost");
        };
        assert_eq!(message, "the stream ended early");

        assert!(matches!(
            ended_from_outcome(SessionOutcome::Finished, Ticks::ZERO, None),
            Ok(Ended::Finished)
        ));
        assert!(matches!(
            ended_from_outcome(SessionOutcome::Stopped, Ticks::ZERO, None),
            Ok(Ended::Stopped)
        ));
        assert!(matches!(
            ended_from_outcome(SessionOutcome::Failed, Ticks::ZERO, Some("no".into())),
            Err(PlaybackError::Message(message)) if message == "no"
        ));
    }

    #[test]
    fn a_stopped_session_neither_reconnects_nor_autoplays() {
        assert!(matches!(settle(lost(), true), Ok(Ended::Stopped)));
        assert!(matches!(settle(Ok(Ended::Finished), true), Ok(Ended::Stopped)));
        // Not stopped: the end and all its wire metadata are what they were.
        let Ok(Ended::Lost {
            position,
            message,
            crashed,
        }) = settle(lost(), false)
        else {
            panic!("an unmarked lost stream must stay lost");
        };
        assert_eq!(position, Ticks(1));
        assert_eq!(message, "gone");
        assert!(!crashed);
        assert!(matches!(settle(Ok(Ended::Finished), false), Ok(Ended::Finished)));
        // A failure is still shown with its original message.
        assert!(matches!(
            settle(Err("no".to_owned().into()), true),
            Err(PlaybackError::Message(message)) if message == "no"
        ));
    }

    /// The position only runs on from when the file is loaded, however long that took.
    #[test]
    fn a_slow_start_doesnt_count_as_playback() {
        let _config = crate::testing::ConfigDir::new("playback-slow-start-position");
        let mut manager = manager();
        manager.start_for_test(item("a"), source());
        let state = manager.now_playing_mut().expect("the session");
        state.loading = true;
        state.paused = false;
        state.position = Duration::ZERO;
        state.position_at = std::time::Instant::now() - Duration::from_secs(9);
        state.apply_semantic(&SemanticEvent::FileLoaded);
        assert!(
            state.position_now() < Duration::from_secs(5),
            "{:?}",
            state.position_now()
        );
    }

    /// A file the device can't decode plays again from there, converted by the server, and stays
    /// converted when its tracks change. A stop still wins.
    #[test]
    fn a_file_the_device_cant_decode_plays_on_converted() {
        let _config = crate::testing::ConfigDir::new("playback-undecodable-converts");
        let undecodable = || Ended::Undecodable {
            position: Ticks::from(Duration::from_secs(90)),
            message: "no decoder".into(),
        };
        assert!(matches!(settle(Ok(undecodable()), true), Ok(Ended::Stopped)));

        let server = crate::testing::FixtureServer::start();
        let wake = Wake::default();
        let mut services = crate::services::Services::offline(crate::testing::session(&server), &wake);
        services.playback.start_for_test(item("a"), source());
        let restarted = services.end_session_for_test(Ok(undecodable()), PlayOptions::default());
        assert_eq!(restarted.as_deref(), Some("a"));
        let generation = services.playback.generation();
        let options = services
            .playback
            .book
            .with_mut(generation, |running| running.options.clone())
            .expect("the converted session");
        assert!(options.convert && options.continues);
        assert_eq!(options.start, Some(Duration::from_secs(90)));
        assert_eq!(options.media_source_id.as_deref(), Some("s"));

        let mut manager = manager();
        manager.start_for_test(item("a"), source());
        let state = manager.now_playing_mut().expect("the session");
        assert!(!state.track_options().convert);
        state.stream.converted = true;
        assert!(state.track_options().convert);
    }

    #[test]
    fn a_refused_token_during_playback_is_not_erased_to_a_message() {
        assert!(matches!(
            playback_error(&jellyfin::Error::Unauthorized),
            PlaybackError::Unauthorized
        ));
        assert!(matches!(
            PlaybackError::from(tabbyfin_core::CoreError::new("unauthorized", "shell-error-expired")),
            PlaybackError::Unauthorized
        ));
        assert!(matches!(
            playback_error(&jellyfin::Error::Forbidden),
            PlaybackError::Message(_)
        ));
    }

    /// A 401 from `PlaybackInfo` on start ends the signed-in session after the toast saying why.
    #[test]
    fn a_refused_playback_start_queues_the_toast_then_ends_the_session() {
        let _config = crate::testing::ConfigDir::new("playback-start-401");
        let server = crate::testing::FixtureServer::start();
        server.status("POST", "/Items/movie/PlaybackInfo", 401);
        let wake = Wake::default();
        let mut services = crate::services::Services::offline(crate::testing::session(&server), &wake);
        services.play(&item("movie"), PlayOptions::default());
        let start = std::time::Instant::now();
        loop {
            services.tick();
            if services
                .events
                .iter()
                .any(|event| matches!(event, crate::services::AppEvent::SessionExpired))
            {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "the session never ended");
            std::thread::sleep(Duration::from_millis(10));
        }
        let kinds: Vec<_> = services
            .events
            .iter()
            .map(|event| match event {
                crate::services::AppEvent::Toast(_) => "toast",
                crate::services::AppEvent::SessionExpired => "expired",
                _ => "other",
            })
            .collect();
        let toast = kinds.iter().position(|kind| *kind == "toast");
        let expired = kinds.iter().position(|kind| *kind == "expired");
        assert!(
            matches!((toast, expired), (Some(toast), Some(expired)) if toast < expired),
            "the toast comes before the expiry: {kinds:?}"
        );
    }

    #[test]
    fn a_superseded_pending_start_has_no_registration_or_end_side_effects() {
        let _config = crate::testing::ConfigDir::new("playback-stale-pending-start");
        let server = crate::testing::FixtureServer::start();
        let wake = Wake::default();
        let mut services = crate::services::Services::offline(crate::testing::session(&server), &wake);
        services.playback.start_for_test(item("a"), source());
        let first = services.playback.generation();
        // B claims the slot while A is still pending; A's late registration must not install it.
        let second = services.playback.book.start();
        let user_data = services.user_data;
        services.events.clear();

        assert!(
            !services
                .playback
                .book
                .register(first, running(&services.playback, first, "stale"))
        );
        services.session_ended(first, Ok(Ended::Stopped));
        assert_eq!(services.user_data, user_data);
        assert!(
            services.events.is_empty(),
            "a stale pending start ends no shell side effects"
        );
        assert!(services.playback.book.is_current(second));
        assert_eq!(services.playback.now_playing().map(|state| state.session), Some(first));
    }

    #[test]
    fn started_commits_only_the_current_session_and_its_side_effects() {
        let _config = crate::testing::ConfigDir::new("playback-started-commit");
        let server = crate::testing::FixtureServer::start();
        let wake = Wake::default();
        let mut services = crate::services::Services::offline(crate::testing::session(&server), &wake);
        let started = |id: &str| {
            let mut source = source();
            source.id = id.to_owned();
            SessionUpdate::Started {
                source: Box::new(source),
                video: player::libmpv::VideoOutput::external(),
                audio: None,
                subtitle: SubtitleChoice::Auto,
                stream: Default::default(),
                picture: Box::new(tabbyfin_core::playback::Picture::default()),
            }
        };
        services.playback.start_for_test(item("a"), source());
        let first = services.playback.generation();
        assert!(
            services
                .playback
                .book
                .register(first, running(&services.playback, first, "a"))
        );
        let second = services.playback.book.start();
        assert!(
            services
                .playback
                .book
                .register(second, running(&services.playback, second, "b"))
        );
        services.events.clear();

        services.on_session_update(first, started("stale"));
        let state = services.playback.now_playing().expect("A is still shown");
        assert_eq!(state.session, first);
        assert_eq!(state.source.id, "s");
        assert!(
            !services
                .events
                .iter()
                .any(|event| matches!(event, crate::services::AppEvent::PlaybackStarted))
        );

        services.on_session_update(second, started("current"));
        let state = services.playback.now_playing().expect("B started");
        assert_eq!(state.session, second);
        assert_eq!(state.item.id, "b");
        assert_eq!(state.source.id, "current");
        assert_eq!(
            services
                .events
                .iter()
                .filter(|event| matches!(event, crate::services::AppEvent::PlaybackStarted))
                .count(),
            1
        );
    }

    #[test]
    fn a_cloned_player_command_handle_fences_stale_mutations() {
        let _config = crate::testing::ConfigDir::new("playback-fenced-commands");
        let server = crate::testing::FixtureServer::start();
        let wake = Wake::default();
        let mut services = crate::services::Services::offline(crate::testing::session(&server), &wake);
        let mut first_received = services.playback.start_for_test(item("a"), source());
        let stale = services.playback.now_playing().expect("A is shown").commands();
        let mut second_received = services.playback.start_for_test(item("b"), source());
        let current = services.playback.now_playing().expect("B is shown").commands();

        assert!(matches!(
            stale.send(UiCommand::SetPause(true)),
            Err(UiCommand::SetPause(true))
        ));
        assert!(first_received.try_recv().is_err(), "A receives no stale command");
        current.send(UiCommand::SetPause(false)).unwrap();
        assert!(matches!(second_received.try_recv(), Ok(UiCommand::SetPause(false))));
        stale.send_live(UiCommand::SystemVolume(50.)).unwrap();
        assert!(matches!(
            first_received.try_recv(),
            Ok(UiCommand::SystemVolume(volume)) if volume == 50.
        ));
    }

    #[test]
    fn late_updates_cannot_mutate_retiring_now_playing_during_handover() {
        let _config = crate::testing::ConfigDir::new("playback-retiring-now-playing");
        let server = crate::testing::FixtureServer::start();
        let wake = Wake::default();
        let mut services = crate::services::Services::offline(crate::testing::session(&server), &wake);
        services.playback.start_for_test(item("a"), source());
        let first = services.playback.generation();
        let second = services.playback.book.start();
        assert!(services.playback.book.is_current(second));
        services
            .playback
            .now_playing
            .as_mut()
            .expect("A is still shown")
            .versions
            .push(Version {
                id: "keep".into(),
                name: "keep".into(),
            });

        services.on_session_update(first, SessionUpdate::Details(Box::default()));
        services.on_session_update(
            first,
            SessionUpdate::Stats(Box::new(Stats {
                hwdec: Some("stale".into()),
                ..Default::default()
            })),
        );
        services.on_session_update(first, SessionUpdate::Player(PlayerEvent::Muted(true)));

        let state = services.playback.now_playing.as_ref().expect("A is still shown");
        assert_eq!(state.session, first);
        assert_eq!(state.versions.len(), 1, "stale Details cannot clear A");
        assert!(state.player_stats.is_none(), "stale Stats cannot reach A");
        assert!(!state.muted, "a stale Player event cannot reach A");
    }

    #[test]
    fn a_retiring_sessions_event_cannot_mutate_the_successors_state() {
        let _config = crate::testing::ConfigDir::new("playback-retiring-event");
        let server = crate::testing::FixtureServer::start();
        let wake = Wake::default();
        let mut services = crate::services::Services::offline(crate::testing::session(&server), &wake);
        services.playback.start_for_test(item("a"), source());
        let first = services.playback.generation();
        services.playback.start_for_test(item("b"), source());
        let second = services.playback.generation();
        services.playback.muted = false;

        services.on_session_update(first, SessionUpdate::Player(PlayerEvent::Muted(true)));
        assert!(!services.playback.muted, "the retiring session cannot commit");
        services.on_session_update(second, SessionUpdate::Player(PlayerEvent::Muted(true)));
        assert!(services.playback.muted, "the current session still commits");
    }

    #[test]
    fn a_retiring_end_preserves_the_successors_slot_and_state() {
        let _config = crate::testing::ConfigDir::new("playback-retiring-end");
        let server = crate::testing::FixtureServer::start();
        let wake = Wake::default();
        let mut services = crate::services::Services::offline(crate::testing::session(&server), &wake);
        services.playback.start_for_test(item("a"), source());
        let first = services.playback.generation();
        assert!(
            services
                .playback
                .book
                .register(first, running(&services.playback, first, "a"))
        );
        services.playback.start_for_test(item("b"), source());
        let second = services.playback.generation();
        services.session_ended(first, Ok(Ended::Stopped));
        assert!(services.playback.book.is_current(second));
        assert_eq!(services.playback.generation(), second);
        assert_eq!(
            services.playback.current().map(|state| state.item.id.as_str()),
            Some("b")
        );
        services.on_session_update(second, SessionUpdate::Player(PlayerEvent::Muted(true)));
        assert!(services.playback.muted, "the successor still owns the commit slot");
    }

    #[test]
    fn duplicate_completion_retires_side_effects_only_once() {
        let _config = crate::testing::ConfigDir::new("playback-duplicate-completion");
        let server = crate::testing::FixtureServer::start();
        let wake = Wake::default();
        let mut services = crate::services::Services::offline(crate::testing::session(&server), &wake);
        services.playback.start_for_test(item("a"), source());
        let generation = services.playback.generation();
        let initial_user_data = services.user_data;
        services.events.clear();

        assert!(
            services
                .playback
                .book
                .register(generation, running(&services.playback, generation, "a"))
        );
        services.session_ended(generation, Ok(Ended::Stopped));
        assert_eq!(services.user_data, initial_user_data + 1);
        assert_eq!(
            services
                .events
                .iter()
                .filter(|event| matches!(event, crate::services::AppEvent::PlaybackEnded))
                .count(),
            1
        );
        let user_data = services.user_data;
        let events = services.events.len();

        services.session_ended(generation, Ok(Ended::Stopped));
        assert_eq!(
            services.user_data, user_data,
            "duplicate completion repeats no side effects"
        );
        assert_eq!(services.events.len(), events);
        assert!(!services.playback.book.is_current(generation));
        assert!(matches!(services.playback.book.retire(generation), Retirement::Absent));
    }

    #[test]
    fn quit_drain_applies_updates_sent_after_retirement() {
        let _config = crate::testing::ConfigDir::new("playback-subscription-quit-drain");
        let mut manager = manager();
        let generation = manager.book.start();
        let (running, updates) = running_with_updates(&manager, generation, "a");
        assert!(manager.book.register(generation, running));

        let done = manager.finish();
        assert!(
            updates.send(SessionUpdate::Player(PlayerEvent::Volume(42.))).is_ok(),
            "retirement does not close the subscription"
        );
        assert!(
            updates
                .send(SessionUpdate::Finished(Ok(Ok(unstarted_finished(
                    SessionOutcome::Stopped
                )))))
                .is_ok(),
            "the final message remains deliverable"
        );
        done.recv_timeout(Duration::from_secs(3))
            .expect("the post-retirement drain reaches Finished");
        // Preference stores write off-thread; drain the pending write before reading the file.
        let config = crate::config::Config::update(|_| {}).expect("the pending preference store flushes");
        assert_eq!(config.volume, Some(42.));
    }

    #[test]
    fn semantic_drain_delivers_events_sent_after_retirement() {
        // Mirrors `quit_drain_applies_updates_sent_after_retirement` for the semantic channel:
        // `finish()` drains only the raw updates, so this pins the semantic subscription's
        // post-retirement tail directly — retirement neither closes nor filters delivery, and
        // the drain still tags the session's generation.
        let _config = crate::testing::ConfigDir::new("playback-semantic-quit-drain");
        let mut manager = manager();
        let generation = manager.book.start();
        let (running, _updates, semantic_tx) = running_with_semantic(&manager, generation, "a");
        assert!(manager.book.register(generation, running));

        let Retirement::Registered(mut running) = manager.book.retire(generation) else {
            panic!("the session was registered");
        };
        assert!(
            semantic_tx.send(SemanticEvent::Paused(true)).is_ok(),
            "retirement does not close the semantic subscription"
        );
        let semantic = &mut running.semantic;
        assert_eq!(
            semantic.generation(),
            generation,
            "the drain tags the session's generation"
        );
        assert_eq!(
            semantic.drain().collect::<Vec<_>>(),
            [SemanticEvent::Paused(true)],
            "the post-retirement tail still drains"
        );
    }

    #[test]
    fn the_finished_update_carries_the_core_final_report_whole() {
        // The final-report decision crosses the shell boundary as one core-owned value: the
        // classified outcome, the exact wire report and the stop decision survive the channel,
        // with the shell's error text riding alongside, and the receiving edge derives the same
        // app-typed result the session task used to build.
        let (mut reporting, mut report) = (Reporting::default(), PlaybackReport::default());
        report.item_id = "item".into();
        report.media_source_id = "source".into();
        report.play_session_id = Some("session".into());
        let now = tokio::time::Instant::now();
        reporting.on_event(&SemanticEvent::FileLoaded, &mut report, now);
        reporting.on_event(&SemanticEvent::Position(Duration::from_secs(42)), &mut report, now);
        let outcome = SessionOutcome::Lost {
            position: Duration::from_secs(42),
            crashed: false,
        };
        let final_report = reporting
            .take_session_final(outcome, report)
            .expect("the first completion is delivered");
        let finished = SessionFinished {
            final_report,
            error: Some("the stream ended early".into()),
            undecodable: false,
        };

        let wake = Wake::default();
        let (tx, mut rx) = crate::task::channel(&wake);
        assert!(
            tx.send(SessionUpdate::Finished(Ok(Ok(finished)))).is_ok(),
            "the receiver is alive"
        );
        let Some(SessionUpdate::Finished(Ok(Ok(finished)))) = rx.drain().next() else {
            panic!("the finished update did not survive the channel");
        };
        assert_eq!(finished.final_report.outcome(), outcome);
        assert!(finished.final_report.send_stop(), "a started session owes one stop");
        let report = finished.final_report.report();
        assert_eq!(report.item_id, "item");
        assert_eq!(report.media_source_id, "source");
        assert_eq!(report.play_session_id.as_deref(), Some("session"));
        assert_eq!(Duration::from(report.position), Duration::from_secs(42));
        assert_eq!(finished.error.as_deref(), Some("the stream ended early"));
        // The receiving edge derives the shell's result from those core fields.
        let Ok(Ended::Lost {
            position,
            message,
            crashed: false,
        }) = ended_from_finished(finished)
        else {
            panic!("a lost stream maps to Ended::Lost");
        };
        assert_eq!(position, Ticks(420_000_000), "the wire position survives exactly");
        assert_eq!(message, "the stream ended early");
    }

    #[test]
    fn a_stop_is_remembered_for_its_session_only() {
        let _config = crate::testing::ConfigDir::new("playback-a-stop-is-remembered-for-its-session-onl");
        let mut manager = manager();
        manager.start_for_test(item("a"), source());
        let first = manager.generation();
        assert!(!manager.was_stopped(first));
        // Esc after the loop quit: nothing is running to signal, but the end that arrives later
        // still counts as a stop.
        manager.stop();
        assert!(manager.was_stopped(first));
        // The next session is a deliberate start; the old stop isn't its own.
        manager.start_for_test(item("b"), source());
        assert!(!manager.was_stopped(manager.generation()));
        assert!(manager.was_stopped(first));
    }
}
