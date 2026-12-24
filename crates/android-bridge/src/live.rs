//! A signed-in session as Kotlin sees it: the engine every shell shares, on a thread of its own.
//!
//! [`tabbyfin_engine::services::Services`] belongs to one thread, as a desktop window's does.
//! Here that's [`run`]'s: exports hand it jobs, the engine's wakes come in the same queue, and
//! after each of them the shell hears through its [`SessionListener`] what changed. Pages are
//! plain requests on the runtime and don't wait for that thread.
//!
//! Playback goes on without a listener's screen: the engine reports, queues and downloads as it
//! does behind a desktop window.

mod cards;
mod downloads;
mod find;
mod item;
mod library;
mod menus;
mod pages;
mod player;
mod playlists;
mod settings;
mod subtitles;
mod system;
mod together;
pub(crate) mod watched;

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use jellyfin::Client;
use jellyfin::models::BaseItemDto;
use tabbyfin_core::CoreError;
use tabbyfin_core::config::Config;
use tabbyfin_core::session::Session;
use tabbyfin_engine::services::{AppEvent, Services};
use tabbyfin_engine::toast::{Kind, ToastAction};
use tabbyfin_engine::wake::Wake;
use tokio::sync::oneshot;

pub use cards::{Card, CardKind, Person};
pub use find::{
    FavoritesData, FavoritesGrid, FavoritesKind, FavoritesProgress, FavoritesQuery, FavoritesShelf, FavoritesSort,
    FavoritesView, PersonProfile, PersonWorks, SearchGroup, SearchKind, SearchKindCount, SearchPerson, SearchResults,
};
pub use pages::{HomePage, ItemPage, LibraryInfo, LibraryPage, LibraryQuery, Shelf, Source, Track};
pub use player::{PlayRequest, PlayerCommand, PlayerState};
pub use playlists::{Playlist, PlaylistAddOutcome, PlaylistChoice, QueueSnapshot};
pub use subtitles::{Subtitle, Subtitles};
pub use watched::{SimklCode, SimklStatus, WatchedInfo};

use crate::error::BridgeError;

/// How many items are kept to act on by their id. One that isn't there any more is asked for
/// again.
const ITEMS_KEPT: usize = 4000;
/// While something plays, how often to look for what only the time changes: a segment to skip,
/// what's next.
const LOOK: Duration = Duration::from_millis(500);

/// What the session tells the shell, on the session's own thread: hand it on, don't work there.
#[uniffi::export(with_foreign)]
pub trait SessionListener: Send + Sync {
    /// What plays, whenever something about it changed. The position isn't told as it runs on:
    /// it's `position_ms` as of this call. `None` once nothing plays.
    fn on_player(&self, state: Option<PlayerState>);

    /// The subtitles to show now, for a player that leaves drawing them to the shell.
    fn on_subtitles(&self, subtitles: Subtitles);

    fn on_event(&self, event: SessionEvent);
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SessionEvent {
    /// Say this in passing.
    Notice {
        kind: NoticeKind,
        title: Option<String>,
        text: String,
        action: Option<NoticeAction>,
    },
    /// What the user watched or marked changed: what's on screen should be asked for again.
    UserData,
    /// The downloads changed: ask for them again.
    Downloads,
    /// The cast or the group watching together changed: ask for them again.
    Together,
    /// The token was refused: back to signing in.
    Expired,
    PlaybackStarted,
    PlaybackEnded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NoticeKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct NoticeAction {
    pub label: String,
    pub does: NoticeDoes,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum NoticeDoes {
    OpenUrl {
        url: String,
    },
    /// Shows the downloads: the shell's own, for the notice that one has started.
    OpenDownloads,
    /// Hand it back to [`LiveSession::restore_resume`].
    RestoreResume {
        item_id: String,
        name: String,
        position_ticks: i64,
    },
}

type Job = Box<dyn FnOnce(&mut Services) + Send>;

enum Message {
    Wake,
    Do(Job),
    Close,
}

/// See the module's words. Dropping the last reference, or [`LiveSession::end`], ends it.
#[derive(uniffi::Object)]
pub struct LiveSession {
    jobs: mpsc::Sender<Message>,
    client: Client,
    /// Whose it is, by the key of [`Session::account_key`].
    account: String,
    /// The items the shell has been shown, by id.
    items: Arc<Mutex<HashMap<String, BaseItemDto>>>,
}

impl LiveSession {
    pub(crate) fn open(session: Session, listener: Arc<dyn SessionListener>) -> Arc<Self> {
        let (jobs, queue) = mpsc::channel();
        let client = session.client.clone();
        let account = session.account_key();
        let waker = jobs.clone();
        let wake = Wake::from_waker(move || {
            // The thread is gone once the session closed.
            let _ = waker.send(Message::Wake);
        });
        std::thread::Builder::new()
            .name("tabbyfin-session".into())
            .spawn(move || run(Services::new(session, &wake), &queue, &*listener))
            .expect("a thread for the session");
        Arc::new(Self {
            jobs,
            client,
            account,
            items: Arc::default(),
        })
    }

    /// Has the engine do something, after what it was asked before.
    fn act(&self, job: impl FnOnce(&mut Services) + Send + 'static) {
        let _ = self.jobs.send(Message::Do(Box::new(job)));
    }

    /// Asks the engine something, after what it was asked before.
    #[allow(dead_code, reason = "the pages that ask it are being written")]
    async fn see<T: Send + 'static>(
        &self,
        look: impl FnOnce(&mut Services) -> T + Send + 'static,
    ) -> Result<T, BridgeError> {
        let (answers, answer) = oneshot::channel();
        self.act(move |services| {
            let _ = answers.send(look(services));
        });
        // No answer: the session has ended.
        answer.await.map_err(|_| BridgeError::cancelled())
    }

    /// Runs a request on the runtime. It stops when the shell stops waiting for it: UniFFI drops
    /// the export's future then, and `answer` with it.
    async fn ask<T: Send + 'static>(
        &self,
        request: impl Future<Output = jellyfin::Result<T>> + Send + 'static,
    ) -> Result<T, BridgeError> {
        let (answers, answer) = oneshot::channel();
        tabbyfin_core::runtime::detach(async move {
            let mut answers = answers;
            tokio::select! {
                result = request => {
                    let _ = answers.send(result);
                }
                () = answers.closed() => {}
            }
        });
        match answer.await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => {
                if matches!(error, jellyfin::Error::Unauthorized) {
                    self.act(|services| services.events.push(AppEvent::SessionExpired));
                }
                Err(CoreError::from_jellyfin(&error).into())
            }
            // The request panicked.
            Err(_) => Err(BridgeError::cancelled()),
        }
    }

    /// Keeps `items` to act on by id.
    fn keep<'a>(&self, items: impl IntoIterator<Item = &'a BaseItemDto>) {
        let mut kept = self.items.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if kept.len() > ITEMS_KEPT {
            kept.clear();
        }
        kept.extend(items.into_iter().map(|item| (item.id.clone(), item.clone())));
    }

    /// The item with this id, asked for if it isn't kept.
    async fn item(&self, id: &str) -> Result<BaseItemDto, BridgeError> {
        let kept = {
            let items = self.items.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            items.get(id).cloned()
        };
        if let Some(item) = kept {
            return Ok(item);
        }
        let (client, id) = (self.client.clone(), id.to_owned());
        self.ask(async move { client.item(&id, &[]).await }).await
    }
}

#[uniffi::export]
impl LiveSession {
    /// Ends what the session does here and on the server, and waits a little for the server to
    /// hear it. Nothing is told to the listener after.
    fn end(&self) {
        let _ = self.jobs.send(Message::Close);
    }

    /// Undoes *Remove from Continue Watching*.
    fn restore_resume(&self, item_id: String, name: String, position_ticks: i64) {
        self.act(move |services| services.restore_resume(item_id, name, jellyfin::Ticks(position_ticks)));
    }
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        let _ = self.jobs.send(Message::Close);
    }
}

/// The session's thread.
fn run(mut services: Services, queue: &mpsc::Receiver<Message>, listener: &dyn SessionListener) {
    let mut told = Told {
        user_data: services.user_data,
        player: None,
        cues: 0,
        downloads: downloads::Heard::default(),
        together: together::Heard::default(),
    };
    // What the engine starts by itself waits for a first tick.
    services.tick();
    told.tell(&mut services, listener);
    loop {
        let playing = services.playback.now_playing().is_some_and(|playing| !playing.paused);
        let message = if playing {
            match queue.recv_timeout(LOOK) {
                Ok(message) => message,
                Err(mpsc::RecvTimeoutError::Timeout) => Message::Wake,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match queue.recv() {
                Ok(message) => message,
                Err(mpsc::RecvError) => return,
            }
        };
        // A burst of wakes needs one tick.
        let mut message = Some(message);
        while let Some(next) = message.take() {
            match next {
                Message::Wake => {}
                Message::Do(job) => job(&mut services),
                Message::Close => {
                    Services::shut_down([&mut services]);
                    Config::flush_stores();
                    return;
                }
            }
            message = queue.try_recv().ok();
        }
        services.tick();
        told.tell(&mut services, listener);
    }
}

/// What the shell has heard.
struct Told {
    user_data: u64,
    player: Option<(PlayerState, Instant)>,
    /// The engine's count of the cues' changes.
    cues: u64,
    downloads: downloads::Heard,
    together: together::Heard,
}

impl Told {
    fn tell(&mut self, services: &mut Services, listener: &dyn SessionListener) {
        let player = services
            .playback
            .now_playing()
            .map(|playing| PlayerState::of(playing, services));
        let changed = match (&self.player, &player) {
            (Some((told, at)), Some(now)) => now.news_since(told, at.elapsed()),
            (None, None) => false,
            _ => true,
        };
        if changed {
            listener.on_player(player.clone());
            self.player = player.map(|player| (player, Instant::now()));
        }
        if let Some(playing) = services.playback.now_playing()
            && playing.cues_changed != self.cues
        {
            self.cues = playing.cues_changed;
            listener.on_subtitles(Subtitles::of(&playing.cues));
        }
        if services.user_data != self.user_data {
            self.user_data = services.user_data;
            listener.on_event(SessionEvent::UserData);
        }
        if self.downloads.changed(services) {
            listener.on_event(SessionEvent::Downloads);
        }
        if self.together.changed(services) {
            listener.on_event(SessionEvent::Together);
        }
        for event in std::mem::take(&mut services.events) {
            if let Some(event) = session_event(event) {
                listener.on_event(event);
            }
        }
    }
}

fn session_event(event: AppEvent) -> Option<SessionEvent> {
    Some(match event {
        AppEvent::Toast(toast) => SessionEvent::Notice {
            kind: match toast.kind {
                Kind::Info => NoticeKind::Info,
                Kind::Success => NoticeKind::Success,
                Kind::Error => NoticeKind::Error,
            },
            title: toast.title,
            text: toast.text,
            action: toast.action.map(|(label, action)| NoticeAction {
                label,
                does: match action {
                    ToastAction::OpenUrl(url) => NoticeDoes::OpenUrl { url },
                    ToastAction::RestoreResume {
                        item_id,
                        name,
                        position,
                    } => NoticeDoes::RestoreResume {
                        item_id,
                        name,
                        position_ticks: position.0,
                    },
                },
            }),
        },
        AppEvent::SessionExpired => SessionEvent::Expired,
        AppEvent::PlaybackStarted => SessionEvent::PlaybackStarted,
        AppEvent::PlaybackEnded | AppEvent::LeavePlayer => SessionEvent::PlaybackEnded,
        // A phone has no full screen to toggle, and its own menus raise the rest.
        AppEvent::ToggleFullscreen
        | AppEvent::AppearanceChanged
        | AppEvent::SignOut
        | AppEvent::AddAccount
        | AppEvent::SwitchAccount(_) => return None,
    })
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;
