//! Everything that lives as long as a signed-in session, in one place the app owns.
//!
//! The app owns one `Services` while signed in and lends it to the shell and its pages each
//! frame (`PageCx::services`), so nothing is shared through globals or `Rc<RefCell<…>>`. Code
//! that needs two parts at once (playback asking SyncPlay, remote control driving playback) is a
//! method here, which can reach every part; each part's module adds its own `impl Services`
//! block (playback's controls are in `playback.rs`, SyncPlay's in `syncplay.rs`, remote
//! control's in `remote.rs`).

use jellyfin::models::UserConfigurationChanges;

use crate::cast::Cast;
use crate::downloads::{self, Downloads};
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::item_menu::{Mark, PlaylistEdits};
use crate::live::Live;
use crate::playback::{self, PlaybackManager};
use crate::remote::Remote;
use crate::session::{Session, describe_error};
use crate::syncplay::SyncPlay;
use crate::task;
use crate::toasts::Toast;
use crate::views::item::prefetch::Prefetch;
use crate::widgets::menu::RefusedMarks;

/// One server-side settings save's outcome: what it carried, and how it went.
type SaveDone = (UserConfigurationChanges, jellyfin::Result<()>);

/// The user's configuration changes on their way to the server: queued in `Services`, which
/// outlives the Settings page, so a change made just before leaving it still goes, and a failure
/// still reaches the user.
pub struct ConfigSaves {
    /// Changes waiting for the save that's out, merged into one.
    pending: UserConfigurationChanges,
    /// Whether a save is out.
    sending: bool,
    /// What finished saves reported, for [`Services::tick`] to drain.
    done: task::Receiver<SaveDone>,
    done_from: task::Sender<SaveDone>,
    /// How many saves worked and how many failed since the sign-in: a Settings page remembers
    /// the counts it opened at and notices the difference.
    saved: u32,
    failed: u32,
}

impl ConfigSaves {
    fn new(ctx: &egui::Context) -> Self {
        let (done_from, done) = task::channel(ctx);
        Self {
            pending: UserConfigurationChanges::default(),
            sending: false,
            done,
            done_from,
            saved: 0,
            failed: 0,
        }
    }

    /// Whether a save is out or waiting; the server's configuration isn't final until not.
    pub fn busy(&self) -> bool {
        self.sending || !self.pending.is_empty()
    }

    /// How many saves have worked and how many failed, in that order.
    pub fn outcomes(&self) -> (u32, u32) {
        (self.saved, self.failed)
    }
}

pub struct Services {
    pub session: Session,
    /// Whether the server answered when this was built. An offline one (the account has
    /// downloads, the server can't be reached) has no websocket, starts no downloads and
    /// reports nothing; the app replaces it with an online one when the server is back.
    pub online: bool,
    /// Server images as egui textures (`images.rs`), with their queue and memory budget.
    pub images: ImageCache,
    /// Bumped when the user's watch data changed elsewhere (played state, resume points,
    /// favorites). Pages remember the value they loaded at and load again when it differs.
    pub user_data: u64,
    /// Item pages loading ahead of a click, for the card under the pointer.
    pub prefetch: Prefetch,
    /// What happened since the app last looked, for the app and the shell to act on. Drained
    /// every frame.
    pub events: Vec<AppEvent>,
    /// Watched and favorite changes that finished on the server, for [`Services::tick`] to apply
    /// (`widgets/menu.rs` starts them).
    pub(crate) marked: task::Receiver<Marked>,
    pub(crate) marking: task::Sender<Marked>,
    /// Marks the server refused, numbered in order, for the pages showing those items to take
    /// back what they showed ahead of the server. A page remembers the last sequence it applied
    /// and takes the newer ones as it draws (`widgets/menu.rs` starts the marks).
    pub(crate) refused_marks: RefusedMarks,
    /// Resume positions cleared or put back on the server, for `apply_menu_requests`
    /// (*Remove from Continue Watching* and its undo, `widgets/menu.rs`).
    pub(crate) resumed: task::Receiver<Resumed>,
    pub(crate) resuming: task::Sender<Resumed>,
    /// A series' or season's next episode, fetched for the item menu's *Play*: `widgets/menu.rs`
    /// plays it (or says there's nothing to play) when it arrives.
    pub(crate) up_next: task::Receiver<UpNext>,
    pub(crate) up_next_from: task::Sender<UpNext>,
    /// A series' or season's episodes, fetched for the item page's *Shuffle*: fetched on tokio
    /// so it outlives the page, and played by `apply_menu_requests` when it arrives.
    pub(crate) shuffles: task::Receiver<Shuffled>,
    pub(crate) shuffle_from: task::Sender<Shuffled>,
    /// The items *Play next* and *Add to queue* of a series, season, collection or playlist
    /// fetched: `apply_menu_requests` queues them when they arrive.
    pub(crate) queued: task::Receiver<Queued>,
    pub(crate) queue_from: task::Sender<Queued>,
    /// Playback sessions, the play queue and what carries over between items. Playing and the
    /// player's controls are methods on `Services` (`playback.rs`), since SyncPlay may take
    /// them over.
    pub playback: PlaybackManager,
    /// The SyncPlay group this session is in, its queue, and the panel's requests. What
    /// involves playback is on `Services` (`syncplay.rs`).
    pub syncplay: SyncPlay,
    /// The session websocket, which feeds SyncPlay, remote control and the watch-data
    /// refresh.
    pub live: Live,
    /// The item page's playlist changes on their way to the server, one at a time in the order
    /// they were made (`item_menu.rs`). Queued behind the services so they carry on whatever
    /// page is on top.
    pub playlist_edits: PlaylistEdits,
    /// Changes to the user's configuration on the server (Settings' server-side sections), on
    /// their way one request at a time, so leaving Settings doesn't cancel them.
    pub config_saves: ConfigSaves,
    /// Remote control from other clients: the fetched items of a `Play` request, until
    /// `tick_remote` places them (playing and the controls are methods on `Services`,
    /// `remote.rs`).
    pub remote: Remote,
    /// Chromecasts on the network and the cast in progress. While casting, playing and the
    /// controls go to the TV (`cast.rs`).
    pub cast: Cast,
    /// The account's downloaded files, their queue and the transfers running now
    /// (`downloads.rs`); `tick_downloads` turns what they did into toasts.
    pub downloads: Downloads,
}

/// A watched or favorite change, as its request finishes: what was asked for, on which item,
/// and how it went.
pub(crate) type Marked = (Mark, String, jellyfin::Result<()>);

/// A resume position cleared or restored, as its request finishes.
pub(crate) struct Resumed {
    pub(crate) item_id: String,
    pub(crate) name: String,
    /// The position the item had before it was cleared: what undo restores.
    pub(crate) was: jellyfin::Ticks,
    /// Whether this was the undo.
    pub(crate) undone: bool,
    pub(crate) result: jellyfin::Result<()>,
}

/// The episode a series or season plays next, once it's fetched.
pub(crate) type UpNext = jellyfin::Result<Option<jellyfin::models::BaseItemDto>>;

/// All of a series' or season's episodes, once they're fetched for *Shuffle*.
pub(crate) type Shuffled = jellyfin::Result<Vec<jellyfin::models::BaseItemDto>>;

/// The items a menu queues, once they're fetched: whether they go next (rather than last), the
/// name of what they came from, and the items.
pub(crate) type Queued = (bool, String, jellyfin::Result<Vec<jellyfin::models::BaseItemDto>>);

/// Something signed-in code can't handle itself, for the app or the shell.
#[derive(Debug)]
pub enum AppEvent {
    Toast(Toast),
    /// An appearance setting was saved: the app applies it, and starts or stops following the
    /// desktop's colour scheme with it. Settings raises this rather than calling
    /// `theme::apply` itself, since the app owns that watch.
    AppearanceChanged,
    /// The server rejected the session's token: back to sign-in.
    SessionExpired,
    /// The user signed out: revoke the token and go back to sign-in.
    SignOut,
    /// Sign in to another server or user, keeping this session to come back to.
    AddAccount,
    /// Sign in as a saved account now (a phone's account menu switches between them directly).
    SwitchAccount(crate::config::SavedServer),
    /// A playback session started: show the player (`services.playback.now_playing()`). A new
    /// session replaces the player that's showing.
    PlaybackStarted,
    /// Playback ended for good (stopped, failed, or finished with nothing to play next): close
    /// the player. Not sent between an episode and the next one it autoplays, nor while waiting
    /// to reconnect.
    PlaybackEnded,
    /// Another client asked for fullscreen (remote control's `ToggleFullscreen`): the app owns
    /// the window, so it carries this out.
    ToggleFullscreen,
    /// Back from the player while casting: it closes and the cast goes on, with the
    /// now-casting bar to come back by.
    LeavePlayer,
}

impl Services {
    /// The services of a session the server answered for: the websocket connects, downloads
    /// start, and what a downloaded file's playback missed while the server was down goes out
    /// now.
    pub fn new(session: Session, ctx: &egui::Context) -> Self {
        // A launch the server can't answer still knows the account, and which downloads to show
        // (`downloads::saved_session`). Both writes are small and happen off the UI thread.
        let (account, user, server) = (session.account_key(), session.user.clone(), session.server.clone());
        crate::runtime::detach(async move {
            let _ = tokio::task::spawn_blocking(move || downloads::save_session(&account, &user, &server)).await;
        });
        let services = Self::build(session, ctx, true);
        let (client, account) = (services.session.client.clone(), services.session.account_key());
        // A playback the last run left unfinished (a crash) never reached the server; it does
        // now. Only an online session can report it.
        playback::report_unfinished(&client, &account);
        crate::runtime::detach(async move { downloads::flush_pending(&client, &account).await });
        services
    }

    /// The services of a session signed in without the server: its downloads play from disk,
    /// nothing else talks to the server. [`Live`] connects to nothing and [`Downloads`] starts
    /// no transfer (a queued one waits for the next online sign-in). The app signs in this way
    /// when the server can't be reached and the account has downloads.
    pub fn offline(session: Session, ctx: &egui::Context) -> Self {
        Self::build(session, ctx, false)
    }

    fn build(session: Session, ctx: &egui::Context, online: bool) -> Self {
        let (marking, marked) = task::channel(ctx);
        let (resuming, resumed) = task::channel(ctx);
        let (up_next_from, up_next) = task::channel(ctx);
        let (shuffle_from, shuffles) = task::channel(ctx);
        let (queue_from, queued) = task::channel(ctx);
        let account = session.account_key();
        let config = crate::config::Config::load();
        crate::spoilers::set(ctx, config.hide_spoilers.unwrap_or(false));
        let wifi_only = config.download_wifi_only();
        let mut downloads = Downloads::new(session.client.clone(), &account, ctx, wifi_only);
        let mut playback = PlaybackManager::new(ctx, session.client.clone(), account);
        if !online {
            downloads.hold();
            playback.set_offline();
        }
        Self {
            online,
            images: ImageCache::new(session.client.clone(), ctx),
            playback,
            syncplay: SyncPlay::new(session.client.clone(), ctx),
            live: if online {
                Live::connect(session.client.clone(), ctx)
            } else {
                Live::disconnected(session.client.clone(), ctx)
            },
            remote: Remote::new(session.client.clone(), ctx),
            cast: Cast::new(&session, ctx, online),
            playlist_edits: PlaylistEdits::new(ctx),
            config_saves: ConfigSaves::new(ctx),
            downloads,
            session,
            user_data: 0,
            prefetch: Prefetch::default(),
            events: Vec::new(),
            marked,
            marking,
            refused_marks: RefusedMarks::default(),
            resumed,
            resuming,
            up_next,
            up_next_from,
            shuffles,
            shuffle_from,
            queued,
            queue_from,
        }
    }

    /// Work that has to go on whatever is on screen: draining the background channels, firing
    /// deadlines, uploading the images that finished loading. Runs from `App::logic` before each
    /// frame, and also while the window is hidden, so playback keeps reporting, the websocket
    /// keeps refreshing pages and remote control keeps working when it's minimised.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.images.tick();
        self.prefetch.tick(ctx, &self.session.client, self.user_data);
        crate::widgets::menu::set_queueing(ctx, self.queueing());
        self.apply_menu_requests();
        self.tick_playlist_edits();
        self.tick_config_saves();
        self.tick_downloads();
        self.tick_playback();
        self.tick_live();
        self.tick_remote();
        self.tick_syncplay();
        self.tick_cast();
    }

    /// The one hook for "this session is ending", called before another account takes over or
    /// the screen showing it is dropped: stops playback and a cast, and leaves a SyncPlay group.
    /// Dropping the services afterwards cancels whatever they still have running; a stopped
    /// playback session finishes in the background, reporting its stop once, and the request
    /// leaving the group still goes out. The cast stops rather than being left playing: the
    /// receiver uses this session's token, which signing out revokes.
    pub fn end(&mut self) {
        self.stop_playback();
        self.stop_cast();
        // Unfinished downloads stay queued, and start again at this account's next sign-in.
        self.downloads.pause();
        if self.in_group() {
            self.syncplay.leave();
        }
    }

    /// The app is quitting: stops what these sessions (the signed-in one, and one parked behind
    /// *Add account*) are doing on the server, playback and a SyncPlay group, and waits a
    /// little for the server to hear it, since the process ends right after. A cast is left
    /// playing on the TV, as the web client leaves it.
    pub fn shut_down<'a>(all: impl IntoIterator<Item = &'a mut Services>) {
        let mut stopping = Vec::new();
        for services in all {
            stopping.extend(services.playback.stop_for_exit());
            stopping.extend(services.syncplay.leave_for_exit());
            stopping.extend(services.cast.disconnect_for_exit());
            // The queue's last change is written here, not left to a write on another thread.
            services.downloads.pause();
        }
        playback::wait_for_exit(stopping);
    }

    /// Queues `changes` to the user's configuration on the server, which Settings has shown
    /// already. They go as soon as the save before them is back, whatever page is on top by
    /// then.
    pub fn save_user_configuration(&mut self, changes: UserConfigurationChanges) {
        self.config_saves.pending.merge(changes);
        self.send_next_config_save();
    }

    /// Sends what's queued, unless a save is out. Each save reads the whole configuration and
    /// writes it back (`Client::update_user_configuration`), so two at once could undo each
    /// other; what was queued meanwhile goes as one.
    fn send_next_config_save(&mut self) {
        if self.config_saves.sending || self.config_saves.pending.is_empty() {
            return;
        }
        self.config_saves.sending = true;
        let changes = std::mem::take(&mut self.config_saves.pending);
        let client = self.session.client.clone();
        let sender = self.config_saves.done_from.clone();
        crate::runtime::detach(async move {
            let result = client.update_user_configuration(&changes).await;
            let _ = sender.send((changes, result));
        });
    }

    /// A finished save: a failure is a toast, whether or not Settings is still open to show it,
    /// and what was queued meanwhile goes next.
    fn tick_config_saves(&mut self) {
        let done: Vec<SaveDone> = self.config_saves.done.drain().collect();
        for (changes, result) in done {
            self.config_saves.sending = false;
            match result {
                Ok(()) => {
                    self.config_saves.saved += 1;
                    // Home's Latest rows change with it.
                    if changes.hide_played_in_latest.is_some() {
                        self.user_data += 1;
                    }
                }
                Err(err) => {
                    tracing::warn!("couldn't save the user's settings: {err}");
                    self.config_saves.failed += 1;
                    self.toast(Toast::error(tr!("settings-save-failed")));
                }
            }
            self.send_next_config_save();
        }
    }

    pub fn toast(&mut self, toast: Toast) {
        self.events.push(AppEvent::Toast(toast));
    }

    /// User-facing message for a failed request. A rejected token also ends the session, back
    /// to the sign-in screen.
    pub fn handle_error(&mut self, err: &jellyfin::Error) -> String {
        if matches!(err, jellyfin::Error::Unauthorized) {
            self.events.push(AppEvent::SessionExpired);
        }
        describe_error(err)
    }
}
