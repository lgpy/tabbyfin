//! SyncPlay (watch together) in the app: the group this session is in, and playback while the
//! group controls it.
//!
//! The server owns the group's queue and state. When the queue's current item changes, every
//! member loads it paused and reports `Ready`; the server then sends scheduled commands
//! (unpause, pause, seek, stop) with a `When` in server time, which [`ServerClock`] turns into
//! local time. Local pause, seek and stop become requests ([`GroupRequest`]) instead of acting
//! directly. See `docs/PLAN.md` §5.4.
//!
//! [`SyncPlay`] (`services.syncplay`) is the part that needs nothing else: the group, the
//! server's groups, the queue and the requests the SyncPlay panel makes. What involves playback
//! (loading the group's items, carrying out its commands, `Ready` reports, drift correction) is
//! on [`Services`], below. The server's updates and commands come in through
//! [`Services::on_syncplay_update`] and [`Services::on_syncplay_command`], which the session
//! websocket (`live.rs`) calls.
//!
//! **Timing.** A scheduled command waits on tokio, not on the UI loop, and goes straight to the
//! session's player at its time: the UI checks its timers once a frame, which can be 16 ms
//! apart on a 60 Hz screen (far more on a software renderer), while tokio's timer wakes within
//! a millisecond or two. The UI only hears back through `tick`. Drift correction, which
//! compares positions rather than acting at an exact time, runs from `tick` once a second.
//! Measured with the scripted member: tokio sent commands 0.3–1.9 ms late, the UI loop up to
//! 8 ms late while repainting continuously.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use jellyfin::models::{BaseItemDto, BaseItemKind};
use jellyfin::{
    BufferReport, Client, ClockSample, Command, CommandKind, GroupInfo, GroupUpdate, ItemsQuery, PlayQueue, QueueItem,
    RepeatMode, ServerClock, ShuffleMode, Ticks,
};
use tokio::sync::mpsc;

use crate::i18n::tr;
use crate::playback::{NowPlaying, PlayOptions, UiCommand};
use crate::runtime;
use crate::services::Services;
use crate::task::{self, Deadline, Task};
use crate::toasts::Toast;
use crate::widgets::text::card_text;

/// How often the clock is re-sampled (and the ping reported) while in a group.
const CLOCK_INTERVAL: Duration = Duration::from_secs(60);
/// Samples taken on joining, to start with a good estimate.
const FIRST_SAMPLES: usize = 4;

/// Off by more than this, a member seeks to the group's position before unpausing.
const SEEK_THRESHOLD: Duration = Duration::from_millis(400);
/// Drift correction: how often it checks, when it starts adjusting the speed, when it seeks
/// instead, the largest speed change, and how fast drift is corrected (speed change per
/// second of drift).
const DRIFT_INTERVAL: Duration = Duration::from_secs(1);
const DRIFT_TOLERANCE: f64 = 0.08;
const DRIFT_SEEK: f64 = 1.5;
const MAX_SPEED_CHANGE: f64 = 0.05;
const SPEED_PER_DRIFT: f64 = 0.25;

/// A local control, sent to the group instead.
#[derive(Debug, Clone, Copy)]
pub enum GroupRequest {
    SetPause(bool),
    Seek(Duration),
    Stop,
}

/// A request to the server, run by the request queue ([`SyncPlay::call`]).
type Request = Box<dyn FnOnce(Client) -> BoxFuture<'static, jellyfin::Result<()>> + Send>;

/// A queued request, and who to tell once it's done (quitting waits for the group to be left).
struct Queued {
    request: Request,
    done: Option<std::sync::mpsc::Sender<()>>,
}

/// What background work reports back to the UI, drained in `tick`.
enum Inbound {
    /// A request failed; the user hears about it.
    Failed(jellyfin::Error),
    /// A sample from the clock task.
    Clock(ClockSample),
}

/// The group session's player: which session it is (`NowPlaying::session`), and its restart
/// count when a `Ready` was last due.
#[derive(Debug, Clone, Copy)]
struct Watched {
    session: u64,
    seen: u64,
}

/// The queue's current entry, being fetched to load it.
struct Loading {
    playlist_item_id: String,
    start: Ticks,
    item: Task<jellyfin::Result<BaseItemDto>>,
}

/// The SyncPlay part of [`Services`]: the group, its queue, and what keeps the local player in
/// step with it.
pub struct SyncPlay {
    ctx: egui::Context,
    client: Client,
    /// The group this session is in.
    pub group: Option<GroupInfo>,
    /// Groups on the server, as last listed.
    pub groups: Vec<GroupInfo>,
    /// Why the last listing failed, if it did; cleared when a listing succeeds.
    pub groups_error: Option<String>,
    clock: ServerClock,
    /// The group's queue, as last updated.
    pub queue: Option<PlayQueue>,
    /// Names of the queue's items, by item id (fetched as they're queued).
    pub names: HashMap<String, String>,
    /// The queue entry the local player has loaded (or is loading). `None` too once the group
    /// stopped, which is why [`Self::current`] is kept apart.
    loaded: Option<String>,
    /// The queue entry the group last had as its current one, stopped or not: what tells a
    /// queue edit after a stop (same entry) from a new item to load ([`should_load`]).
    current: Option<String>,
    /// The group was stopped by a `Stop` command while this member had its entry loaded, and no
    /// entry has been loaded since: a `Seek` or `Unpause` then means someone resumed it, and the
    /// item comes back ([`Services::resume_stopped_item`]). Not so when this member's own copy
    /// ended (`loaded` is `None` too then, but the group isn't stopped: others may still be
    /// watching, and their pause or seek must not reopen the credits here).
    stopped: bool,
    /// The queue entry's item being fetched before it's loaded. Replacing it cancels the fetch.
    loading: Option<Loading>,
    /// The group session's player, once it has started.
    watched: Option<Watched>,
    /// Report `Ready` after the player's next restart (load or seek finished).
    ready_due: bool,
    /// This member asked to leave because it can't play the group's item, and the server hasn't
    /// confirmed yet. Queue updates sent meanwhile are ignored: loading one would report
    /// `Buffering` again and hold the group up for a member that's on its way out.
    leaving: bool,
    /// The pending scheduled command, waiting on tokio; it hands back how late it ran. Replacing
    /// it cancels the previous one.
    scheduled: Option<Task<Duration>>,
    clock_task: Option<Task<()>>,
    /// The group's timeline while playing: the position it's at, at a local instant.
    timeline: Option<(Instant, Duration)>,
    /// The playback speed set for drift correction.
    speed: f64,
    /// The next drift check, while a group session plays.
    drift: Deadline,
    listing: Option<Task<jellyfin::Result<Vec<GroupInfo>>>>,
    naming: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
    /// Requests run one at a time, in the order they're made: a `Ready` never overtakes the
    /// `Buffering` before it, nor an unpause the pause before it.
    requests: mpsc::UnboundedSender<Queued>,
    inbox: task::Receiver<Inbound>,
    inbox_sender: task::Sender<Inbound>,
    /// Dev aid: the group `TABBYFIN_SYNCPLAY` joins once the session websocket is connected.
    #[cfg(debug_assertions)]
    debug_join: Option<String>,
}

impl SyncPlay {
    pub fn new(client: Client, ctx: &egui::Context) -> Self {
        let (inbox_sender, inbox) = task::channel(ctx);
        Self {
            ctx: ctx.clone(),
            requests: request_queue(client.clone(), inbox_sender.clone()),
            client,
            group: None,
            groups: Vec::new(),
            groups_error: None,
            clock: ServerClock::default(),
            queue: None,
            names: HashMap::new(),
            loaded: None,
            current: None,
            stopped: false,
            loading: None,
            watched: None,
            ready_due: false,
            leaving: false,
            scheduled: None,
            clock_task: None,
            timeline: None,
            speed: 1.,
            drift: Deadline::default(),
            listing: None,
            naming: None,
            inbox,
            inbox_sender,
            #[cfg(debug_assertions)]
            debug_join: std::env::var("TABBYFIN_SYNCPLAY").ok(),
        }
    }

    /// Dev aid: `TABBYFIN_SYNCPLAY=<group name>` joins that group at startup, creating it
    /// if there's none. Called once the session websocket is connected, since the server
    /// confirms over it.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_join(&mut self) {
        let Some(name) = self.debug_join.take() else {
            return;
        };
        tracing::info!("TABBYFIN_SYNCPLAY: joining {name:?}");
        self.call(move |client| async move {
            let groups = client.syncplay_groups().await?;
            match groups.iter().find(|g| g.group_name == name) {
                Some(group) => client.syncplay_join(&group.group_id).await,
                None => client.syncplay_new(&name).await,
            }
        });
    }

    /// Fetches the server's groups into [`Self::groups`].
    pub fn refresh_groups(&mut self) {
        self.groups_error = None;
        let client = self.client.clone();
        self.listing = Some(Task::spawn(&self.ctx, async move { client.syncplay_groups().await }));
    }

    pub fn create(&self, name: String) {
        self.call(move |client| async move { client.syncplay_new(&name).await });
    }

    pub fn join(&self, group_id: String) {
        self.call(move |client| async move { client.syncplay_join(&group_id).await });
    }

    pub fn leave(&self) {
        self.call(|client| async move { client.syncplay_leave().await });
    }

    /// Quitting the app: leaves the group, if in one, so the others don't wait for this
    /// member. Returns what to wait on for the request to finish, since the process ends right
    /// after.
    pub(crate) fn leave_for_exit(&self) -> Option<std::sync::mpsc::Receiver<()>> {
        self.group.as_ref()?;
        let (done, finished) = std::sync::mpsc::channel();
        let request: Request = Box::new(|client| async move { client.syncplay_leave().await }.boxed());
        self.queue_request(request, Some(done));
        Some(finished)
    }

    /// Plays `items` in order for the whole group.
    pub fn start_items(&self, items: &[BaseItemDto]) {
        let ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
        self.call(move |client| async move { client.syncplay_set_queue(&ids, 0, Ticks::default()).await });
    }

    /// Plays `item` for the whole group, with the next episode queued after it.
    pub fn start_queue(&self, item: &BaseItemDto, start: Ticks) {
        let item = item.clone();
        self.call(move |client| async move {
            let mut ids = vec![item.id.clone()];
            if let (BaseItemKind::Episode, Some(series_id)) = (item.kind, &item.series_id)
                && let Ok(Some(next)) = client.next_episode(series_id, &item.id).await
            {
                ids.push(next.id);
            }
            client.syncplay_set_queue(&ids, 0, start).await
        });
    }

    /// Adds `items` to the group's queue: after the playing entry with `next`, otherwise at
    /// the end.
    pub fn enqueue(&self, items: &[BaseItemDto], next: bool) {
        let ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
        self.call(move |client| async move { client.syncplay_queue(&ids, next).await });
    }

    pub fn request(&self, request: GroupRequest) {
        self.call(move |client| async move {
            match request {
                GroupRequest::SetPause(true) => client.syncplay_pause().await,
                GroupRequest::SetPause(false) => client.syncplay_unpause().await,
                GroupRequest::Seek(position) => client.syncplay_seek(Ticks::from(position)).await,
                GroupRequest::Stop => client.syncplay_stop().await,
            }
        });
    }

    /// Plays another entry of the group's queue (for everyone).
    pub fn play_entry(&self, playlist_item_id: String) {
        self.call(move |client| async move { client.syncplay_set_playlist_item(&playlist_item_id).await });
    }

    /// The entry a skip starts from: the one loaded here, or after a stop or this member's own
    /// end of the item (nothing loaded) the one the group is on, so that an entry queued since
    /// still has a Next.
    fn skip_from(&self) -> Option<&str> {
        self.loaded.as_deref().or(self.current.as_deref())
    }

    /// Moves the group to the entry after (`forward`) or before the one loaded here, on the
    /// group's own queue. At either end of the queue nothing is sent: the server answers a next
    /// at the last entry by stopping the group (what [`Services::group_item_ended`] relies on),
    /// which a skip must not do to everyone. The jellyfin crate has no previous-item request, so
    /// going back plays the entry before directly.
    pub fn skip(&self, forward: bool) {
        let Some(from) = self.skip_from() else {
            return;
        };
        let Some(target) = self.queue.as_ref().and_then(|queue| skip_target(queue, from, forward)) else {
            return;
        };
        if forward {
            let from = from.to_owned();
            self.call(move |client| async move { client.syncplay_next_item(&from).await });
        } else {
            self.play_entry(target.playlist_item_id.clone());
        }
    }

    /// Puts a test's session in a group whose queue is `queue`, with `loaded` as the entry the
    /// local player has loaded.
    #[cfg(test)]
    pub(crate) fn join_for_test(&mut self, queue: PlayQueue, loaded: &str) {
        self.group = Some(GroupInfo {
            group_id: "group".into(),
            group_name: "Movie night".into(),
            state: Default::default(),
            participants: Vec::new(),
        });
        self.queue = Some(queue);
        self.loaded = Some(loaded.to_owned());
        self.current = Some(loaded.to_owned());
    }

    /// Whether [`Self::skip`] has an entry to go to.
    pub fn can_skip(&self, forward: bool) -> bool {
        let Some(from) = self.skip_from() else {
            return false;
        };
        self.queue
            .as_ref()
            .is_some_and(|queue| skip_target(queue, from, forward).is_some())
    }

    pub fn remove_entry(&self, playlist_item_id: String) {
        self.call(move |client| async move { client.syncplay_remove(&[playlist_item_id]).await });
    }

    /// Moves an entry up (`-1`) or down (`1`) the queue.
    pub fn move_entry(&self, playlist_item_id: String, by: isize) {
        let Some(queue) = &self.queue else { return };
        let Some(index) = queue
            .playlist
            .iter()
            .position(|e| e.playlist_item_id == playlist_item_id)
        else {
            return;
        };
        let Some(to) = index.checked_add_signed(by).filter(|to| *to < queue.playlist.len()) else {
            return;
        };
        self.call(move |client| async move { client.syncplay_move(&playlist_item_id, to).await });
    }

    pub fn toggle_shuffle(&self) {
        let mode = match self.queue.as_ref().map(|q| q.shuffle_mode) {
            Some(ShuffleMode::Shuffle) => ShuffleMode::Sorted,
            _ => ShuffleMode::Shuffle,
        };
        self.call(move |client| async move { client.syncplay_set_shuffle(mode).await });
    }

    /// The group's repeat mode.
    pub fn repeat_mode(&self) -> RepeatMode {
        self.queue.as_ref().map_or(RepeatMode::RepeatNone, |q| q.repeat_mode)
    }

    pub fn set_repeat(&self, mode: RepeatMode) {
        self.call(move |client| async move { client.syncplay_set_repeat(mode).await });
    }

    pub fn set_shuffle(&self, on: bool) {
        let mode = if on { ShuffleMode::Shuffle } else { ShuffleMode::Sorted };
        self.call(move |client| async move { client.syncplay_set_shuffle(mode).await });
    }

    /// None, all, one.
    pub fn cycle_repeat(&self) {
        let mode = self
            .queue
            .as_ref()
            .map_or(RepeatMode::RepeatNone, |q| q.repeat_mode)
            .next();
        self.call(move |client| async move { client.syncplay_set_repeat(mode).await });
    }

    /// Queues a request, whose failure the user hears about (a toast, from `tick`). Results
    /// arrive as websocket updates.
    fn call<F, Fut>(&self, request: F)
    where
        F: FnOnce(Client) -> Fut + Send + 'static,
        Fut: Future<Output = jellyfin::Result<()>> + Send + 'static,
    {
        self.queue_request(Box::new(move |client| request(client).boxed()), None);
    }

    fn queue_request(&self, request: Request, done: Option<std::sync::mpsc::Sender<()>>) {
        // The queue runs until `self` is gone, so this doesn't fail.
        let _ = self.requests.send(Queued { request, done });
    }

    /// `Buffering` (`ready: false`) or `Ready` for the loaded queue entry.
    fn report(&self, ready: bool, position: Ticks, is_playing: bool) {
        let Some(playlist_item_id) = self.loaded.clone() else {
            return;
        };
        let report = BufferReport {
            when: self.clock.server_now(),
            position,
            is_playing,
            playlist_item_id,
        };
        tracing::debug!(ready, position = position.as_secs_f64(), "SyncPlay report");
        self.call(move |client| async move {
            if ready {
                client.syncplay_ready(&report).await
            } else {
                client.syncplay_buffering(&report).await
            }
        });
    }

    /// Starts loading the queue's current `entry` here, paused at `start`: reports `Buffering`,
    /// and fetches the item (`load_group_item` plays it). The session before it is no longer
    /// watched, or its next restart (a drift seek, an unpause seek) would report `Ready` for
    /// an item that hasn't loaded.
    fn begin_load(&mut self, entry: QueueItem, start: Ticks) {
        self.loaded = Some(entry.playlist_item_id.clone());
        self.stopped = false;
        self.scheduled = None;
        self.watched = None;
        self.timeline = None;
        self.drift.cancel();
        self.report(false, start, false);
        let client = self.client.clone();
        let item_id = entry.item_id;
        self.loading = Some(Loading {
            playlist_item_id: entry.playlist_item_id,
            start,
            item: Task::spawn(&self.ctx, async move { client.item(&item_id, &[]).await }),
        });
    }

    /// This member's copy of the loaded entry ended: the group moves on from it (the server
    /// ignores the duplicate reports from other members). `current` stays: the next item is
    /// another entry, and with nothing next the group stops with this one still the queue's
    /// current. Not a stop of the group, so nothing here resumes it ([`Self::stopped`]).
    fn item_ended(&mut self, playlist_item_id: &str) {
        self.loaded = None;
        self.stopped = false;
        let id = playlist_item_id.to_owned();
        self.call(move |client| async move { client.syncplay_next_item(&id).await });
    }

    /// The group's `Stop` reached the entry loaded here: nothing is loaded now, and a later
    /// `Seek` or `Unpause` for it brings it back.
    fn stop(&mut self) {
        self.loaded = None;
        self.stopped = true;
        self.scheduled = None;
    }

    /// The entry a `Seek` or `Unpause` `command` resumes here: the one the group was stopped on
    /// by a `Stop` (and not since loaded), when the command is for it.
    fn resumed_entry(&self, command: &Command) -> Option<QueueItem> {
        let stopped =
            self.stopped && self.loaded.is_none() && self.current.as_deref() == Some(&command.playlist_item_id);
        if !stopped || !matches!(command.kind, CommandKind::Seek | CommandKind::Unpause) {
            return None;
        }
        self.queue
            .as_ref()?
            .playlist
            .iter()
            .find(|e| e.playlist_item_id == command.playlist_item_id)
            .cloned()
    }

    /// Fetches the names of queued items not seen yet, for the queue list. Replacing an earlier
    /// fetch loses nothing: the names it would have brought are still missing, so they're asked
    /// for again.
    fn fetch_names(&mut self, queue: &PlayQueue) {
        let mut ids: Vec<String> = queue
            .playlist
            .iter()
            .map(|entry| entry.item_id.clone())
            .filter(|id| !self.names.contains_key(id))
            .collect();
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return;
        }
        let client = self.client.clone();
        self.naming = Some(Task::spawn(&self.ctx, async move {
            let query = ItemsQuery {
                ids,
                ..Default::default()
            };
            client.items(&query).await.map(|result| result.items)
        }));
    }

    /// Samples the server clock now and every minute while in the group, reporting the ping.
    fn start_clock(&mut self) {
        let (client, inbox) = (self.client.clone(), self.inbox_sender.clone());
        self.clock_task = Some(Task::spawn(&self.ctx, async move {
            // The task's own copy, for the ping; the UI's gets the same samples.
            let mut clock = ServerClock::default();
            let mut samples = FIRST_SAMPLES;
            loop {
                for _ in 0..samples {
                    match client.clock_sample().await {
                        Ok(sample) => {
                            clock.add(sample);
                            if inbox.send(Inbound::Clock(sample)).is_err() {
                                return;
                            }
                        }
                        Err(err) => tracing::warn!("server clock sample failed: {err}"),
                    }
                }
                samples = 1;
                if let Some(best) = clock.best() {
                    let ping = best.round_trip.as_millis() as u64;
                    if let Err(err) = client.syncplay_ping(ping).await {
                        tracing::warn!("SyncPlay ping failed: {err}");
                    }
                }
                tokio::time::sleep(CLOCK_INTERVAL).await;
            }
        }));
    }

    /// Sends `commands` to a session's player at the local instant `at`, waiting on tokio (see
    /// the module's doc), or now if that's past. Replaces, so cancels, the command scheduled
    /// before.
    fn schedule(&mut self, at: Instant, player: mpsc::UnboundedSender<UiCommand>, commands: Vec<UiCommand>) {
        if at <= Instant::now() {
            // A timer that's already due still waits for tokio's next tick.
            self.scheduled = None;
            for command in commands {
                let _ = player.send(command);
            }
            return;
        }
        self.scheduled = Some(Task::spawn(&self.ctx, async move {
            tokio::time::sleep_until(at.into()).await;
            let late = at.elapsed();
            for command in commands {
                let _ = player.send(command);
            }
            late
        }));
    }
}

/// Runs SyncPlay's requests one at a time, in order. Not a `Task`: the last ones (leaving the
/// group on sign-out) still go out after the services are gone. It ends once the queue's
/// sender is dropped and everything queued has run.
fn request_queue(client: Client, inbox: task::Sender<Inbound>) -> mpsc::UnboundedSender<Queued> {
    let (sender, mut queue) = mpsc::unbounded_channel::<Queued>();
    runtime::detach(async move {
        while let Some(Queued { request, done }) = queue.recv().await {
            if let Err(err) = request(client.clone()).await {
                tracing::warn!("SyncPlay request failed: {err}");
                let _ = inbox.send(Inbound::Failed(err));
            }
            if let Some(done) = done {
                let _ = done.send(());
            }
        }
    });
    sender
}

/// What drift correction does about `drift` seconds (positive: ahead of the group).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Correction {
    /// Play at this speed (1.0 when close enough).
    Speed(f64),
    /// Too far off to catch up: seek to the group's position.
    Seek,
}

fn correction(drift: f64) -> Correction {
    if drift.abs() > DRIFT_SEEK {
        Correction::Seek
    } else if drift.abs() > DRIFT_TOLERANCE {
        Correction::Speed(1. - (drift * SPEED_PER_DRIFT).clamp(-MAX_SPEED_CHANGE, MAX_SPEED_CHANGE))
    } else {
        Correction::Speed(1.)
    }
}

/// The entry a skip from `from` (a playlist item id) goes to: the one after it, or before it
/// with `!forward`. The ends have none, except on repeat all, where the server wraps round
/// (unless the queue has the one entry, which would only load again).
///
/// On repeat one a forward skip goes to `from` itself, at any position: the server's next-item
/// request doesn't move the queue then, it announces the same entry again with reason
/// `NextItem` and has every member load it again (from Jellyfin's source as remembered, not
/// checked against a server). So the Next button is there, and restarts the entry for the group.
/// Going back plays the entry before directly, which doesn't depend on the repeat mode.
fn skip_target<'a>(queue: &'a PlayQueue, from: &str, forward: bool) -> Option<&'a QueueItem> {
    let index = queue.playlist.iter().position(|entry| entry.playlist_item_id == from)?;
    if forward && queue.repeat_mode == RepeatMode::RepeatOne {
        return queue.playlist.get(index);
    }
    let last = queue.playlist.len() - 1;
    let wraps = queue.repeat_mode == RepeatMode::RepeatAll;
    let target = match (forward, index) {
        (true, index) if index < last => index + 1,
        (false, index) if index > 0 => index - 1,
        (true, _) if wraps => 0,
        (false, _) if wraps => last,
        _ => return None,
    };
    queue
        .playlist
        .get(target)
        .filter(|entry| entry.playlist_item_id != from)
}

/// Whether the failure to load or play the queue entry `failed` is this member's to leave the
/// group over: it is the entry loaded here. One the group has moved past doesn't count, its
/// successor is what the server waits on.
fn failure_holds_group_up(loaded: Option<&str>, failed: &str) -> bool {
    loaded == Some(failed)
}

/// Whether a queue update with this `reason` says "play the current entry now", as opposed to
/// editing the queue around it (`RemoveItems`, `MoveItem`, `Queue`, `QueueNext`, `RepeatMode`,
/// `ShuffleMode`). `NextItem` counts even when the entry is the same one (repeat one, or a
/// queue of one on repeat all): the server re-announces it and marks every member buffering.
fn starts_playback(reason: &str) -> bool {
    matches!(reason, "NewPlaylist" | "SetCurrentItem" | "NextItem" | "PreviousItem")
}

/// Whether a queue update loads its current entry `current` here, from the entry the group last
/// had as current (`last`), the one loaded, and the update's `reason`. An update that says "play
/// the current entry now" does, even when that entry is the one loaded: the server has the group
/// waiting for every member's `Ready` (repeat one's next item, a click on the playing entry), so
/// a member that stayed put would hold everyone up. Otherwise it is a queue edit, which brings
/// nothing back: not merely because nothing is loaded, since that's also so after a stop, when
/// the server keeps the queue and the same current entry, and a shuffle toggle or an added entry
/// must not bring the finished item back; only a new current entry loads.
fn should_load(last: Option<&str>, loaded: Option<&str>, reason: &str, current: &str) -> bool {
    starts_playback(reason) || (loaded != Some(current) && last != Some(current))
}

/// How to carry out an `Unpause`, from the local position, the group's position and how far
/// ahead (`Ok`) or late (`Err`) the command's time is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UnpausePlan {
    /// Seek here first.
    seek: Option<Duration>,
    /// Unpause at the command's time this far ahead; `None`: now, it's late.
    after: Option<Duration>,
    /// The group's position as playback starts.
    from: Duration,
}

fn plan_unpause(local: Duration, position: Duration, delay: Result<Duration, Duration>) -> UnpausePlan {
    let off = |target: Duration| local.abs_diff(target) > SEEK_THRESHOLD;
    match delay {
        // Wait at the group's position, then start exactly at `when`.
        Ok(ahead) => UnpausePlan {
            seek: off(position).then_some(position),
            after: Some(ahead),
            from: position,
        },
        // Late: catch up by however late this is.
        Err(late) => {
            let target = position + late;
            UnpausePlan {
                seek: off(target).then_some(target),
                after: None,
                from: target,
            }
        }
    }
}

/// SyncPlay where it involves playback, and the seam playback (`playback.rs`) calls: whether
/// this session is in a group, and handing the group what's played and the controls.
impl Services {
    /// Whether this session is in a SyncPlay group, which then decides what plays: playing
    /// something gives the group a new queue instead.
    pub fn in_group(&self) -> bool {
        self.syncplay.group.is_some()
    }

    /// A pause, seek or stop from a group session's controls.
    pub(crate) fn group_request(&mut self, request: GroupRequest) {
        self.syncplay.request(request);
    }

    /// Plays `items` in order for the whole group.
    pub(crate) fn group_start_items(&mut self, items: &[BaseItemDto]) {
        self.syncplay.start_items(items);
    }

    /// Plays `item` for the whole group from `start`, with the next episode queued after it.
    pub(crate) fn group_start_queue(&mut self, item: &BaseItemDto, start: Ticks) {
        self.syncplay.start_queue(item, start);
    }

    /// A next (`forward`) or previous from a group session's controls or a remote: the group's
    /// own queue moves, not the series' next episode, which would replace everyone's queue.
    pub(crate) fn group_skip(&mut self, forward: bool) {
        self.syncplay.skip(forward);
    }

    /// Whether the group's queue has an entry for [`Self::group_skip`] to go to.
    pub(crate) fn group_can_skip(&self, forward: bool) -> bool {
        self.syncplay.can_skip(forward)
    }

    /// This member can't play the group's item `playlist_item_id`: it didn't load, didn't start,
    /// or was lost. The server waits for every member to be ready, so a member that stays
    /// "buffering" holds everyone up; leaving is the honest outcome, and the usual "left" notice
    /// follows when the server confirms. Nothing happens when the group has moved on from that
    /// entry meanwhile.
    pub(crate) fn group_item_failed(&mut self, playlist_item_id: &str) {
        if !failure_holds_group_up(self.syncplay.loaded.as_deref(), playlist_item_id) {
            return;
        }
        tracing::warn!("leaving the SyncPlay group: its item can't be played here");
        self.leave_group_playback();
        self.syncplay.leaving = true;
        self.syncplay.leave();
    }

    /// Adds `items` to the group's queue.
    pub(crate) fn group_enqueue(&mut self, items: &[BaseItemDto], next: bool) {
        self.syncplay.enqueue(items, next);
    }

    /// Loads the group's current item again here only (another version, or a transcode
    /// restarted for other tracks). Reports `Buffering`, so the server pauses the others and
    /// remembers the group's position; loads paused; and reports `Ready` once loaded, so the
    /// server resumes everyone (or has this member seek first, if it landed elsewhere).
    pub(crate) fn group_reload(&mut self, item: &BaseItemDto, mut options: PlayOptions) {
        let syncplay = &mut self.syncplay;
        let Some(group_item) = syncplay.loaded.clone() else {
            return;
        };
        options.group_item = Some(group_item);
        options.start_paused = true;
        syncplay.scheduled = None;
        // The session being replaced counts as loaded; `Ready` is the new one's to report,
        // once it starts (`group_playback_started`).
        syncplay.watched = None;
        syncplay.drift.cancel();
        syncplay.ready_due = true;
        syncplay.report(false, options.start.map(Ticks::from).unwrap_or_default(), false);
        self.play(item, options);
    }

    /// The group's item ended here: move the group on to the next one (the server ignores
    /// the duplicate reports from other members).
    pub(crate) fn group_item_ended(&mut self, playlist_item_id: &str) {
        self.syncplay.item_ended(playlist_item_id);
    }

    /// A session started (`self.playback.now_playing()` is its state). The group session's
    /// player is watched for restarts, to report `Ready`, and kept on the group's timeline.
    pub(crate) fn group_playback_started(&mut self) {
        let Some(state) = self.playback.now_playing() else {
            return;
        };
        let Some(group_item) = &state.group_item else {
            return;
        };
        if self.syncplay.loaded.as_ref() != Some(group_item) {
            // The group was left (or stopped) while this loaded: nobody controls it now. One
            // the group moved past is replaced as soon as its successor loads.
            if self.syncplay.loaded.is_none() {
                tracing::info!("stopping a SyncPlay item that loaded after the group stopped");
                self.stop_playback();
            }
            return;
        }
        self.syncplay.watched = Some(Watched {
            session: state.session,
            seen: 0,
        });
        self.syncplay.speed = 1.;
        self.syncplay.drift.set(DRIFT_INTERVAL);
    }

    /// A `SyncPlayGroupUpdate` from the session websocket.
    pub fn on_syncplay_update(&mut self, update: GroupUpdate) {
        tracing::debug!(?update, "SyncPlay update");
        match update {
            GroupUpdate::GroupJoined(group) => {
                self.syncplay.leaving = false;
                self.toast(Toast::info(tr!("syncplay-joined", group = group.group_name.clone())));
                self.syncplay.group = Some(group);
                self.syncplay.start_clock();
                // The group's queue is what plays now, not the local one's history.
                self.refresh_next();
            }
            GroupUpdate::GroupLeft | GroupUpdate::NotInGroup => {
                self.syncplay.leaving = false;
                if let Some(group) = self.syncplay.group.take() {
                    self.toast(Toast::info(tr!("syncplay-left", group = group.group_name)));
                }
                self.leave_group_playback();
                self.refresh_next();
            }
            GroupUpdate::GroupDoesNotExist => {
                self.toast(Toast::info(tr!("syncplay-gone")));
                self.syncplay.refresh_groups();
            }
            GroupUpdate::LibraryAccessDenied => {
                self.toast(Toast::info(tr!("syncplay-no-access")));
            }
            GroupUpdate::UserJoined(user) => {
                if let Some(group) = &mut self.syncplay.group {
                    group.participants.push(user.clone());
                }
                self.toast(Toast::info(tr!("syncplay-user-joined", user = user)));
            }
            GroupUpdate::UserLeft(user) => {
                if let Some(group) = &mut self.syncplay.group
                    && let Some(i) = group.participants.iter().position(|p| *p == user)
                {
                    group.participants.remove(i);
                }
                self.toast(Toast::info(tr!("syncplay-user-left", user = user)));
            }
            GroupUpdate::StateUpdate { state, .. } => {
                if let Some(group) = &mut self.syncplay.group {
                    group.state = state;
                }
            }
            GroupUpdate::PlayQueue(queue) => self.on_group_queue(queue),
        }
    }

    /// A `Seek` or `Unpause` for the entry the group was stopped on (by a `Stop`, not by this
    /// member's copy ending: [`SyncPlay::resumed_entry`]): someone resumed it. The queue doesn't
    /// change then, so no update brings the item back; load it here, paused, and report `Ready`,
    /// which the server answers by resuming everyone (or this member alone, when the group is
    /// already playing).
    fn resume_stopped_item(&mut self, command: &Command) {
        let Some(entry) = self.syncplay.resumed_entry(command) else {
            return;
        };
        tracing::info!("SyncPlay: resuming the item the group stopped on");
        self.syncplay.begin_load(entry, command.position);
    }

    /// A `SyncPlayCommand` from the session websocket, carried out on the group session's
    /// player at the command's time.
    pub fn on_syncplay_command(&mut self, command: Command) {
        let delay = self
            .syncplay
            .clock
            .to_local(command.when)
            .duration_since(SystemTime::now())
            .map_err(|late| late.duration());
        tracing::info!(
            command = ?command.kind,
            position = command.position.as_secs_f64(),
            lead_ms = match &delay {
                Ok(ahead) => ahead.as_millis() as i64,
                Err(late) => -(late.as_millis() as i64),
            },
            "SyncPlay command"
        );
        if self.syncplay.loaded.as_deref() != Some(command.playlist_item_id.as_str()) {
            self.resume_stopped_item(&command);
            tracing::debug!(loaded = ?self.syncplay.loaded, "SyncPlay command for another item");
            return;
        }
        let Some(state) = self.group_player() else {
            tracing::debug!("SyncPlay command before the player started");
            return;
        };
        let (local_position, player) = (state.position, state.commands());
        let send = |command: UiCommand| {
            let _ = player.send(command);
        };
        let position: Duration = command.position.into();
        if command.kind != CommandKind::Unpause {
            self.syncplay.timeline = None;
            self.set_group_speed(1.);
        }
        match command.kind {
            CommandKind::Unpause => {
                let plan = plan_unpause(local_position, position, delay);
                if let Some(target) = plan.seek {
                    send(UiCommand::SeekTo(target));
                }
                let start = Instant::now() + plan.after.unwrap_or_default();
                self.syncplay.timeline = Some((start, plan.from));
                if plan.after.is_some() {
                    let start = start + debug_skew();
                    self.syncplay
                        .schedule(start, player.clone(), vec![UiCommand::SetPause(false)]);
                } else {
                    self.syncplay.scheduled = None;
                    send(UiCommand::SetPause(false));
                }
            }
            CommandKind::Pause => {
                let at = Instant::now() + delay.unwrap_or_default();
                let commands = vec![UiCommand::SetPause(true), UiCommand::SeekTo(position)];
                self.syncplay.schedule(at, player.clone(), commands);
            }
            CommandKind::Seek => {
                self.syncplay.scheduled = None;
                send(UiCommand::SetPause(true));
                send(UiCommand::SeekTo(position));
                self.syncplay.report(false, command.position, false);
                self.syncplay.ready_due = true;
                self.mark_restart_seen();
            }
            CommandKind::Stop => {
                self.syncplay.stop();
                self.stop_playback();
            }
        }
    }

    /// SyncPlay's background work, from [`Services::tick`] after playback's (so a session that
    /// just started is known): what the requests and the clock sent back, the fetches, the
    /// scheduled command finishing, `Ready` after a restart, and the drift check.
    pub(crate) fn tick_syncplay(&mut self) {
        let inbound: Vec<Inbound> = self.syncplay.inbox.drain().collect();
        for message in inbound {
            match message {
                Inbound::Failed(err) => {
                    // The leave may be what failed; the group's updates count again.
                    self.syncplay.leaving = false;
                    let message = self.handle_error(&err);
                    self.toast(Toast::error(tr!("syncplay-error", message = message)));
                }
                Inbound::Clock(sample) => self.syncplay.clock.add(sample),
            }
        }

        if let Some(result) = self.syncplay.listing.as_mut().and_then(Task::poll) {
            self.syncplay.listing = None;
            match result {
                Ok(groups) => {
                    self.syncplay.groups = groups;
                    self.syncplay.groups_error = None;
                }
                Err(err) => {
                    let message = crate::session::describe_error(&err);
                    tracing::warn!("couldn't list SyncPlay groups: {message}");
                    self.syncplay.groups_error = Some(message.clone());
                    // The toast goes first: a 401 ends the session on the next event, and the
                    // toast says what failed.
                    self.toast(Toast::error(tr!("syncplay-error", message = message)));
                    if matches!(err, jellyfin::Error::Unauthorized) {
                        self.handle_error(&err);
                    }
                }
            }
        }
        let syncplay = &mut self.syncplay;
        if let Some(result) = syncplay.naming.as_mut().and_then(Task::poll) {
            syncplay.naming = None;
            match result {
                Ok(items) => {
                    for item in items {
                        // Episodes read "Series · S1:E2 · Name".
                        let (title, detail) = card_text(&item);
                        let name = match item.kind {
                            BaseItemKind::Episode => format!("{title} · {detail}"),
                            _ => title,
                        };
                        syncplay.names.insert(item.id, name);
                    }
                }
                Err(err) => tracing::warn!("couldn't name the group's queue: {err}"),
            }
        }
        if let Some(late) = syncplay.scheduled.as_mut().and_then(Task::poll) {
            syncplay.scheduled = None;
            tracing::debug!(late_us = late.as_micros() as u64, "SyncPlay scheduled command sent");
        }
        self.load_group_item();

        if self.syncplay.watched.is_some() && self.group_player().is_none() {
            // The group session ended or another took its place: nothing left to watch.
            self.syncplay.watched = None;
            self.syncplay.drift.cancel();
        }
        self.check_ready();
        let syncplay = &mut self.syncplay;
        if syncplay.drift.fire(&syncplay.ctx) {
            syncplay.drift.set(DRIFT_INTERVAL);
            self.correct_drift();
        }
    }

    /// Plays the queue's current entry once its item is fetched, paused at the group's
    /// position, unless the group has moved on meanwhile.
    fn load_group_item(&mut self) {
        let Some(result) = self.syncplay.loading.as_mut().and_then(|loading| loading.item.poll()) else {
            return;
        };
        let Some(Loading {
            playlist_item_id,
            start,
            ..
        }) = self.syncplay.loading.take()
        else {
            return;
        };
        match result {
            Ok(item) if self.syncplay.loaded.as_ref() == Some(&playlist_item_id) => {
                self.syncplay.ready_due = true;
                let options = PlayOptions {
                    start: Some(Duration::from(start)),
                    start_paused: true,
                    group_item: Some(playlist_item_id),
                    ..Default::default()
                };
                self.play(&item, options);
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!("couldn't load the group's item: {err}");
                let message = self.handle_error(&err);
                self.toast(Toast::error(tr!("syncplay-load-failed", message = message)));
                self.group_item_failed(&playlist_item_id);
            }
        }
    }

    /// Loads the queue's current item when it changes (paused, at the group's position).
    fn on_group_queue(&mut self, queue: PlayQueue) {
        let syncplay = &mut self.syncplay;
        if syncplay.leaving {
            return;
        }
        syncplay.fetch_names(&queue);
        let current = queue.current().cloned();
        let start = queue.start_position_ticks;
        let reason = queue.reason.clone();
        syncplay.queue = Some(queue);
        let Some(current) = current else {
            self.leave_group_playback();
            return;
        };
        let load = should_load(
            syncplay.current.as_deref(),
            syncplay.loaded.as_deref(),
            &reason,
            &current.playlist_item_id,
        );
        syncplay.current = Some(current.playlist_item_id.clone());
        if !load {
            return;
        }
        if syncplay.loaded.as_deref() == Some(current.playlist_item_id.as_str()) {
            self.restart_loaded_entry(current, start);
        } else {
            syncplay.begin_load(current, start);
        }
    }

    /// The group plays the entry loaded here again from `start` (repeat one's next item, a click
    /// on the playing entry): the server has everyone buffering and waits for `Ready`. A started
    /// player seeks back, paused, and reports `Ready` once it has, as for a `Seek` command,
    /// rather than being torn down and fetched again; one still loading takes `start` for the
    /// load under way, or is loaded again when its session hasn't started yet.
    ///
    /// The server's repeat-one behaviour (the same entry announced again) is from memory of its
    /// source, not from a run.
    fn restart_loaded_entry(&mut self, entry: QueueItem, start: Ticks) {
        let syncplay = &mut self.syncplay;
        if let Some(loading) = syncplay
            .loading
            .as_mut()
            .filter(|loading| loading.playlist_item_id == entry.playlist_item_id)
        {
            loading.start = start;
            return;
        }
        if self.group_player().is_none_or(|state| state.loading) {
            self.syncplay.begin_load(entry, start);
            return;
        }
        tracing::info!("SyncPlay: the group plays the loaded item again");
        self.syncplay.scheduled = None;
        self.syncplay.timeline = None;
        self.set_group_speed(1.);
        if let Some(state) = self.group_player() {
            state.send(UiCommand::SetPause(true));
            state.send(UiCommand::SeekTo(start.into()));
        }
        self.syncplay.report(false, start, false);
        self.syncplay.ready_due = true;
        self.mark_restart_seen();
    }

    /// Stops following the group: cancels scheduled commands and stops a group playback.
    fn leave_group_playback(&mut self) {
        let syncplay = &mut self.syncplay;
        syncplay.scheduled = None;
        syncplay.queue = None;
        syncplay.names.clear();
        syncplay.naming = None;
        syncplay.current = None;
        syncplay.stopped = false;
        syncplay.loading = None;
        syncplay.ready_due = false;
        syncplay.drift.cancel();
        syncplay.timeline = None;
        let watched = syncplay.watched.take();
        if syncplay.loaded.take().is_some() && watched.is_some() {
            self.stop_playback();
        }
        if self.syncplay.group.is_none() {
            self.syncplay.clock_task = None;
        }
    }

    /// The group session's player state, while it's the one playing.
    fn group_player(&self) -> Option<&NowPlaying> {
        let watched = self.syncplay.watched?;
        self.playback
            .now_playing()
            .filter(|state| state.session == watched.session)
    }

    /// Reports `Ready` once the group session's player has restarted (finished loading or
    /// seeking) since it was due.
    fn check_ready(&mut self) {
        if !self.syncplay.ready_due {
            return;
        }
        let Some(watched) = self.syncplay.watched else {
            return;
        };
        let Some(state) = self.group_player() else {
            return;
        };
        if state.restarts > watched.seen && !state.loading {
            tracing::trace!(
                restarts = state.restarts,
                seen = watched.seen,
                "SyncPlay player restarted"
            );
            let (position, playing, restarts) = (Ticks::from(state.position), !state.paused, state.restarts);
            self.syncplay.ready_due = false;
            self.syncplay.watched = Some(Watched {
                seen: restarts,
                ..watched
            });
            self.syncplay.report(true, position, playing);
        }
    }

    /// Restarts so far don't count towards the next `Ready`.
    fn mark_restart_seen(&mut self) {
        let Some(restarts) = self.group_player().map(|state| state.restarts) else {
            return;
        };
        if let Some(watched) = &mut self.syncplay.watched {
            watched.seen = restarts;
        }
    }

    /// Keeps the local player on the group's timeline while playing: small drift is evened
    /// out by playing slightly faster or slower (mpv keeps the pitch), large drift by seeking.
    fn correct_drift(&mut self) {
        let Some((anchor_at, anchor)) = self.syncplay.timeline else {
            return;
        };
        let Some(state) = self.group_player() else {
            return;
        };
        let now = Instant::now();
        // Wait for a position reported since playback started.
        if now < anchor_at || state.position_at <= anchor_at || state.paused || state.loading {
            return;
        }
        let expected = anchor + (now - anchor_at);
        let local = state.position + (now - state.position_at).mul_f64(self.syncplay.speed);
        let drift = local.as_secs_f64() - expected.as_secs_f64();
        tracing::debug!(
            drift_ms = (drift * 1000.) as i64,
            speed = self.syncplay.speed,
            "SyncPlay drift"
        );
        let speed = match correction(drift) {
            Correction::Seek => {
                state.send(UiCommand::SeekTo(expected));
                1.
            }
            Correction::Speed(speed) => speed,
        };
        self.set_group_speed(speed);
    }

    fn set_group_speed(&mut self, speed: f64) {
        if (speed - self.syncplay.speed).abs() < 0.001 {
            return;
        }
        self.syncplay.speed = speed;
        if let Some(state) = self.group_player() {
            state.send(UiCommand::SetSpeed(speed));
        }
    }
}

/// Dev aid: `TABBYFIN_SYNCPLAY_SKEW_MS=800` starts playback that much after the group, to
/// watch drift correction catch up.
fn debug_skew() -> Duration {
    if !cfg!(debug_assertions) {
        return Duration::ZERO;
    }
    std::env::var("TABBYFIN_SYNCPLAY_SKEW_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant, SystemTime};

    use jellyfin::{Command, CommandKind, PlayQueue, QueueItem, RepeatMode, Ticks};

    use super::{
        Correction, Services, SyncPlay, UnpausePlan, correction, failure_holds_group_up, plan_unpause, should_load,
        skip_target,
    };

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    #[test]
    fn small_drift_is_left_alone() {
        assert_eq!(correction(0.05), Correction::Speed(1.));
        assert_eq!(correction(-0.08), Correction::Speed(1.));
    }

    #[test]
    fn drift_is_evened_out_by_speed_up_to_five_percent() {
        // Ahead plays slower, behind faster, by a quarter of the drift per second.
        assert_eq!(correction(0.1), Correction::Speed(1. - 0.025));
        assert_eq!(correction(-0.1), Correction::Speed(1. + 0.025));
        assert_eq!(correction(0.8), Correction::Speed(0.95));
        assert_eq!(correction(-1.5), Correction::Speed(1.05));
    }

    #[test]
    fn large_drift_seeks() {
        assert_eq!(correction(1.6), Correction::Seek);
        assert_eq!(correction(-3.), Correction::Seek);
    }

    #[test]
    fn an_unpause_ahead_waits_at_the_groups_position() {
        // Close enough: no seek.
        let plan = plan_unpause(secs(10.2), secs(10.), Ok(secs(0.5)));
        assert_eq!(
            plan,
            UnpausePlan {
                seek: None,
                after: Some(secs(0.5)),
                from: secs(10.)
            }
        );
        // Further off than 0.4 s: seek there first.
        let plan = plan_unpause(secs(12.), secs(10.), Ok(secs(0.5)));
        assert_eq!(plan.seek, Some(secs(10.)));
        assert_eq!(plan.after, Some(secs(0.5)));
    }

    #[test]
    fn a_late_unpause_catches_up_by_the_lateness() {
        let plan = plan_unpause(secs(10.), secs(10.), Err(secs(1.)));
        assert_eq!(
            plan,
            UnpausePlan {
                seek: Some(secs(11.)),
                after: None,
                from: secs(11.)
            }
        );
        // A little late: start now without seeking, on the group's timeline.
        let plan = plan_unpause(secs(10.), secs(10.), Err(secs(0.1)));
        assert_eq!(plan.seek, None);
        assert_eq!(plan.from, secs(10.1));
    }

    /// Loads for an update the way `on_group_queue` does: `last` and `loaded` move with it, and
    /// a stop clears `loaded` only.
    struct Member {
        last: Option<String>,
        loaded: Option<String>,
    }

    impl Member {
        fn queue(&mut self, reason: &str, current: &str) -> bool {
            let load = should_load(self.last.as_deref(), self.loaded.as_deref(), reason, current);
            self.last = Some(current.to_owned());
            if load {
                self.loaded = Some(current.to_owned());
            }
            load
        }

        fn stop(&mut self) {
            self.loaded = None;
        }
    }

    fn member() -> Member {
        Member {
            last: None,
            loaded: None,
        }
    }

    #[test]
    fn the_first_update_loads_and_the_same_entry_again_does_not() {
        let mut m = member();
        assert!(m.queue("NewPlaylist", "a"));
        assert!(!m.queue("ShuffleMode", "a"));
        assert!(!m.queue("Queue", "a"));
    }

    #[test]
    fn a_play_request_for_the_loaded_entry_loads_it_again() {
        // Repeat one's next item is announced for the entry every member has loaded, and the
        // server waits for each to report ready.
        for reason in ["NewPlaylist", "SetCurrentItem", "NextItem", "PreviousItem"] {
            let mut m = member();
            assert!(m.queue("NewPlaylist", "a"));
            assert!(m.queue(reason, "a"), "{reason}");
        }
        // Edits around it never do.
        for reason in [
            "RemoveItems",
            "MoveItem",
            "Queue",
            "QueueNext",
            "RepeatMode",
            "ShuffleMode",
        ] {
            let mut m = member();
            assert!(m.queue("NewPlaylist", "a"));
            assert!(!m.queue(reason, "a"), "{reason}");
        }
    }

    #[test]
    fn joining_a_group_loads_whatever_its_reason() {
        for reason in ["NewPlaylist", "SetCurrentItem", "Queue", "RepeatMode"] {
            assert!(member().queue(reason, "a"), "{reason}");
        }
    }

    #[test]
    fn queue_edits_after_a_stop_do_not_bring_the_item_back() {
        for reason in [
            "ShuffleMode",
            "RepeatMode",
            "Queue",
            "QueueNext",
            "RemoveItems",
            "MoveItem",
        ] {
            let mut m = member();
            assert!(m.queue("NewPlaylist", "a"));
            m.stop();
            assert!(!m.queue(reason, "a"), "{reason}");
            // Nor the next edit.
            assert!(!m.queue(reason, "a"), "{reason}");
        }
    }

    #[test]
    fn a_new_current_entry_loads() {
        let mut m = member();
        assert!(m.queue("NewPlaylist", "a"));
        assert!(m.queue("NextItem", "b"));
        // An edit that moves the current entry (removing the playing one) loads the new one.
        assert!(m.queue("RemoveItems", "c"));
        // Also after a stop.
        m.stop();
        assert!(m.queue("Queue", "d"));
    }

    fn queue_of(entries: &[&str], repeat: RepeatMode) -> PlayQueue {
        PlayQueue {
            reason: "NewPlaylist".into(),
            playlist: entries
                .iter()
                .map(|id| QueueItem {
                    item_id: format!("item-{id}"),
                    playlist_item_id: (*id).into(),
                })
                .collect(),
            playing_item_index: 0,
            start_position_ticks: Default::default(),
            is_playing: true,
            shuffle_mode: Default::default(),
            repeat_mode: repeat,
        }
    }

    fn target<'a>(queue: &'a PlayQueue, from: &str, forward: bool) -> Option<&'a str> {
        skip_target(queue, from, forward).map(|entry| entry.playlist_item_id.as_str())
    }

    #[test]
    fn next_and_previous_move_along_the_groups_queue() {
        let queue = queue_of(&["a", "b", "c"], RepeatMode::RepeatNone);
        assert_eq!(target(&queue, "b", true), Some("c"));
        assert_eq!(target(&queue, "b", false), Some("a"));
        assert_eq!(target(&queue, "a", true), Some("b"));
    }

    #[test]
    fn next_and_previous_at_the_ends_of_the_queue_send_nothing() {
        // A next at the last entry would make the server stop the group.
        let queue = queue_of(&["a", "b", "c"], RepeatMode::RepeatNone);
        assert_eq!(target(&queue, "c", true), None);
        assert_eq!(target(&queue, "a", false), None);
        // Repeat one doesn't go back past the first entry either.
        let queue = queue_of(&["a", "b"], RepeatMode::RepeatOne);
        assert_eq!(target(&queue, "a", false), None);
        // A film alone in the queue has nothing to skip to.
        let queue = queue_of(&["a"], RepeatMode::RepeatNone);
        assert_eq!(target(&queue, "a", true), None);
        assert_eq!(target(&queue, "a", false), None);
    }

    #[test]
    fn on_repeat_one_next_restarts_the_entry_as_the_server_does() {
        // The server doesn't move on repeat one: it announces the same entry again, whether it
        // is in the middle of the queue, the last, or alone.
        let queue = queue_of(&["a", "b", "c"], RepeatMode::RepeatOne);
        assert_eq!(target(&queue, "b", true), Some("b"));
        assert_eq!(target(&queue, "c", true), Some("c"));
        // Going back plays the entry before directly.
        assert_eq!(target(&queue, "b", false), Some("a"));
        let queue = queue_of(&["a"], RepeatMode::RepeatOne);
        assert_eq!(target(&queue, "a", true), Some("a"));
    }

    #[test]
    fn repeat_all_wraps_round_unless_the_queue_is_one_entry() {
        let queue = queue_of(&["a", "b", "c"], RepeatMode::RepeatAll);
        assert_eq!(target(&queue, "c", true), Some("a"));
        assert_eq!(target(&queue, "a", false), Some("c"));
        let queue = queue_of(&["a"], RepeatMode::RepeatAll);
        assert_eq!(target(&queue, "a", true), None);
    }

    #[test]
    fn a_skip_from_an_entry_not_in_the_queue_goes_nowhere() {
        let queue = queue_of(&["a", "b"], RepeatMode::RepeatAll);
        assert_eq!(target(&queue, "gone", true), None);
        assert_eq!(target(&queue_of(&[], RepeatMode::RepeatNone), "a", true), None);
    }

    #[test]
    fn only_a_failure_of_the_loaded_entry_leaves_the_group() {
        assert!(failure_holds_group_up(Some("a"), "a"));
        // The group moved on to "b" while "a" failed: "b" is what the server waits for.
        assert!(!failure_holds_group_up(Some("b"), "a"));
        // Stopped or already left: nothing is waiting.
        assert!(!failure_holds_group_up(None, "a"));
    }

    #[test]
    fn a_play_request_for_the_stopped_entry_loads_it_again() {
        for reason in ["NewPlaylist", "SetCurrentItem", "NextItem", "PreviousItem"] {
            let mut m = member();
            assert!(m.queue("NewPlaylist", "a"));
            m.stop();
            assert!(m.queue(reason, "a"), "{reason}");
        }
    }

    fn syncplay() -> SyncPlay {
        let client = jellyfin::Client::new("http://localhost:1/", crate::session::client_info("test")).expect("client");
        SyncPlay::new(client, &egui::Context::default())
    }

    fn command(kind: CommandKind, entry: &str) -> Command {
        Command {
            kind,
            playlist_item_id: entry.into(),
            when: SystemTime::now(),
            position: Ticks::default(),
        }
    }

    #[test]
    fn next_after_the_last_entry_ended_follows_an_entry_queued_since() {
        let mut syncplay = syncplay();
        syncplay.join_for_test(queue_of(&["a"], RepeatMode::RepeatNone), "a");
        assert!(!syncplay.can_skip(true), "nothing is queued after the last entry");
        // The group stopped (or this member's copy ended): nothing is loaded, "a" is still current.
        syncplay.stop();
        assert!(!syncplay.can_skip(true));
        // Someone queues another entry; the group stays on "a".
        syncplay.queue = Some(queue_of(&["a", "b"], RepeatMode::RepeatNone));
        assert!(syncplay.can_skip(true), "Next goes to the new entry");
        assert!(!syncplay.can_skip(false));
        // The same after the member's own copy ended.
        let mut syncplay = self::syncplay();
        syncplay.join_for_test(queue_of(&["a", "b"], RepeatMode::RepeatNone), "a");
        syncplay.item_ended("a");
        assert!(syncplay.can_skip(true));
        // Not in the group any more: nothing to skip.
        syncplay.current = None;
        assert!(!syncplay.can_skip(true));
    }

    fn services(name: &str) -> (crate::ui_tests::ConfigDir, Services) {
        let config = crate::ui_tests::ConfigDir::new(name);
        let server = crate::ui_tests::FixtureServer::start();
        let session = crate::ui_tests::session(&server);
        let ctx = egui::Context::default();
        let services = Services::offline(session, &ctx);
        (config, services)
    }

    #[test]
    fn leaving_clears_the_queue_names_cache() {
        let (_config, mut services) = services("syncplay-leave-names");
        services.syncplay.names.insert("a".into(), "First".into());
        services.syncplay.names.insert("b".into(), "Second".into());
        services.leave_group_playback();
        assert!(services.syncplay.names.is_empty(), "names outlived the group");
    }

    /// A failed listing surfaces its message (and can be retried by opening the panel again)
    /// instead of silently showing an empty or stale list.
    #[test]
    fn a_failed_group_list_surfaces_its_error_and_retries() {
        let _config = crate::ui_tests::ConfigDir::new("syncplay-list-failed");
        let server = crate::ui_tests::FixtureServer::start();
        server.status("GET", "/SyncPlay/List", 500);
        let ctx = egui::Context::default();
        let mut services = Services::offline(crate::ui_tests::session(&server), &ctx);
        services.syncplay.refresh_groups();
        let start = Instant::now();
        while services.syncplay.groups_error.is_none() {
            assert!(start.elapsed() < Duration::from_secs(10), "the listing never failed");
            services.tick_syncplay();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(services.syncplay.groups_error.is_some());
        assert!(
            services
                .events
                .iter()
                .any(|event| matches!(event, crate::services::AppEvent::Toast(_))),
            "no error toast: {:?}",
            services.events
        );

        // A retry clears the error and takes the new list.
        server.status_now("GET", "/SyncPlay/List", 401);
        services.syncplay.refresh_groups();
        assert!(services.syncplay.groups_error.is_none());
        let start = Instant::now();
        while !services
            .events
            .iter()
            .any(|event| matches!(event, crate::services::AppEvent::SessionExpired))
        {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "the 401 never ended the session"
            );
            services.tick_syncplay();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            services.syncplay.groups_error.is_some(),
            "the retry's error is surfaced too"
        );
    }

    #[test]
    fn a_stop_is_resumed_by_a_seek_or_unpause_but_the_end_of_the_item_is_not() {
        let mut syncplay = syncplay();
        syncplay.join_for_test(queue_of(&["a"], RepeatMode::RepeatNone), "a");
        // Loaded: nothing to bring back.
        assert!(syncplay.resumed_entry(&command(CommandKind::Unpause, "a")).is_none());

        // This member finished the last item first; the others pause and unpause.
        syncplay.item_ended("a");
        for kind in [CommandKind::Seek, CommandKind::Unpause, CommandKind::Pause] {
            assert!(syncplay.resumed_entry(&command(kind, "a")).is_none(), "{kind:?}");
        }

        // The group stopped: a seek or unpause brings the entry back, a pause or another entry
        // doesn't.
        syncplay.join_for_test(queue_of(&["a"], RepeatMode::RepeatNone), "a");
        syncplay.stop();
        let entry = syncplay.resumed_entry(&command(CommandKind::Unpause, "a"));
        assert_eq!(entry.map(|e| e.playlist_item_id), Some("a".to_owned()));
        assert!(syncplay.resumed_entry(&command(CommandKind::Seek, "a")).is_some());
        assert!(syncplay.resumed_entry(&command(CommandKind::Pause, "a")).is_none());
        assert!(syncplay.resumed_entry(&command(CommandKind::Unpause, "b")).is_none());

        // Once loaded (by the resume, or by a new current entry) the stop is over.
        let entry = queue_of(&["a"], RepeatMode::RepeatNone).playlist.remove(0);
        syncplay.begin_load(entry, Ticks::default());
        syncplay.loaded = None;
        assert!(syncplay.resumed_entry(&command(CommandKind::Unpause, "a")).is_none());
    }
}
