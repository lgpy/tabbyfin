//! An item's context menu: play or resume it, play a series or season from its next episode,
//! mark it watched or favorite, add it to a playlist, download it. The rules (what's offered for which kind,
//! what's checked) are [`crate::item_menu`]'s.
//!
//! The menu returns what was chosen instead of carrying it out. [`Services::carry_out`] does
//! everything only the services can — playing, playing a series' next episode, marking it
//! watched or favorite — and hands back *Add to playlist…* for the page to open its own
//! dialog.
//!
//! Each action that takes a request first ([`Services::mark`], [`Services::play_up_next`],
//! [`Services::play_shuffled`]) runs it on tokio and reports back in
//! [`Services::apply_menu_requests`], which `Services::tick` calls, so no page owns a task for
//! it.
//!
//! It's a [`PopupMenu`] opened by a right-click, so once open the keyboard walks it like any other
//! menu. One menu is shared by every card (only one can be open), so the card that opened it is
//! remembered and only that one draws it.

use std::collections::VecDeque;

use egui::{Id, Response};
use egui_material_icons::icons::{
    ICON_ADD_TO_QUEUE, ICON_CHECK, ICON_CHECK_CIRCLE, ICON_CLOSE, ICON_DELETE, ICON_DOWNLOAD, ICON_FAVORITE,
    ICON_PLAY_ARROW, ICON_PLAYLIST_ADD, ICON_PLAYLIST_PLAY, ICON_QUEUE_PLAY_NEXT, ICON_REFRESH, ICON_REPLAY,
};

use jellyfin::models::{BaseItemDto, BaseItemKind};

use crate::downloads::{Downloads, Offer};

use crate::i18n::tr;
use crate::item_menu::{
    self, Mark, can_add_to_playlist, can_mark, can_queue, is_favorite, is_playable, is_played, resume_point,
};
use crate::playback::PlayOptions;
use crate::services::{Marked, Queued, Resumed, Services, Shuffled, UpNext};
use crate::theme;
use crate::toasts::{Toast, ToastAction};
use crate::views::item::shuffle;
use crate::widgets::popup::{Entry, PopupMenu};
use crate::widgets::text::timestamp;

/// What a choice in [`item_menu`] asks for.
#[derive(Debug, Clone, Copy)]
pub enum MenuAction {
    /// Play the item, resuming at `start` if it's partway through.
    Play { start: Option<jellyfin::Ticks> },
    /// Play a series or season from its next episode (`item_menu::first_unwatched`).
    UpNext,
    /// Set watched or favorite state.
    Mark(Mark),
    /// Take the item out of Continue Watching: clear its resume point, keep its watched state.
    RemoveFromContinue,
    /// Open the *Add to playlist* dialog.
    AddToPlaylist,
    /// Put the item (or a series', season's, collection's or playlist's items, in order) right
    /// after what's playing.
    PlayNext,
    /// Put it at the end of the play queue.
    AddToQueue,
    /// Play the item with the rest of the list it's in queued after it: a season's episodes or
    /// a playlist's entries. The list's page carries it out, as it knows the list.
    PlayFromHere,
    /// Start, stop, delete or retry its download.
    Download(Offer),
}

/// The menu worn by `response`: right-click it to open it. `downloads` says which download
/// entry it has. Kinds with none of the entries (libraries, people) get no menu.
pub fn item_menu(response: &Response, item: &BaseItemDto, downloads: &Downloads) -> Option<MenuAction> {
    item_menu_in(response, item, downloads, false)
}

/// [`item_menu`] for a row of a list (a season's episodes, a playlist's entries): `in_list` adds
/// *Play from here*.
pub fn item_menu_in(
    response: &Response,
    item: &BaseItemDto,
    downloads: &Downloads,
    in_list: bool,
) -> Option<MenuAction> {
    let queue = queueing(&response.ctx) && can_queue(item);
    if !can_mark(item) && !queue {
        return None;
    }
    menu(response, item, downloads, queue, in_list && is_playable(item))
}

/// Whether the menus offer *Play next* and *Add to queue*: something is playing or queued.
/// [`Services::tick`] keeps it current, since the cards that draw the menus only have their
/// `Response`.
pub fn set_queueing(ctx: &egui::Context, queueing: bool) {
    ctx.data_mut(|data| data.insert_temp(Id::unique("item_menu_queueing"), queueing));
}

fn queueing(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(Id::unique("item_menu_queueing")))
        .unwrap_or(false)
}

fn menu(
    response: &Response,
    item: &BaseItemDto,
    downloads: &Downloads,
    queue: bool,
    from_here: bool,
) -> Option<MenuAction> {
    let ctx = &response.ctx;
    let id = Id::unique("item_context_menu");
    let owner = id.with("owner");
    // A right click, or a long press with touch.
    let opening = response.secondary_clicked() || response.long_touched();
    if opening {
        ctx.data_mut(|data| data.insert_temp(owner, response.id));
    } else if ctx.data(|data| data.get_temp::<Id>(owner)) != Some(response.id) {
        return None;
    }
    let tokens = theme::tokens(&ctx.global_style().visuals);
    let mut actions = Vec::new();
    let mut entries = Vec::new();
    if is_playable(item) {
        match resume_point(item) {
            Some(position) => {
                actions.push(MenuAction::Play { start: Some(position) });
                entries
                    .push(Entry::new(tr!("item-resume-from", time = timestamp(position.into()))).icon(ICON_PLAY_ARROW));
                actions.push(MenuAction::Play { start: None });
                entries.push(Entry::new(tr!("item-play-from-beginning")).icon(ICON_REPLAY));
            }
            None => {
                actions.push(MenuAction::Play { start: None });
                entries.push(Entry::new(tr!("item-play")).icon(ICON_PLAY_ARROW));
            }
        }
    } else if matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season) {
        // Which episode, and whether it resumes, takes a request; the item page's button shows
        // it, and this asks the page to play it.
        actions.push(MenuAction::UpNext);
        entries.push(Entry::new(tr!("item-play")).icon(ICON_PLAY_ARROW));
    }
    if from_here {
        actions.push(MenuAction::PlayFromHere);
        entries.push(Entry::new(tr!("item-play-from-here")).icon(ICON_PLAYLIST_PLAY));
    }
    if queue {
        actions.push(MenuAction::PlayNext);
        entries.push(Entry::new(tr!("item-play-next")).icon(ICON_QUEUE_PLAY_NEXT));
        actions.push(MenuAction::AddToQueue);
        entries.push(Entry::new(tr!("item-add-to-queue")).icon(ICON_ADD_TO_QUEUE));
    }
    if resume_point(item).is_some() {
        actions.push(MenuAction::RemoveFromContinue);
        entries.push(
            Entry::new(tr!("item-remove-from-continue"))
                .icon(ICON_CLOSE)
                .separated(),
        );
    }
    if !can_mark(item) {
        let chosen = PopupMenu::new(id)
            .title(&item.name)
            .opening_at_pointer(opening)
            .show(response, &entries)
            .chosen;
        return chosen.map(|index| actions[index]);
    }
    // Named and drawn like the item page's toggles: the icon shows whether it's on.
    let played = is_played(item);
    actions.push(MenuAction::Mark(Mark::Played(!played)));
    let watched = if played {
        Entry::new(tr!("item-watched"))
            .icon(ICON_CHECK_CIRCLE)
            .tint(tokens.success)
    } else {
        Entry::new(tr!("item-watched")).icon(ICON_CHECK.outlined())
    };
    entries.push(watched.toggled(played).separated());
    let favorite = is_favorite(item);
    actions.push(MenuAction::Mark(Mark::Favorite(!favorite)));
    let heart = if favorite {
        Entry::new(tr!("item-favorite")).icon(ICON_FAVORITE).tint(tokens.red)
    } else {
        Entry::new(tr!("item-favorite")).icon(ICON_FAVORITE.outlined())
    };
    entries.push(heart.toggled(favorite));
    if can_add_to_playlist(item) {
        actions.push(MenuAction::AddToPlaylist);
        entries.push(
            Entry::new(tr!("item-add-to-playlist"))
                .icon(ICON_PLAYLIST_ADD)
                .separated(),
        );
    }
    if let Some(offer) = downloads.offer(item) {
        let folder = matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season);
        let entry = match offer {
            Offer::Download if folder => Entry::new(tr!("item-download-all-episodes")).icon(ICON_DOWNLOAD),
            Offer::Download => Entry::new(tr!("item-download")).icon(ICON_DOWNLOAD),
            Offer::Cancel => Entry::new(tr!("item-cancel-download")).icon(ICON_CLOSE),
            Offer::Remove => Entry::new(tr!("item-remove-download")).icon(ICON_DELETE.outlined()),
            Offer::Retry => Entry::new(tr!("item-retry-download")).icon(ICON_REFRESH),
        };
        actions.push(MenuAction::Download(offer));
        // Its own group after Add to playlist, or after Favorite where there's none.
        entries.push(if can_add_to_playlist(item) {
            entry
        } else {
            entry.separated()
        });
    }
    let chosen = PopupMenu::new(id)
        .title(&item.name)
        .opening_at_pointer(opening)
        .show(response, &entries)
        .chosen;
    chosen.map(|index| actions[index])
}

/// How many refused marks the services remember. A page left off screen catches up with the
/// newest ones (it takes back each refusal once); past this many the page is showing data the
/// server has long replaced, and a successful mark reloads it anyway.
pub(crate) const REFUSED_MARKS_KEPT: usize = 64;

/// A mark the server refused, numbered in the order the refusals came in.
pub(crate) struct RefusedMark {
    pub(crate) sequence: u64,
    pub(crate) item_id: String,
    pub(crate) mark: Mark,
}

/// The recent marks the server refused. A page remembers the last sequence it applied and takes
/// the newer ones while it draws, so a refusal that came while the page was off screen (under
/// another page, behind the player, or with the window hidden) is still taken back, and only
/// once.
#[derive(Default)]
pub(crate) struct RefusedMarks {
    sequence: u64,
    entries: VecDeque<RefusedMark>,
}

impl RefusedMarks {
    pub(crate) fn push(&mut self, item_id: String, mark: Mark) {
        self.sequence += 1;
        self.entries.push_back(RefusedMark {
            sequence: self.sequence,
            item_id,
            mark,
        });
        while self.entries.len() > REFUSED_MARKS_KEPT {
            self.entries.pop_front();
        }
    }

    /// The sequence of the newest refusal (0 before any).
    pub(crate) fn sequence(&self) -> u64 {
        self.sequence
    }

    /// The refusals after `sequence`, oldest first.
    pub(crate) fn after(&self, sequence: u64) -> impl Iterator<Item = &RefusedMark> {
        self.entries.iter().filter(move |entry| entry.sequence > sequence)
    }
}

/// What a menu choice needs beyond the menu: playing (its controls are in `playback.rs`),
/// marking, and the episode fetch that *Play* on a series or season comes down to.
impl Services {
    /// Carries out a choice from the item menu: playing the item, playing a series' or season's
    /// next episode, marking it watched or favorite. Everything is done here except *Add to
    /// playlist…*, which comes back for the page to open.
    pub fn carry_out(&mut self, action: MenuAction, item: &BaseItemDto) -> Option<MenuAction> {
        match action {
            // `start` only: the player still offers to start over.
            MenuAction::Play { start } => {
                self.play(
                    item,
                    PlayOptions {
                        start,
                        ..Default::default()
                    },
                );
                None
            }
            MenuAction::UpNext => {
                self.play_up_next(item);
                None
            }
            MenuAction::Mark(mark) => {
                self.mark(item.id.clone(), mark);
                None
            }
            MenuAction::RemoveFromContinue => {
                self.clear_resume(item);
                None
            }
            MenuAction::AddToPlaylist | MenuAction::PlayFromHere => Some(action),
            MenuAction::PlayNext => {
                self.queue_item(item, true);
                None
            }
            MenuAction::AddToQueue => {
                self.queue_item(item, false);
                None
            }
            MenuAction::Download(offer) => {
                self.download(offer, item);
                None
            }
        }
    }

    /// Carries out a download choice, from the item menu or the item page's button.
    pub fn download(&mut self, offer: Offer, item: &BaseItemDto) {
        self.download_source(offer, item, None);
    }

    /// [`Services::download`] for a page that shows one of the item's versions: the download is
    /// that version (`media_source_id`), not the server's default.
    pub fn download_source(&mut self, offer: Offer, item: &BaseItemDto, media_source_id: Option<String>) {
        match offer {
            Offer::Download => {
                if let Err(message) = self.downloads.request_source(item, media_source_id) {
                    self.toast(Toast::error(message));
                }
            }
            Offer::Cancel => self.downloads.cancel(&item.id),
            Offer::Remove => self.downloads.remove(&item.id),
            Offer::Retry => self.downloads.retry(&item.id),
        }
    }

    /// Whether *Play next* and *Add to queue* make sense: something plays (here, on a TV or in a
    /// group) or is queued.
    pub fn queueing(&self) -> bool {
        self.playback.is_active() || self.is_casting() || self.playback.queued().next().is_some()
    }

    /// Puts `item` right after what's playing (`next`) or at the end of the queue. A series,
    /// season, collection or playlist adds its items in order, which takes a request: it runs on
    /// tokio and [`Services::apply_menu_requests`] queues them. A toast says what happened.
    pub fn queue_item(&mut self, item: &BaseItemDto, next: bool) {
        if item_menu::is_playable(item) {
            self.queue_items(next, &item.name, vec![item.clone()]);
            return;
        }
        let client = self.session.client.clone();
        let item = item.clone();
        let sender = self.queue_from.clone();
        crate::runtime::detach(async move {
            let result = item_menu::items_to_queue(&client, &item).await;
            let _ = sender.send((next, item.name, result));
        });
    }

    fn queue_items(&mut self, next: bool, name: &str, items: Vec<BaseItemDto>) {
        let count = items.len();
        if count == 0 {
            self.toast(Toast::info(tr!("item-nothing-to-queue")));
            return;
        }
        self.enqueue(items, next);
        let message = match (next, count) {
            (true, 1) => tr!("queue-played-next", name = name),
            (false, 1) => tr!("queue-added", name = name),
            (true, _) => tr!("queue-played-next-count", name = name, count = count),
            (false, _) => tr!("queue-added-count", name = name, count = count),
        };
        self.toast(Toast::success(message));
    }

    /// Plays a series or season from its next episode, resuming it if it's partway there: which
    /// episode takes a request, so it runs on tokio and [`Services::tick`] plays it.
    pub fn play_up_next(&mut self, item: &BaseItemDto) {
        let client = self.session.client.clone();
        let item = item.clone();
        let sender = self.up_next_from.clone();
        crate::runtime::detach(async move {
            let result = item_menu::episodes_of(&client, &item)
                .await
                .map(|episodes| item_menu::first_unwatched(&episodes).cloned());
            let _ = sender.send(result);
        });
    }

    /// Sets watched or favorite state on the server, from a menu or an item page's toggle. The
    /// pages that show it reload when it worked (`user_data`); a failure is a toast.
    pub fn mark(&mut self, item_id: String, mark: Mark) {
        let client = self.session.client.clone();
        let sender = self.marking.clone();
        crate::runtime::detach(async move {
            let result = match mark {
                Mark::Played(true) => client.mark_played(&item_id).await,
                Mark::Played(false) => client.mark_unplayed(&item_id).await,
                Mark::Favorite(true) => client.mark_favorite(&item_id).await,
                Mark::Favorite(false) => client.unmark_favorite(&item_id).await,
            };
            let _ = sender.send((mark, item_id, result));
        });
    }

    /// Takes an item out of Continue Watching by clearing its resume point (its watched state
    /// stays). It comes back as a toast with an undo that restores the position.
    pub fn clear_resume(&mut self, item: &BaseItemDto) {
        let Some(was) = resume_point(item) else {
            return;
        };
        self.set_resume(item.id.clone(), item.name.clone(), was, false);
    }

    /// The undo of [`Services::clear_resume`].
    pub fn restore_resume(&mut self, item_id: String, name: String, position: jellyfin::Ticks) {
        self.set_resume(item_id, name, position, true);
    }

    fn set_resume(&mut self, item_id: String, name: String, was: jellyfin::Ticks, undone: bool) {
        let client = self.session.client.clone();
        let sender = self.resuming.clone();
        crate::runtime::detach(async move {
            let position = if undone { was } else { jellyfin::Ticks(0) };
            let result = client.set_resume_position(&item_id, position).await;
            let _ = sender.send(Resumed {
                item_id,
                name,
                was,
                undone,
                result,
            });
        });
    }

    /// The requests those actions started that have finished, as of this frame: a mark that
    /// makes the pages reload, or the episode to play next (or why there isn't one).
    /// `Services::tick` calls it, so it runs while the window is hidden too.
    pub(crate) fn apply_menu_requests(&mut self) {
        let marked: Vec<Marked> = self.marked.drain().collect();
        for (mark, item_id, result) in marked {
            match result {
                // What's shown of it (a played item's resume point, a season's unwatched count)
                // changed too: pages load again.
                Ok(()) => {
                    tracing::debug!(item = %item_id, ?mark, "marked");
                    self.user_data += 1;
                }
                Err(err) => {
                    let message = self.handle_error(&err);
                    self.toast(Toast::error(message));
                    // The page (or menu) may have shown the change already; it takes it back
                    // when it draws, however long from now that is.
                    self.refused_marks.push(item_id, mark);
                }
            }
        }
        let resumed: Vec<Resumed> = self.resumed.drain().collect();
        for Resumed {
            item_id,
            name,
            was,
            undone,
            result,
        } in resumed
        {
            match result {
                Ok(()) => {
                    self.user_data += 1;
                    if !undone {
                        self.toast(
                            Toast::success(tr!("item-removed-from-continue", name = name.as_str())).action(
                                tr!("toast-undo"),
                                ToastAction::RestoreResume {
                                    item_id,
                                    name,
                                    position: was,
                                },
                            ),
                        );
                    }
                }
                Err(err) => {
                    let message = self.handle_error(&err);
                    self.toast(Toast::error(message));
                }
            }
        }
        let next: Vec<UpNext> = self.up_next.drain().collect();
        for result in next {
            match result {
                Ok(Some(episode)) => self.play(
                    &episode,
                    PlayOptions {
                        start: item_menu::resume_point(&episode),
                        ..Default::default()
                    },
                ),
                Ok(None) => self.toast(Toast::info(tr!("item-nothing-to-play"))),
                Err(err) => {
                    let message = self.handle_error(&err);
                    self.toast(Toast::error(message));
                }
            }
        }
        let queued: Vec<Queued> = self.queued.drain().collect();
        for (next, name, result) in queued {
            match result {
                Ok(items) => self.queue_items(next, &name, items),
                Err(err) => {
                    let message = self.handle_error(&err);
                    self.toast(Toast::error(message));
                }
            }
        }
        let shuffled: Vec<Shuffled> = self.shuffles.drain().collect();
        for result in shuffled {
            match result {
                Ok(mut episodes) => {
                    shuffle(&mut episodes);
                    self.play_all(episodes);
                }
                Err(err) => {
                    let message = self.handle_error(&err);
                    self.toast(Toast::error(message));
                }
            }
        }
    }

    /// Plays all of a series' or season's episodes in random order, for the item page's
    /// *Shuffle*: which episodes takes a request, so it runs on tokio and outlives the page —
    /// going Back still starts the shuffle.
    pub fn play_shuffled(&mut self, item: &BaseItemDto) {
        let client = self.session.client.clone();
        let item = item.clone();
        let sender = self.shuffle_from.clone();
        crate::runtime::detach(async move {
            let result = item_menu::episodes_of(&client, &item).await;
            let _ = sender.send(result);
        });
    }
}
