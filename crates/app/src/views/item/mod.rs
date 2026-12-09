//! Detail page for a movie, series, season or episode, and for collections and playlists
//! (whose entries can be reordered and removed here).
//!
//! The page follows `views/home.rs`: data loads through a [`Task`] polled in `poll` and what's on
//! screen stays until new data arrives, the page loads again when `services.user_data` moves on,
//! the browse cursor moves over its sections, and what the drawing asked for is carried out by its
//! own press handlers. `spotlight.rs` and `series.rs` draw Spotlight's top for a desktop,
//! `compact.rs` a phone's page and its More sheet, `children.rs` the rows and posters outside a
//! show's layout, and `shelves.rs` the shelves under them.
//!
//! A show's page leads with its series on every layout: a desktop's is Spotlight's (the hero, the
//! season line and the open season's grid, `series.rs`); a phone's is a 300-point band, its
//! seasons as a shelf of posters and the open season's episodes as one sideways shelf of stills.
//! A season's page is the same with that season open. A playlist's entries are rows with the image,
//! heading, runtime, overview and the Watched toggle; they also move and remove their entry: on
//! screen at once, then on the server one edit at a time in the order they were made. The queue is
//! the services' (`item_menu.rs`), so leaving the page doesn't lose an edit on its way.
//!
//! Watched and Favorite show at once and go back if the server refuses: the services remember
//! the refusal in a numbered log (`Services::refused_marks`) and the page takes the change back
//! in `poll`, since a reload would fail too while the server is down.
//!
//! The desktop's More and version menus are popup menus, so the keyboard can walk them once
//! they're open; Enter on More from the pointer opens its menu with the first entry highlighted
//! on the keyboard is queued in `more_requested` (a poll has no app state to open a menu with;
//! see the report). A phone's More is a bottom sheet (`widgets::sheet`), with the item's every
//! other action in its groups, versions included.
//!
//! State the page's elements share with their press handlers lives in [`Shared`], behind an
//! `Arc<Mutex<...>>` (a handler has the app state, not the page; the menu pickers need `Send`
//! closures, which an `Rc` cannot be). The cursor and the load task stay the page's own.

mod children;
mod compact;
mod header;
mod media_info;
pub mod prefetch;
mod series;
mod shelves;
mod spotlight;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use jellyfin::Client;
use jellyfin::models::{BaseItemDto, BaseItemKind, ChapterInfo, ItemField, ItemSortBy};
use jellyfin::{ItemsQuery, Ticks};
use rune::{Cx, El, Tx, col, el, row};

use crate::app::State;
use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::i18n::{self, tr};
use crate::item_menu::{
    Mark, PlaylistEdit, can_add_to_playlist, can_search_subtitles, episodes_of, first_unwatched, is_favorite,
    is_playable, is_played, resume_point,
};
use crate::keys::{Action, Press, Scope};
use crate::layout::{self, PageScroll};
use crate::nav::{NavRequest, Route};
use crate::playback::{PlayOptions, SubtitleChoice};
use crate::services::Services;
use crate::task::{Task, Wake};
use crate::toasts::Toast;
use crate::tracks;
use crate::views::Page;
use crate::views::dialogs::{
    AddToPlaylist, AddToPlaylistSlot, DeletePlaylist, DeletePlaylistSlot, EditPlaylist, EditPlaylistSlot,
};
use crate::views::item::header::DownloadLook;
use crate::views::item::media_info::{MediaInfo, MediaInfoSlot};
use crate::widgets::episode_card;
use crate::widgets::media_row;
use crate::widgets::menu::{MenuAction, RefusedMarks};
use crate::widgets::popup::{Entry, MenuOptions, Opened};
use crate::widgets::select;
use crate::widgets::state;
use crate::widgets::text::{Load, episode_label, runtime_text};

/// Fisher-Yates with a random seed (uuid's v4 is the randomness the app already has).
pub fn shuffle<T>(items: &mut [T]) {
    let mut state = uuid::Uuid::new_v4().as_u128() as u64 | 1;
    for i in (1..items.len()).rev() {
        // xorshift64
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        items.swap(i, (state % (i as u64 + 1)) as usize);
    }
}

/// A collection's movies (and shows) by release date, as its page lists them. Playback's
/// previous and next movie follow the same order.
pub async fn collection_items(
    client: &Client,
    collection_id: &str,
    fields: &[ItemField],
) -> jellyfin::Result<Vec<BaseItemDto>> {
    let query = ItemsQuery {
        parent_id: Some(collection_id.to_owned()),
        sort_by: vec![ItemSortBy::PremiereDate, ItemSortBy::SortName],
        fields: fields.to_vec(),
        ..Default::default()
    };
    Ok(client.items(&query).await?.items)
}

/// `2024 . 1h 42m . PG-13 . star 7.8` (with middots).
#[allow(dead_code)]
pub fn meta_line(item: &BaseItemDto) -> String {
    let mut parts = Vec::new();
    if item.kind == BaseItemKind::Episode {
        let label = episode_label(item);
        if !label.is_empty() {
            parts.push(label);
        }
    }
    if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    if let Some(ticks) = item.run_time_ticks.filter(|t| t.0 > 0) {
        parts.push(runtime_text(ticks));
    }
    if let Some(rating) = &item.official_rating {
        parts.push(rating.clone());
    }
    if let Some(score) = item.community_rating {
        parts.push(format!("\u{2605} {}", i18n::decimal(format!("{score:.1}"))));
    }
    parts.join(" \u{b7} ")
}

/// The chapters worth a shelf: a playable item's, when it has more than one.
pub(super) fn chapters(item: &BaseItemDto) -> &[ChapterInfo] {
    let playable = matches!(
        item.kind,
        BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video
    );
    if playable && item.chapters.len() > 1 {
        &item.chapters
    } else {
        &[]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ItemAction {
    Resume(Ticks),
    PlayFromStart,
    Play,
    Trailer,
    TogglePlayed,
    ToggleFavorite,
    /// Collections and playlists: everything in order, or shuffled.
    PlayAll,
    Shuffle,
    AddToPlaylist,
    /// Opens the subtitle search: movies and episodes, for users who may manage subtitles.
    SearchSubtitles,
    SyncSubtitles,
    /// Opens *Media info* on the version the page shows.
    MediaInfo,
    /// Rename or share. Offered on every playlist; the server refuses other users' ones.
    EditPlaylist,
    /// Only offered when the server says the user may delete it.
    DeletePlaylist,
    /// Start, cancel, remove or retry the download, by where it stands.
    Download,
    /// Opens a menu of the item's less frequent actions ([`more_actions`]).
    More,
}

/// The buttons under an item's title, in order. A series or season plays `up_next`, its next
/// episode.
pub(super) fn item_actions(item: &BaseItemDto, up_next: Option<&BaseItemDto>, subtitles: bool) -> Vec<ItemAction> {
    let (playable, resume_at) = match up_next {
        Some(episode) => (true, resume_point(episode)),
        None => (is_playable(item), resume_point(item)),
    };
    let mut actions = match (playable, resume_at) {
        _ if matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist) => {
            vec![ItemAction::PlayAll, ItemAction::Shuffle]
        }
        (false, _) => Vec::new(),
        (true, Some(position)) => vec![ItemAction::Resume(position), ItemAction::PlayFromStart],
        (true, None) => vec![ItemAction::Play],
    };
    if item.local_trailer_count.unwrap_or(0) > 0 || !item.remote_trailers.is_empty() {
        actions.push(ItemAction::Trailer);
    }
    actions.push(ItemAction::TogglePlayed);
    actions.push(ItemAction::ToggleFavorite);
    // Offered whatever the download is doing, so the buttons after it keep their places as it
    // goes; a series' or season's own `CanDownload` is always false, its episodes say.
    if downloadable(item) {
        actions.push(ItemAction::Download);
    }
    if !more_actions(item, subtitles, false).is_empty() {
        actions.push(ItemAction::More);
    }
    actions
}

fn downloadable(item: &BaseItemDto) -> bool {
    match item.kind {
        BaseItemKind::Series | BaseItemKind::Season => true,
        BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video => item.can_download,
        _ => false,
    }
}

/// [`item_actions`] as Spotlight's hero shows them. A collection and a playlist have Play all,
/// Shuffle and More rather than the header's Watched and Favorite, which say nothing about a list,
/// and those go into More so nothing is lost. A show's hero has a film's row, so the two pages
/// offer the same buttons in the same places.
pub(super) fn hero_actions(item: &BaseItemDto, up_next: Option<&BaseItemDto>, subtitles: bool) -> Vec<ItemAction> {
    let list = matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist);
    let mut actions: Vec<ItemAction> = item_actions(item, up_next, subtitles)
        .into_iter()
        .filter(|action| match action {
            ItemAction::TogglePlayed | ItemAction::ToggleFavorite => !list,
            ItemAction::More => false,
            _ => true,
        })
        .collect();
    if !more_actions(item, subtitles, true).is_empty() {
        actions.push(ItemAction::More);
    }
    actions
}

/// What the More menu offers, in order. `subtitles`: the user may manage subtitles. `hero`: the
/// page is Spotlight's, whose hero leaves a list's Watched and Favorite out of its row, so
/// they're here instead.
pub(super) fn more_actions(item: &BaseItemDto, subtitles: bool, hero: bool) -> Vec<ItemAction> {
    let mut actions = Vec::new();
    if hero && matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist) {
        actions.push(ItemAction::TogglePlayed);
        actions.push(ItemAction::ToggleFavorite);
    }
    if can_add_to_playlist(item) {
        actions.push(ItemAction::AddToPlaylist);
    }
    if subtitles && can_search_subtitles(item) {
        actions.push(ItemAction::SearchSubtitles);
    }
    if is_playable(item) {
        actions.push(ItemAction::SyncSubtitles);
    }
    if is_playable(item) && !item.media_sources.is_empty() {
        actions.push(ItemAction::MediaInfo);
    }
    if item.kind == BaseItemKind::Playlist {
        actions.push(ItemAction::EditPlaylist);
    }
    if item.kind == BaseItemKind::Playlist && item.can_delete == Some(true) {
        actions.push(ItemAction::DeletePlaylist);
    }
    actions
}

/// What the page loads for an item: the item itself, what's under it, and the shelves below.
pub struct ItemData {
    pub(super) item: BaseItemDto,
    /// Seasons of a series, episodes of a season, a collection's or playlist's entries.
    pub(super) children: Vec<BaseItemDto>,
    /// Local trailers, then featurettes and other special features.
    pub(super) extras: Vec<BaseItemDto>,
    /// "More like this".
    pub(super) similar: Vec<BaseItemDto>,
    /// The episode a series' or season's Play starts ([`item_menu::first_unwatched`]).
    pub(super) up_next: Option<BaseItemDto>,
    /// A season's series, whose picture, logo and facts its page leads with.
    pub(super) series: Option<BaseItemDto>,
    /// A season page's series' seasons, the line under its hero. A series' own are its
    /// `children`.
    pub(super) seasons: Vec<BaseItemDto>,
}

impl ItemData {
    /// The show a page leads with: a season's series, or the item itself.
    pub(super) fn series_item(&self) -> &BaseItemDto {
        self.series.as_ref().unwrap_or(&self.item)
    }

    /// A show's seasons: a series' own children, or the ones a season's page loaded for it.
    pub(super) fn seasons(&self) -> &[BaseItemDto] {
        match self.item.kind {
            BaseItemKind::Series => &self.children,
            _ => &self.seasons,
        }
    }
}

/// How many items "More like this" shows.
const SIMILAR_LIMIT: u32 = 12;
/// The version picker's width.
const PICKER_W: f32 = 260.;
/// Between the page's sections.
const SECTION_GAP: f32 = 24.;
/// The page's bottom padding.
const BOTTOM_PADDING: f32 = 32.;
/// Spotlight's page margin, the hero's words' 40 points.
pub(super) const SPOTLIGHT_PADDING: f32 = 40.;

/// Cursor sections, top to bottom. The picks and the actions are the page's first two whatever
/// the layout; the rest sit in the order [`Slots`] gives.
const ACTIONS: usize = 0;
/// The version picker; Left and Right change it.
const PICKERS: usize = 1;

/// Where the rest of the page's sections sit: Spotlight has the item's own cards where it has any,
/// then the chapters, the cast and More like this, and keeps the extras for last; a phone has the
/// chapters and the item's own cards first, as it always has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Slots {
    pub chapters: usize,
    pub children: usize,
    /// The open season's episodes.
    pub episodes: usize,
    pub people: usize,
    pub extras: usize,
    pub similar: usize,
}

impl Slots {
    pub(super) fn of(hero_page: bool) -> Self {
        match hero_page {
            true => Self {
                children: 2,
                episodes: 3,
                chapters: 4,
                people: 5,
                similar: 6,
                extras: 7,
            },
            false => Self {
                chapters: 2,
                children: 3,
                episodes: 4,
                people: 5,
                extras: 6,
                similar: 7,
            },
        }
    }
}

/// A series' season opened on its page, and its episodes once loaded.
pub(crate) struct OpenSeason {
    pub id: String,
    pub name: String,
    pub episodes: Load<Vec<BaseItemDto>>,
}

/// An open season's episodes as the page draws them: a season page's own are its `children`, a
/// season opened on a series' page is loaded when it opens.
pub(super) enum Episodes<'a> {
    Loading,
    Loaded(&'a [BaseItemDto]),
    Failed(&'a str),
}

/// What a playlist entry's buttons (or Alt+Up, Alt+Down and Delete) do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntryAction {
    Up,
    Down,
    Remove,
}

/// The page state its elements' handlers share: the loaded data, the chosen version, the open
/// season and its request, and the phone's sheet and synopsis. See the module docs.
pub(crate) struct Shared {
    pub data: Load<ItemData>,
    /// The chosen media source, an index into the item's versions.
    pub version: usize,
    /// A phone shows the whole synopsis rather than its first lines (*More*).
    pub overview_open: bool,
    /// A series' season whose episodes show under the seasons.
    pub open_season: Option<OpenSeason>,
    /// The open season's episodes request, and the season it's for.
    pub episodes_task: Option<(String, Task<jellyfin::Result<Vec<BaseItemDto>>>)>,
    /// A subtitle synced here, kept for the version picker and for playing (the sync dialog
    /// itself is not ported yet).
    pub synced_subtitle: Option<String>,
    /// A phone's More sheet is open.
    pub more_sheet_open: bool,
    /// The *Search for subtitles* dialog, while it's open.
    pub subtitle_search: Option<crate::views::subtitle_search::SubtitleSearch>,
    /// The *Sync subtitles* dialog, while it's open.
    pub subtitle_sync: Option<crate::views::subtitle_sync::SubtitleSync>,
    /// More was asked for from the keyboard: queued for a menu the app state can open (a poll
    /// has none; see the module docs).
    pub more_requested: Option<Opened>,
    /// The *Edit playlist* dialog's slot, while it's open: kept here, with the dialogs the
    /// action dispatch opens, so opening it needs no new plumbing through the page's builders
    /// (its press handlers reach it through the slot, as *Add to playlist*'s do).
    pub edit_playlist_slot: EditPlaylistSlot,
    /// The *Delete playlist* confirmation's slot, while it's open.
    pub delete_playlist_slot: DeletePlaylistSlot,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            data: Load::Loading,
            version: 0,
            overview_open: false,
            open_season: None,
            episodes_task: None,
            synced_subtitle: None,
            more_sheet_open: false,
            subtitle_search: None,
            subtitle_sync: None,
            more_requested: None,
            edit_playlist_slot: Arc::new(Mutex::new(None)),
            delete_playlist_slot: Arc::new(Mutex::new(None)),
        }
    }
}

/// [`Shared`] behind the lock its handlers need.
// The dialogs inside hold Rc cells (UI-thread only by design); the Arc never crosses threads.
#[allow(clippy::arc_with_non_send_sync)]
pub(crate) type SharedRef = Arc<Mutex<Shared>>;

pub(super) fn lock_shared(shared: &SharedRef) -> MutexGuard<'_, Shared> {
    shared.lock().expect("the item page's shared state")
}

pub struct ItemPage {
    /// The top bar's title: the route's name until the item loads.
    name: String,
    item_id: String,
    shared: SharedRef,
    add_slot: AddToPlaylistSlot,
    media_slot: MediaInfoSlot,
    loading: Option<Task<jellyfin::Result<ItemData>>>,
    /// The load was taken over from [`prefetch::Prefetch`]. It may be a while old, so
    /// if it failed the page asks again rather than show the error.
    prefetched: bool,
    /// The `services.user_data` the data was loaded at; `None` before the first load or after
    /// Retry.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// Children per row from the last frame: the keys use the layout the page last showed,
    /// since the column count only comes out of its width.
    columns: Cell<usize>,
    /// Episode rows per row from the last frame (a season's own and the open season's), for
    /// the keys as `columns` is.
    episode_columns: Cell<usize>,
    /// The page is Spotlight's, with the hero at its top: its actions are [`hero_actions`]'s.
    /// Set as the page draws, for the cursor's sections too.
    hero_page: Cell<bool>,
    /// The page is a phone's (`layout::Size::Compact`). Set as the page draws.
    compact_page: Cell<bool>,
    /// A season the keyboard just opened: scroll its band into view once the episodes are there.
    reveal_band: Cell<bool>,
    /// The last [`RefusedMarks`] sequence this page has applied; set from the log's sequence
    /// on the first poll (a page made after a refusal shows the server's state).
    marks_seen: Option<u64>,
    /// The signed-in user may search for subtitles; read from the services as the page draws.
    can_search_subtitles: Cell<bool>,
    /// *Retry* was pressed on the failed state; the next poll reloads.
    retry: Rc<Cell<bool>>,
    /// The wake the load tasks need, stashed from the first view (a poll has no app state).
    wake: RefCell<Option<Wake>>,
    /// The page scroll's last reported offset and its range, for the hiding bar.
    scroll_offset: Rc<Cell<f32>>,
    scroll_max: Rc<Cell<f32>>,
    prev_scroll: Cell<PageScroll>,
}

impl ItemPage {
    #[allow(clippy::arc_with_non_send_sync)]
    pub fn new(item_id: String, name: String) -> Self {
        Self {
            name,
            item_id,
            shared: Arc::new(Mutex::new(Shared::default())),
            add_slot: Arc::new(Mutex::new(None)),
            media_slot: Arc::new(Mutex::new(None)),
            loading: None,
            prefetched: false,
            loaded_at: None,
            cursor: Cursor::default(),
            columns: Cell::new(1),
            episode_columns: Cell::new(1),
            hero_page: Cell::new(false),
            compact_page: Cell::new(false),
            reveal_band: Cell::new(false),
            marks_seen: None,
            can_search_subtitles: Cell::new(false),
            retry: Rc::new(Cell::new(false)),
            wake: RefCell::new(None),
            scroll_offset: Rc::new(Cell::new(0.)),
            scroll_max: Rc::new(Cell::new(0.)),
            prev_scroll: Cell::new(PageScroll::default()),
        }
    }

    /// The wake stashed from the first view, or a no-op one before it (a task spawned with it
    /// still completes; the page's poll finds the result).
    fn page_wake(&self) -> Wake {
        self.wake.borrow().clone().unwrap_or_else(crate::task::noop_wake)
    }

    /// The *Edit playlist* dialog's slot, from the shared state.
    fn edit_slot(&self) -> EditPlaylistSlot {
        lock_shared(&self.shared).edit_playlist_slot.clone()
    }

    /// The *Delete playlist* dialog's slot, from the shared state.
    fn delete_slot(&self) -> DeletePlaylistSlot {
        lock_shared(&self.shared).delete_playlist_slot.clone()
    }

    /// Fetches the item again. What's on screen stays up until the new data arrives; a load
    /// still running is replaced, which cancels it. Returns whether a load started (it cannot
    /// until a view has stashed the wake).
    fn reload(&mut self, services: &mut Services) -> bool {
        // A reload in the middle of playlist edits would show the playlist half-edited; the
        // services bump `user_data` when its last edit is done, which loads it again.
        if services.playlist_edits_pending(&self.item_id) {
            return false;
        }
        let Some(wake) = self.wake.borrow().clone() else {
            return false;
        };
        self.loaded_at = Some(services.user_data);
        // Hovering its card may have started this already.
        let started = services.prefetch.take(&self.item_id, services.user_data);
        self.prefetched = started.is_some();
        self.loading = Some(started.unwrap_or_else(|| {
            let client = services.session.client.clone();
            Task::spawn(&wake, load(client, self.item_id.clone()))
        }));
        true
    }

    /// The actions the page's buttons row shows: a phone's Resume (or Play) and More, or
    /// Spotlight's hero (a collection's and a playlist's leave Watched and Favorite out).
    fn actions_for(&self, data: &ItemData) -> Vec<ItemAction> {
        match (self.compact_page.get(), self.hero_page.get()) {
            (true, _) => compact::row_actions(data, self.can_search_subtitles.get()),
            (false, true) => hero_actions(&data.item, data.up_next.as_ref(), self.can_search_subtitles.get()),
            (false, false) => item_actions(&data.item, data.up_next.as_ref(), self.can_search_subtitles.get()),
        }
    }

    fn slots(&self) -> Slots {
        Slots::of(self.hero_page.get())
    }

    /// The children's layout: a show page's season shelf (Spotlight's line, a phone's shelf),
    /// a collection's cards, a season's episodes and a playlist's entries in the grids last
    /// shown.
    fn children_section(&self, data: &ItemData) -> Section {
        if series::heads(data.item.kind) {
            return Section::row(data.seasons().len());
        }
        match data.item.kind {
            BaseItemKind::Series | BaseItemKind::BoxSet => Section::grid(data.children.len(), self.columns.get()),
            BaseItemKind::Season => Section::grid(data.children.len(), self.episode_columns.get()),
            BaseItemKind::Playlist => Section::grid(data.children.len(), 1),
            _ => Section::row(0),
        }
    }

    /// Takes back what this page showed ahead of the server for every mark it was refused since
    /// it last looked, then catches up with the log. Returns whether anything was taken back.
    fn take_back_refused_marks(&mut self, refused: &RefusedMarks) -> bool {
        let Some(seen) = self.marks_seen else {
            self.marks_seen = Some(refused.sequence());
            return false;
        };
        let refusals: Vec<(String, Mark)> = refused
            .after(seen)
            .map(|entry| (entry.item_id.clone(), entry.mark))
            .collect();
        self.marks_seen = Some(refused.sequence());
        if refusals.is_empty() {
            return false;
        }
        let mut guard = lock_shared(&self.shared);
        // Newest first, so two quick toggles both refused unwind to where they started.
        for (item_id, mark) in refusals.into_iter().rev() {
            show_mark_in(&mut guard, &item_id, mark, true);
        }
        true
    }

    /// Opens a show page's season from the start: a season's page its own, a series' the one
    /// its next episode is in (or the first).
    fn open_season_for_page(&mut self, services: &Services) {
        let wake = self.page_wake();
        let client = services.session.client.clone();
        let mut guard = lock_shared(&self.shared);
        open_season_for_page_in(&mut guard, &client, &wake);
    }

    /// Starts the open season's episodes request if it isn't running (or its result isn't in).
    fn ensure_episodes_task(&mut self, services: &Services) -> bool {
        let mut guard = lock_shared(&self.shared);
        ensure_episodes_task_in(&mut guard, &services.session.client, &self.page_wake())
    }

    /// Moves or removes a playlist entry on screen (its highlight following it), ready to be
    /// sent to the server. `None` when there's nothing to do: not a playlist, an end of the
    /// list, or an entry the server didn't give an id.
    fn move_entry(&mut self, index: usize, action: EntryAction) -> Option<PlaylistEdit> {
        let section = self.slots().children;
        let edit = {
            let mut guard = lock_shared(&self.shared);
            move_entry_in(&mut guard, index, action)
        }?;
        match &edit {
            PlaylistEdit::Move { to, .. } => {
                if self.cursor.is_selected(section, index) {
                    self.cursor.show_at(Position { section, index: *to });
                }
            }
            PlaylistEdit::Remove { .. } => {
                let len = {
                    let guard = lock_shared(&self.shared);
                    match &guard.data {
                        Load::Loaded(data) => data.children.len(),
                        _ => 0,
                    }
                };
                if self.cursor.is_selected(section, index) && len > 0 {
                    self.cursor.show_at(Position {
                        section,
                        index: index.min(len - 1),
                    });
                }
            }
        }
        Some(edit)
    }

    /// The children rows' keys: W toggles the highlighted entry (or open season's episode)
    /// watched, and a playlist's entries also move and remove. Returns whether the page used the
    /// key.
    fn children_key(&mut self, action: Action, services: &mut Services) -> bool {
        let Some(position) = self.cursor.selected() else {
            return false;
        };
        let slots = self.slots();
        // (id, played) to toggle, gathered under the lock and acted on after it.
        let toggle: Option<(String, bool)> = {
            let guard = lock_shared(&self.shared);
            let Load::Loaded(data) = &guard.data else {
                return false;
            };
            if position.section == slots.episodes && action == Action::ToggleWatched {
                episodes_state(data, &guard)
                    .loaded()
                    .and_then(|episodes| episodes.get(position.index))
                    .map(|episode| (episode.id.clone(), is_played(episode)))
            } else if position.section == slots.children && action == Action::ToggleWatched {
                let child = match series::heads(data.item.kind) {
                    true => data.seasons().get(position.index),
                    false => data.children.get(position.index),
                };
                child.map(|child| (child.id.clone(), is_played(child)))
            } else {
                None
            }
        };
        if let Some((id, played)) = toggle {
            mark_item_services(services, &self.shared, id, Mark::Played(!played));
            return true;
        }
        if position.section != slots.children {
            return false;
        }
        let is_playlist = {
            let guard = lock_shared(&self.shared);
            matches!(&guard.data, Load::Loaded(data) if data.item.kind == BaseItemKind::Playlist)
        };
        if !is_playlist {
            return false;
        }
        let Some(entry_action) = entry_action_of(action) else {
            return false;
        };
        if let Some(edit) = self.move_entry(position.index, entry_action) {
            services.edit_playlist(self.item_id.clone(), edit);
        }
        true
    }

    /// Shows `change` on each copy of the item on the page (itself, a child or an episode of
    /// the open season), or with `undo`, takes it back from those still showing it.
    fn view_content(&self, data: &ItemData, shared: &Shared, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let size_class = s.layout_size(cx);
        let compact = self.compact_page.get();
        let hero_page = self.hero_page.get();
        let padding = match hero_page {
            true => SPOTLIGHT_PADDING,
            false => layout::side(size_class),
        };
        let (win_w, _) = cx.window_size();
        let content_w = (win_w - 2. * padding).max(1.);
        let kind = data.item.kind;
        let show_page = series::heads(kind);
        self.columns.set(children::grid_columns(kind, content_w, compact));
        self.episode_columns.set(match show_page {
            true => episode_card::columns(content_w),
            false => media_row::episode_columns(content_w),
        });
        let slots = self.slots();
        let selected = self.cursor.selected();
        let actions = self.actions_for(data);
        let version = shared.version;
        let episodes = episodes_state(data, shared);
        let hero_el = if compact {
            compact::header(
                data,
                selected,
                version,
                self.can_search_subtitles.get(),
                &self.shared,
                &self.add_slot,
                &self.media_slot,
                s,
                cx,
            )
        } else if show_page {
            series::hero(
                data,
                &actions,
                selected,
                &self.shared,
                &self.add_slot,
                &self.media_slot,
                s,
                cx,
            )
        } else {
            spotlight::top(
                data,
                &actions,
                selected,
                version,
                &self.shared,
                &self.add_slot,
                &self.media_slot,
                s,
                cx,
            )
        };
        // The version picker, under the hero, where the item has more than one version. A
        // phone's versions are in its More sheet instead.
        let pickers_el: Option<El> = (!compact && data.item.media_sources.len() > 1).then(|| {
            let sources = &data.item.media_sources;
            let current = version.min(sources.len() - 1);
            let labels: Vec<String> = sources
                .iter()
                .enumerate()
                .map(|(index, source)| header::version_label(source, index))
                .collect();
            let shared2 = self.shared.clone();
            row()
                .key("item-pickers")
                .w_full()
                .gap(16.)
                .center_y()
                .child(
                    rune::text(tr!("item-version"))
                        .font(crate::theme::text::style("sm", scale))
                        .color(tokens.ink_muted),
                )
                .child(select::menu(
                    "item-version-picker",
                    PICKER_W,
                    &tr!("item-version"),
                    &labels[current],
                    sources
                        .iter()
                        .enumerate()
                        .map(|(index, source)| {
                            Entry::new(header::version_label(source, index)).checked(index == current)
                        })
                        .collect(),
                    false,
                    &tokens,
                    scale,
                    move |_st: &mut State, index: usize| {
                        if let Ok(mut guard) = shared2.lock() {
                            guard.version = index;
                        }
                    },
                ))
                .child(el().key("item-pickers-grow").grow(1.0))
        });
        // The item's own cards (or a show's body, which holds its episodes too).
        let children_el: Option<El> = if show_page && compact {
            Some(compact::show_body(
                data,
                &self.shared,
                shared,
                &episodes,
                selected,
                slots.children,
                slots.episodes,
                &self.add_slot,
                &self.media_slot,
                s,
                cx,
            ))
        } else if show_page {
            Some(series::body(
                data,
                &self.shared,
                shared,
                &episodes,
                selected,
                slots.children,
                slots.episodes,
                content_w,
                &self.add_slot,
                &self.media_slot,
                s,
                cx,
            ))
        } else if kind == BaseItemKind::BoxSet && !data.children.is_empty() {
            let inner = children::posters(
                data,
                self.columns.get(),
                slots.children,
                selected,
                compact,
                &self.shared,
                &self.add_slot,
                &self.media_slot,
                s,
                cx,
            );
            Some(with_heading(data, inner, s, cx))
        } else if kind == BaseItemKind::Playlist && !data.children.is_empty() {
            let inner = children::rows(
                &data.children,
                slots.children,
                true,
                1,
                compact,
                "item-child",
                selected,
                &self.shared,
                &self.add_slot,
                &self.media_slot,
                &self.item_id,
                s,
                cx,
            );
            Some(with_heading(data, inner, s, cx))
        } else if kind == BaseItemKind::Season && !data.children.is_empty() {
            // A season's page is a show page (above); this is unreachable, kept for the map.
            None
        } else {
            None
        };
        // A collection's season child opened in place: its band under the posters.
        let band_el: Option<El> = (!show_page && shared.open_season.is_some()).then(|| {
            let open = shared.open_season.as_ref().expect("checked");
            children::episodes_band(
                &open.name,
                &open.id,
                &episodes,
                self.episode_columns.get(),
                slots.episodes,
                compact,
                selected,
                &self.shared,
                &self.add_slot,
                &self.media_slot,
                &self.item_id,
                s,
                cx,
            )
        });
        let chapters_el = (!chapters(&data.item).is_empty())
            .then(|| shelves::chapters_shelf(data, slots.chapters, selected, padding, content_w, &self.shared, s, cx));
        let people_el = (!data.item.people.is_empty())
            .then(|| shelves::people_shelf(data, slots.people, selected, padding, compact, s, cx));
        let extras_el = (!data.extras.is_empty())
            .then(|| shelves::extras_shelf(data, slots.extras, selected, padding, content_w, s, cx));
        let similar_el = (!data.similar.is_empty()).then(|| {
            shelves::similar_shelf(
                data,
                slots.similar,
                selected,
                padding,
                content_w,
                compact,
                &self.shared,
                &self.add_slot,
                &self.media_slot,
                s,
                cx,
            )
        });
        let summary_el: Option<El> = compact.then(|| compact::summary(data, shared.overview_open, &self.shared, s, cx));
        // Shelves draw their own padding; the rest sits in the page's margin.
        let padded = |inner: El, key: &str| el().key(key.to_owned()).w_full().px(padding).child(inner);
        let mut sections: Vec<(usize, El)> = Vec::new();
        if let Some(el) = chapters_el {
            sections.push((slots.chapters, el));
        }
        if let Some(el) = children_el {
            sections.push((slots.children, padded(el, "item-children")));
        }
        if let Some(el) = band_el {
            sections.push((slots.episodes, padded(el, "item-band")));
        }
        if let Some(el) = people_el {
            sections.push((slots.people, el));
        }
        if let Some(el) = extras_el {
            sections.push((slots.extras, el));
        }
        if let Some(el) = similar_el {
            sections.push((slots.similar, el));
        }
        sections.sort_by_key(|(slot, _)| *slot);
        let mut body = col().key("item-body").w_full().gap(0.0).child(hero_el);
        if let Some(pickers) = pickers_el {
            body = body
                .child(el().key("item-pickers-gap").h(SECTION_GAP))
                .child(padded(pickers, "item-pickers-wrap"));
        }
        if let Some(summary) = summary_el {
            body = body
                .child(el().key("item-summary-wrap-gap").h(4.))
                .child(padded(summary, "item-summary-wrap"));
        }
        for (index, (_, section_el)) in sections.into_iter().enumerate() {
            let _ = index;
            body = body
                .child(el().key(format!("item-section-gap-{index}")).h(SECTION_GAP))
                .child(section_el);
        }
        body = body.child(el().key("item-bottom").h(BOTTOM_PADDING + layout::page_end(size_class)));
        let offset = self.scroll_offset.clone();
        let max = self.scroll_max.clone();
        col()
            .key("item-scroll")
            .w_full()
            .h_full()
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .scroll_edge_fade(24.)
            .on_scroll_offset(move |pos: rune::ScrollPos| {
                offset.set(pos.offset[1]);
                max.set(pos.max[1]);
            })
            .child(body)
    }

    /// The element the cursor's selected control carries, for the reveal.
    fn reveal_key(&self) -> Option<String> {
        let position = self.cursor.selected()?;
        let slots = self.slots();
        let kind = {
            let guard = lock_shared(&self.shared);
            match &guard.data {
                Load::Loaded(data) => Some(data.item.kind),
                _ => None,
            }
        }?;
        Some(match position.section {
            ACTIONS => format!("item-action-{}", position.index),
            PICKERS => "item-pickers".to_owned(),
            section if section == slots.chapters => format!("item-chapter-{}", position.index),
            section if section == slots.people => format!("item-person-{}", position.index),
            section if section == slots.extras => format!("item-extra-{}", position.index),
            section if section == slots.similar => format!("item-similar-{}", position.index),
            section if section == slots.children => {
                if series::heads(kind) {
                    format!("season-line-{}", position.index)
                } else {
                    format!("item-child-{}", position.index)
                }
            }
            section if section == slots.episodes => format!("item-episode-{}", position.index),
            _ => return None,
        })
    }
}

/// A children section with its heading over it.
fn with_heading(data: &ItemData, inner: El, s: &State, cx: &mut Cx<State>) -> El {
    match children::children_heading(data) {
        Some(title) => col()
            .key("item-children-heading")
            .w_full()
            .gap(0.0)
            .child(children::heading_el(&title, s, cx))
            .child(el().key("item-children-heading-gap").h(children::HEADING_GAP))
            .child(inner),
        None => inner,
    }
}

impl Episodes<'_> {
    /// The episodes, or `None` while they're loading or failed.
    fn loaded(&self) -> Option<&[BaseItemDto]> {
        match self {
            Episodes::Loaded(episodes) => Some(episodes),
            _ => None,
        }
    }
}

/// The open season's episodes as the page draws them: a season page's own episodes are what
/// it loaded for the season itself, a season opened on a series' page is fetched as it opens.
fn episodes_state<'a>(data: &'a ItemData, shared: &'a Shared) -> Episodes<'a> {
    if data.item.kind == BaseItemKind::Season && shared.open_season.as_ref().is_some_and(|open| open.id == data.item.id)
    {
        return Episodes::Loaded(&data.children);
    }
    match shared.open_season.as_ref().map(|open| &open.episodes) {
        Some(Load::Loaded(episodes)) => Episodes::Loaded(episodes),
        Some(Load::Failed(message)) => Episodes::Failed(message),
        _ => Episodes::Loading,
    }
}

/// Shows `change` on each copy of the item (itself, a child or an open season's episode), or
/// with `undo`, takes it back from those still showing it.
pub(super) fn show_mark_in(shared: &mut Shared, item_id: &str, change: Mark, undo: bool) {
    let Shared { data, open_season, .. } = shared;
    let Load::Loaded(data) = data else {
        return;
    };
    let episodes = match open_season.as_mut().map(|season| &mut season.episodes) {
        Some(Load::Loaded(episodes)) => Some(episodes),
        _ => None,
    };
    for item in std::iter::once(&mut data.item)
        .chain(data.children.iter_mut())
        .chain(data.seasons.iter_mut())
        .chain(episodes.into_iter().flatten())
        .filter(|item| item.id == item_id)
    {
        if !undo {
            change.apply(item);
        } else if change.shown_on(item) {
            change.undone().apply(item);
        }
    }
}

/// Marks an item watched or favorite: on screen right away, then on the server. A refusal
/// comes back through `Services::refused_marks` and the page takes it back in its poll.
pub(super) fn mark_item_services(services: &mut Services, shared: &SharedRef, item_id: String, change: Mark) {
    {
        let mut guard = lock_shared(shared);
        show_mark_in(&mut guard, &item_id, change, false);
    }
    services.mark(item_id, change);
}

/// [`mark_item_services`] from a press handler, which has the app state.
pub(super) fn mark_item_state(st: &mut State, shared: &SharedRef, item_id: String, change: Mark) {
    {
        let mut guard = lock_shared(shared);
        show_mark_in(&mut guard, &item_id, change, false);
    }
    st.services_mut().mark(item_id, change);
}

/// The chosen version's media source id, when the item has more than one.
fn selected_version_id(item: &BaseItemDto, version: usize) -> Option<String> {
    let count = item.media_sources.len();
    (count > 1).then(|| item.media_sources[version.min(count - 1)].id.clone())
}

/// Plays the item, a series' or season's next episode, or from `start` (a chapter) with the
/// chosen version's tracks left to the server's defaults unless a subtitle was synced here and
/// automatic selection is on.
pub(super) fn play_item(services: &mut Services, shared: &SharedRef, start: Option<Ticks>) {
    let (item, media_source_id, synced) = {
        let guard = lock_shared(shared);
        let Load::Loaded(data) = &guard.data else {
            return;
        };
        let item = data.up_next.clone().unwrap_or_else(|| data.item.clone());
        let media_source_id = selected_version_id(&data.item, guard.version);
        (item, media_source_id, guard.synced_subtitle.clone())
    };
    let subtitle = synced
        .as_deref()
        .and_then(|path| {
            if matches!(
                services.downloads.state(&item.id),
                Some(crate::downloads::DownloadState::Done { .. })
            ) {
                return None;
            }
            item.media_sources
                .iter()
                .find(|source| media_source_id.as_ref().is_none_or(|id| source.id == *id))
                .and_then(|source| tracks::external_subtitle(source, path))
                .map(|stream| SubtitleChoice::Stream(stream.index))
        })
        .unwrap_or_default();
    let options = PlayOptions {
        start,
        media_source_id,
        subtitle,
        ..Default::default()
    };
    services.play(&item, options);
}

/// [`play_item`] from a press handler, which has the app state.
pub(super) fn play_item_state(st: &mut State, shared: &SharedRef, start: Option<Ticks>) {
    play_item(st.services_mut(), shared, start);
}

/// Opens `season`'s episodes under the seasons, without closing it if they're open: the line
/// always shows one season. They load as it opens, unless they're the page's own (a season's
/// page already has them).
pub(super) fn open_season_in(shared: &SharedRef, season: &BaseItemDto, client: &Client, wake: &Wake) {
    let mut guard = lock_shared(shared);
    open_season_in_shared(&mut guard, season, client, wake);
}

fn open_season_in_shared(shared: &mut Shared, season: &BaseItemDto, client: &Client, wake: &Wake) {
    if shared.open_season.as_ref().is_some_and(|open| open.id == season.id) {
        return;
    }
    let (own, series_id) = match &shared.data {
        Load::Loaded(data) => {
            let own = data.item.kind == BaseItemKind::Season && season.id == data.item.id;
            let series_id = match data.item.kind {
                BaseItemKind::Season => data
                    .series
                    .as_ref()
                    .map(|series| series.id.clone())
                    .or_else(|| data.item.series_id.clone())
                    .unwrap_or_else(|| data.item.id.clone()),
                _ => data.item.id.clone(),
            };
            (own, series_id)
        }
        _ => (false, season.id.clone()),
    };
    shared.open_season = Some(OpenSeason {
        id: season.id.clone(),
        name: season.name.clone(),
        episodes: match own {
            true => Load::Loaded(Vec::new()),
            false => Load::Loading,
        },
    });
    match own {
        true => shared.episodes_task = None,
        false => {
            let asked = season.id.clone();
            let client = client.clone();
            shared.episodes_task = Some((
                season.id.clone(),
                Task::spawn(wake, async move { season_episodes(&client, &series_id, &asked).await }),
            ));
        }
    }
}

/// Opens `season`'s episodes, or closes them if they're open. Returns whether it opened them.
pub(super) fn toggle_season_in(shared: &mut Shared, season: &BaseItemDto, client: &Client, wake: &Wake) -> bool {
    let opened = !shared.open_season.as_ref().is_some_and(|open| open.id == season.id);
    if opened {
        open_season_in_shared(shared, season, client, wake);
    } else {
        shared.open_season = None;
        shared.episodes_task = None;
    }
    opened
}

/// A show page's opening season, set on its shared state (see [`ItemPage::open_season_for_page`]).
fn open_season_for_page_in(shared: &mut Shared, client: &Client, wake: &Wake) {
    let Load::Loaded(data) = &shared.data else {
        return;
    };
    match data.item.kind {
        BaseItemKind::Season => {
            if shared.open_season.is_some() {
                return;
            }
            shared.open_season = Some(OpenSeason {
                id: data.item.id.clone(),
                name: data.item.name.clone(),
                episodes: Load::Loaded(Vec::new()),
            });
        }
        BaseItemKind::Series => {
            if shared.open_season.is_some() || data.children.is_empty() {
                return;
            }
            let next = data.up_next.as_ref().and_then(|episode| episode.season_id.as_deref());
            let season = data
                .children
                .iter()
                .find(|season| Some(season.id.as_str()) == next)
                .or_else(|| data.children.first())
                .cloned();
            if let Some(season) = season {
                open_season_in_shared(shared, &season, client, wake);
            }
        }
        _ => {}
    }
}

/// Starts the open season's episodes request if it isn't running (or its result isn't in).
/// Returns whether one started.
fn ensure_episodes_task_in(shared: &mut Shared, client: &Client, wake: &Wake) -> bool {
    let Some(open) = &shared.open_season else {
        return false;
    };
    if !matches!(open.episodes, Load::Loading) {
        return false;
    }
    let Load::Loaded(data) = &shared.data else {
        return false;
    };
    if data.item.kind == BaseItemKind::Season && open.id == data.item.id {
        return false;
    }
    if shared
        .episodes_task
        .as_ref()
        .is_some_and(|(season, _)| season == &open.id)
    {
        return false;
    }
    let series_id = match data.item.kind {
        BaseItemKind::Season => data
            .series
            .as_ref()
            .map(|series| series.id.clone())
            .or_else(|| data.item.series_id.clone())
            .unwrap_or_else(|| data.item.id.clone()),
        _ => data.item.id.clone(),
    };
    let asked = open.id.clone();
    let client = client.clone();
    shared.episodes_task = Some((
        asked.clone(),
        Task::spawn(wake, async move { season_episodes(&client, &series_id, &asked).await }),
    ));
    true
}

/// Moves or removes a playlist entry on screen, ready to be sent to the server. `None` when
/// there's nothing to do: not a playlist, an end of the list, or an entry the server didn't
/// give an id. (The cursor's follow is the page's, in [`ItemPage::move_entry`].)
pub(super) fn move_entry_in(shared: &mut Shared, index: usize, action: EntryAction) -> Option<PlaylistEdit> {
    let Load::Loaded(data) = &mut shared.data else {
        return None;
    };
    if data.item.kind != BaseItemKind::Playlist || index >= data.children.len() {
        return None;
    }
    let entry_id = data.children[index].playlist_item_id.clone()?;
    let to = match action {
        EntryAction::Up if index > 0 => index - 1,
        EntryAction::Down if index + 1 < data.children.len() => index + 1,
        EntryAction::Up | EntryAction::Down => return None,
        EntryAction::Remove => {
            data.children.remove(index);
            return Some(PlaylistEdit::Remove { entry_id });
        }
    };
    let entry = data.children.remove(index);
    data.children.insert(to, entry);
    Some(PlaylistEdit::Move { entry_id, to })
}

/// Moves or removes a playlist entry: on screen right away, then on the server. The services
/// queue it (they send them one at a time in order, whatever page is on top).
pub(super) fn edit_entry_state(st: &mut State, shared: &SharedRef, item_id: &str, index: usize, action: EntryAction) {
    let edit = {
        let mut guard = lock_shared(shared);
        move_entry_in(&mut guard, index, action)
    };
    if let Some(edit) = edit {
        st.services_mut().edit_playlist(item_id.to_owned(), edit);
    }
}

/// What Alt+Up, Alt+Down and Delete do to a playlist's highlighted entry.
fn entry_action_of(action: Action) -> Option<EntryAction> {
    match action {
        Action::MoveEntryUp => Some(EntryAction::Up),
        Action::MoveEntryDown => Some(EntryAction::Down),
        Action::RemoveEntry => Some(EntryAction::Remove),
        _ => None,
    }
}

/// Does what a button, a card or a menu entry asked for, with the services and nav a key
/// handler has. `tx` carries a trailer's web address where the caller has one (a press); the
/// keyboard path has none and a remote trailer simply doesn't open there.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_action(
    services: &mut Services,
    _nav: &mut Vec<NavRequest>,
    wake: &Wake,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    action: ItemAction,
    tx: Option<&mut Tx>,
) {
    match action {
        ItemAction::More => {
            if let Ok(mut guard) = shared.lock() {
                guard.more_requested = Some(Opened::Keyboard);
            }
            return;
        }
        ItemAction::Resume(position) => {
            play_item(services, shared, Some(position));
            return;
        }
        ItemAction::PlayFromStart | ItemAction::Play => {
            play_item(services, shared, None);
            return;
        }
        _ => {}
    }
    let (item, children, extras, version) = {
        let guard = lock_shared(shared);
        let Load::Loaded(data) = &guard.data else {
            return;
        };
        (
            data.item.clone(),
            data.children.clone(),
            data.extras.clone(),
            guard.version,
        )
    };
    match action {
        ItemAction::TogglePlayed => {
            let played = is_played(&item);
            mark_item_services(services, shared, item.id.clone(), Mark::Played(!played));
        }
        ItemAction::ToggleFavorite => {
            let favorite = is_favorite(&item);
            mark_item_services(services, shared, item.id.clone(), Mark::Favorite(!favorite));
        }
        ItemAction::Download => {
            if let Some(offer) = services.downloads.offer(&item) {
                // The version the page shows, so the file that arrives is the one whose size
                // the row gave, rather than whatever the server negotiates by default.
                let source = spotlight::selected_source(&item, version).map(|source| source.id.clone());
                services.download_source(offer, &item, source);
            }
        }
        ItemAction::PlayAll | ItemAction::Shuffle => {
            let mut items: Vec<BaseItemDto> = children.iter().filter(|child| is_playable(child)).cloned().collect();
            if matches!(action, ItemAction::Shuffle) {
                shuffle(&mut items);
            }
            if items.is_empty() {
                services.toast(Toast::info(tr!("item-nothing-to-play")));
            } else {
                services.play_all(items);
            }
        }
        // A trailer file plays here; a trailer on the web opens in the browser.
        ItemAction::Trailer => {
            if let Some(trailer) = extras.iter().find(|extra| extra.kind == BaseItemKind::Trailer).cloned() {
                services.play(&trailer, PlayOptions::default());
            } else if let Some(trailer) = item.remote_trailers.first()
                && let Some(tx) = tx
            {
                let _ = tx.open_url(&trailer.url);
            }
        }
        ItemAction::AddToPlaylist => {
            open_add_dialog_services(services, wake, add_slot, &item);
        }
        ItemAction::SearchSubtitles => {
            let mut guard = lock_shared(shared);
            guard.subtitle_search = Some(crate::views::subtitle_search::SubtitleSearch::new(
                services, wake, &item,
            ));
        }
        ItemAction::SyncSubtitles => {
            let mut guard = lock_shared(shared);
            guard.subtitle_sync = Some(crate::views::subtitle_sync::SubtitleSync::new(
                services, wake, &item, None,
            ));
        }
        ItemAction::EditPlaylist => {
            open_edit_dialog_services(services, wake, shared, &item);
        }
        ItemAction::DeletePlaylist => {
            open_delete_dialog_services(shared, &item);
        }
        ItemAction::MediaInfo => {
            if let Some(source) = spotlight::selected_source(&item, version).cloned()
                && let Ok(mut guard) = media_slot.lock()
            {
                *guard = Some(MediaInfo::new(&item.name, &source));
            }
        }
        // Handled above.
        ItemAction::More | ItemAction::Resume(_) | ItemAction::PlayFromStart | ItemAction::Play => {}
    }
}

/// Opens the *Add to playlist* dialog on `item`, from a context with the services.
fn open_add_dialog_services(services: &Services, wake: &Wake, slot: &AddToPlaylistSlot, item: &BaseItemDto) {
    let dialog = AddToPlaylist::new(item, services.session.client.clone(), wake);
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(dialog);
    }
}

/// Opens the *Edit playlist* dialog on `item`, from a context with the services. Its slot
/// lives in the shared state, so the dispatch needs no new plumbing.
fn open_edit_dialog_services(services: &Services, wake: &Wake, shared: &SharedRef, item: &BaseItemDto) {
    let slot = {
        let guard = lock_shared(shared);
        guard.edit_playlist_slot.clone()
    };
    let dialog = EditPlaylist::new(item, services.session.client.clone(), wake);
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(dialog);
    }
}

/// Opens the *Delete playlist* confirmation on `item`.
fn open_delete_dialog_services(shared: &SharedRef, item: &BaseItemDto) {
    let slot = {
        let guard = lock_shared(shared);
        guard.delete_playlist_slot.clone()
    };
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(DeletePlaylist::new(item));
    }
}

/// Opens the *Add to playlist* dialog on `item`, from a press handler.
fn open_add_dialog_state(st: &mut State, slot: &AddToPlaylistSlot, item: &BaseItemDto) {
    let client = st.services().session.client.clone();
    let wake = st.wake();
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(AddToPlaylist::new(item, client, &wake));
    }
}

/// [`run_action`] from a press handler or a menu pick, which has the app state: *More* opens
/// its menu here (the keyboard path has no app state; see the module docs).
pub(super) fn run_action_state(
    st: &mut State,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    action: ItemAction,
    tx: Option<&mut Tx>,
) {
    if matches!(action, ItemAction::More) {
        open_more_menu(st, shared, add_slot, media_slot, Opened::Pointer);
        return;
    }
    let wake = st.wake();
    let Some((_, services, nav)) = st.top_page_mut() else {
        return;
    };
    run_action(services, nav, &wake, shared, add_slot, media_slot, action, tx);
}

/// The More menu's rows, from the item's state: `more_actions` on a desktop hero.
pub(crate) fn open_more_menu(
    st: &mut State,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    opened: Opened,
) {
    let can_search = st.services().session.user.can_manage_subtitles();
    let item = {
        let guard = lock_shared(shared);
        match &guard.data {
            Load::Loaded(data) => data.item.clone(),
            _ => return,
        }
    };
    let actions = more_actions(&item, can_search, true);
    if actions.is_empty() {
        return;
    }
    let download = header::download_look(&st.services().downloads, &item);
    let entries: Vec<Entry> = actions
        .iter()
        .map(|&action| more_entry(action, &item, &download))
        .collect();
    let shared2 = shared.clone();
    let add2 = add_slot.clone();
    let media2 = media_slot.clone();
    st.open_menu(
        "item-more",
        entries,
        opened,
        MenuOptions {
            width: Some(spotlight::MENU_W),
            title: Some(item.name.clone()),
            kit_trigger: true,
            ..Default::default()
        },
        None,
        move |st: &mut State, index: usize| {
            if let Some(&action) = actions.get(index) {
                run_action_state(st, &shared2, &add2, &media2, action, None);
            }
        },
    );
}

/// An item's context menu (a card or row's secondary press), hung from `anchor` (or at
/// `point`, where the press landed, for the kit rendering) and carried out by the services,
/// with *Add to playlist* opening the page's dialog and *Play from here* playing
/// `from_here` (the list from the pressed entry on).
#[allow(clippy::too_many_arguments)]
pub(super) fn open_item_menu_state(
    st: &mut State,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    item: BaseItemDto,
    anchor: String,
    tokens: crate::theme::Tokens,
    in_list: bool,
    from_here: Vec<BaseItemDto>,
    point: Option<(f32, f32)>,
) {
    let queue = st.services().queueing();
    let Some((entries, actions)) =
        crate::widgets::menu::item_menu_entries(&item, &st.services().downloads, queue, &tokens, in_list)
    else {
        return;
    };
    let shared2 = shared.clone();
    let add2 = add_slot.clone();
    let _ = media_slot;
    st.open_menu(
        anchor,
        entries,
        Opened::Pointer,
        MenuOptions {
            title: Some(item.name.clone()),
            ..Default::default()
        },
        point,
        move |st: &mut State, index: usize| {
            let Some(action) = actions.get(index).copied() else {
                return;
            };
            match action {
                MenuAction::PlayFromHere => {
                    st.services_mut().play_from_here(from_here.clone());
                }
                MenuAction::Mark(mark) => {
                    {
                        let mut guard = lock_shared(&shared2);
                        show_mark_in(&mut guard, &item.id, mark, false);
                    }
                    let _ = st.services_mut().carry_out(action, &item);
                }
                MenuAction::AddToPlaylist => {
                    open_add_dialog_state(st, &add2, &item);
                }
                _ => {
                    let _ = st.services_mut().carry_out(action, &item);
                }
            }
        },
    );
}

/// A More menu row. Deleting a playlist can't be taken back, so it's set apart and in red.
fn more_entry(action: ItemAction, item: &BaseItemDto, download: &DownloadLook) -> Entry {
    match action {
        ItemAction::PlayFromStart => Entry::new(tr!("item-from-start")).icon(header::GLYPH_REPLAY, true),
        ItemAction::Download => Entry::new(download.tooltip.clone()).icon(download.glyph, download.filled),
        ItemAction::TogglePlayed => {
            let played = is_played(item);
            Entry::new(tr!("item-watched"))
                .icon(
                    if played {
                        header::GLYPH_CHECK_CIRCLE
                    } else {
                        header::GLYPH_CHECK
                    },
                    played,
                )
                .toggled(played)
        }
        ItemAction::ToggleFavorite => {
            let favorite = is_favorite(item);
            Entry::new(tr!("item-favorite"))
                .icon(header::GLYPH_FAVORITE, favorite)
                .toggled(favorite)
        }
        ItemAction::AddToPlaylist => Entry::new(tr!("item-add-to-playlist")).icon("\u{e03b}", true),
        ItemAction::SearchSubtitles => Entry::new(tr!("item-search-subtitles")).icon("\u{e048}", true),
        ItemAction::SyncSubtitles => Entry::new(tr!("subtitle-sync-entry")).icon("\u{e627}", true),
        ItemAction::MediaInfo => Entry::new(tr!("item-media-info")).icon("\u{e88e}", true),
        ItemAction::EditPlaylist => Entry::new(tr!("item-edit")).icon("\u{e3c9}", true),
        _ => Entry::new(tr!("item-delete-playlist"))
            .icon("\u{e92e}", true)
            .danger()
            .separated(),
    }
}

impl ItemPage {
    /// Takes the keyboard-queued *More* menu request, for the app tick to open (the
    /// page's handlers have no app state; see [`Shared::more_requested`]).
    pub(crate) fn take_more_menu(&mut self) -> Option<(Opened, SharedRef, AddToPlaylistSlot, MediaInfoSlot)> {
        let opened = lock_shared(&self.shared).more_requested.take()?;
        Some((
            opened,
            self.shared.clone(),
            self.add_slot.clone(),
            self.media_slot.clone(),
        ))
    }
}

impl Page for ItemPage {
    fn title(&self) -> String {
        self.name.clone()
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn as_item_mut(&mut self) -> Option<&mut ItemPage> {
        Some(self)
    }

    fn on_key(&mut self, action: Action, services: &mut Services, nav: &mut Vec<NavRequest>, _tx: &mut Tx) -> bool {
        // The children rows' own keys come before the cursor's: W is a letter, not a move.
        if self.children_key(action, services) {
            return true;
        }
        browse::on_key(self, action, services, nav)
    }

    fn hide_cursor(&mut self) {
        self.cursor.hide();
    }

    fn page_scroll(&self) -> Option<PageScroll> {
        let current = PageScroll::note(self.prev_scroll.get(), self.scroll_offset.get(), self.scroll_max.get());
        self.prev_scroll.set(current);
        Some(current)
    }

    fn text_focused(&self) -> bool {
        // While a playlist dialog is up it has the keyboard (its keys are read in
        // overlay_key): the page's bound scope stands aside behind it.
        self.add_slot.lock().map(|guard| guard.is_some()).unwrap_or(false)
            || self.edit_slot().lock().map(|guard| guard.is_some()).unwrap_or(false)
            || self.delete_slot().lock().map(|guard| guard.is_some()).unwrap_or(false)
    }

    fn overlay_key(
        &mut self,
        press: &Press,
        services: &mut Services,
        _nav: &mut Vec<NavRequest>,
        _tx: &mut Tx,
    ) -> bool {
        // The subtitle dialogs' keys, before everything else (a language select's menu
        // is routed by the app's capture before this page is asked).
        {
            let mut guard = lock_shared(&self.shared);
            if let Some(dialog) = &mut guard.subtitle_search {
                // Esc is the kit dialog's dismissal (its on_close sets the dialog's closed
                // flag, refused while downloading): capture must stand aside for it, or
                // the shell's Back pops this page.
                if press.key == rune::Key::Escape {
                    return false;
                }
                // A modal: keys it doesn't use are swallowed here, not routed behind it.
                let _ = dialog.on_key(press, services);
                return true;
            }
            if let Some(dialog) = &mut guard.subtitle_sync {
                if press.key == rune::Key::Escape {
                    return false;
                }
                let _ = dialog.on_key(press, services);
                return true;
            }
        }
        // The *Add to playlist* dialog's keys, before the page's bound scope.
        if let Ok(mut guard) = self.add_slot.lock()
            && let Some(dialog) = guard.as_mut()
        {
            match press.key {
                // Esc is the kit dialog's dismissal (its on_close clears this slot):
                // capture must stand aside for it, or the shell's Back pops this page.
                rune::Key::Escape => return false,
                rune::Key::Enter => {
                    let index = dialog.highlighted();
                    let client = services.session.client.clone();
                    let wake = self.page_wake();
                    dialog.choose(index, client, &wake);
                }
                rune::Key::Up => dialog.move_highlight(-1),
                rune::Key::Down => dialog.move_highlight(1),
                rune::Key::Backspace => dialog.backspace(),
                _ => {
                    if let Some(c) = press.typed_char() {
                        dialog.type_char(c);
                    }
                }
            }
            return true;
        }
        // The *Edit playlist* dialog's keys, before the page's bound scope.
        if let Ok(mut guard) = self.edit_slot().lock()
            && let Some(dialog) = guard.as_mut()
        {
            match press.key {
                // Esc is the kit dialog's dismissal (its on_close clears this slot):
                // capture must stand aside for it, or the shell's Back pops this page.
                rune::Key::Escape => return false,
                _ => {
                    let client = services.session.client.clone();
                    let wake = self.page_wake();
                    dialog.on_key(press, client, &wake);
                }
            }
            return true;
        }
        // The *Delete playlist* confirmation's keys: Enter deletes, Esc closes.
        if let Ok(mut guard) = self.delete_slot().lock()
            && let Some(dialog) = guard.as_mut()
        {
            match press.key {
                // Esc is the kit dialog's dismissal (its on_close clears this slot):
                // capture must stand aside for it, or the shell's Back pops this page.
                rune::Key::Escape => return false,
                _ => {
                    let client = services.session.client.clone();
                    let wake = self.page_wake();
                    dialog.on_key(press, client, &wake);
                }
            }
            return true;
        }
        if let Ok(mut guard) = self.media_slot.lock() {
            // Enter closes *Media info* like its Close button; Esc is the kit dialog's
            // dismissal (its on_close clears this slot).
            if guard.is_some() && press.key == rune::Key::Enter {
                *guard = None;
                return true;
            }
            if guard.is_some() {
                return false;
            }
        }
        false
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        if self.wake.borrow().is_none() {
            *self.wake.borrow_mut() = Some(s.wake());
        }
        let size_class = s.layout_size(cx);
        let compact = layout::compact(size_class);
        self.compact_page.set(compact);
        self.hero_page.set(!compact);
        self.can_search_subtitles
            .set(s.services().session.user.can_manage_subtitles());
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let animated = s.animations(cx);
        let (content, sheet): (El, Option<El>) = {
            let guard = lock_shared(&self.shared);
            match &guard.data {
                Load::Loading => (
                    col()
                        .key("item-loading")
                        .w_full()
                        .h_full()
                        .center()
                        .child(state::spinner(&tokens, scale, animated)),
                    None,
                ),
                Load::Failed(message) => {
                    let retry = self.retry.clone();
                    (
                        col().key("item-failed").w_full().h_full().center().child(state::error(
                            message,
                            &tokens,
                            scale,
                            animated,
                            move |_st: &mut State| {
                                retry.set(true);
                            },
                        )),
                        None,
                    )
                }
                Load::Loaded(data) => {
                    let sheet = if compact && guard.more_sheet_open {
                        let download = header::download_look(&s.services().downloads, &data.item);
                        compact::more_sheet(
                            data,
                            guard.version,
                            &download,
                            self.can_search_subtitles.get(),
                            &self.shared,
                            &self.add_slot,
                            &self.media_slot,
                            s,
                            cx,
                        )
                    } else {
                        None
                    };
                    (self.view_content(data, &guard, s, cx), sheet)
                }
            }
        };
        let mut root = el().key("item-root").w_full().h_full().child(content);
        if let Some(sheet) = sheet {
            root = root.child(sheet.absolute(0., 0.));
        }
        if let Ok(guard) = self.add_slot.lock()
            && let Some(dialog) = guard.as_ref()
        {
            dialog.mount(&self.add_slot, s, cx);
        }
        let edit_slot = self.edit_slot();
        if let Ok(guard) = edit_slot.lock()
            && let Some(dialog) = guard.as_ref()
        {
            dialog.mount(&edit_slot, s, cx);
        }
        let delete_slot = self.delete_slot();
        if let Ok(guard) = delete_slot.lock()
            && let Some(dialog) = guard.as_ref()
        {
            dialog.mount(&delete_slot, s, cx);
        }
        if let Ok(guard) = self.media_slot.lock()
            && let Some(info) = guard.as_ref()
        {
            info.mount(&self.media_slot, s, cx);
        }
        {
            let guard = lock_shared(&self.shared);
            if let Some(dialog) = &guard.subtitle_search {
                dialog.mount(s, cx);
            }
            if let Some(dialog) = &guard.subtitle_sync {
                dialog.mount(s, cx);
            }
        }
        root
    }

    fn poll(&mut self, services: &mut Services, nav: &mut Vec<NavRequest>, tx: &mut Tx) -> bool {
        let mut changed = false;
        if self.retry.take() {
            {
                let mut guard = lock_shared(&self.shared);
                if matches!(guard.data, Load::Failed(_)) {
                    guard.data = Load::Loading;
                }
            }
            self.loaded_at = None;
            changed = true;
        }
        if self.marks_seen.is_none() {
            self.marks_seen = Some(services.refused_marks.sequence());
        }
        if self.loaded_at != Some(services.user_data) {
            if self.reload(services) {
                changed = true;
            } else if self.wake.borrow().is_none() {
                // No wake stashed yet (before the first view): ask again shortly.
                tx.wake_after(Duration::from_millis(16));
            }
            // A reload refused because playlist edits are pending retries when they land
            // (their completion bumps user_data); loaded_at stays behind, so this poll asks
            // again next frame.
        }
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            // An edit in flight would be overwritten by what the server had before it: the
            // playlist shows its edits until the last one bumps `user_data`.
            if !services.playlist_edits_pending(&self.item_id) {
                match result {
                    Ok(data) => {
                        if !data.item.name.is_empty() {
                            self.name = data.item.name.clone();
                        }
                        let reload_episodes = {
                            let guard = lock_shared(&self.shared);
                            guard.open_season.as_ref().is_some_and(|open| {
                                !(data.item.kind == BaseItemKind::Season && open.id == data.item.id)
                            })
                        };
                        {
                            let mut guard = lock_shared(&self.shared);
                            guard.data = Load::Loaded(data);
                            if reload_episodes {
                                if let Some(open) = guard.open_season.as_mut() {
                                    open.episodes = Load::Loading;
                                }
                                guard.episodes_task = None;
                            }
                        }
                        changed = true;
                    }
                    Err(_) if self.prefetched => {
                        if !self.reload(services) && self.wake.borrow().is_none() {
                            tx.wake_after(Duration::from_millis(16));
                        }
                    }
                    Err(err) => {
                        let message = services.handle_error(&err);
                        let mut guard = lock_shared(&self.shared);
                        guard.data = Load::Failed(message);
                        changed = true;
                    }
                }
            }
        }
        // A show's page opens one season from the start.
        self.open_season_for_page(services);
        if self.ensure_episodes_task(services) {
            changed = true;
        }
        // The open season's episodes that arrive after another season opened (or after the
        // page's own season came back) are dropped with the request that was replaced.
        {
            let mut guard = lock_shared(&self.shared);
            if let Some((season, mut task)) = guard.episodes_task.take() {
                match task.poll() {
                    Some(result) => {
                        if let Some(open) = &mut guard.open_season
                            && open.id == season
                        {
                            open.episodes = match result {
                                Ok(episodes) => Load::Loaded(episodes),
                                Err(err) => Load::Failed(services.handle_error(&err)),
                            };
                        }
                        changed = true;
                    }
                    None => {
                        guard.episodes_task = Some((season, task));
                    }
                }
            }
        }
        if self.reveal_band.get() {
            let loaded = {
                let guard = lock_shared(&self.shared);
                matches!(&guard.data, Load::Loaded(data) if episodes_state(data, &guard).loaded().is_some())
            };
            if loaded {
                self.reveal_band.set(false);
                tx.scroll_into_view("item-episodes-band");
                changed = true;
            }
        }
        changed |= self.take_back_refused_marks(&services.refused_marks);
        // The subtitle dialogs' requests.
        {
            let mut guard = lock_shared(&self.shared);
            if let Some(dialog) = &mut guard.subtitle_search {
                match dialog.poll(services) {
                    crate::views::subtitle_search::Finished::Open => changed = true,
                    crate::views::subtitle_search::Finished::Closed => guard.subtitle_search = None,
                    crate::views::subtitle_search::Finished::Added(_) => {
                        guard.subtitle_search = None;
                        services.user_data += 1;
                    }
                }
            }
            if let Some(dialog) = &mut guard.subtitle_sync {
                match dialog.poll(services) {
                    crate::views::subtitle_sync::Finished::Open => changed = true,
                    crate::views::subtitle_sync::Finished::Closed => guard.subtitle_sync = None,
                    crate::views::subtitle_sync::Finished::Unchanged => {
                        guard.subtitle_sync = None;
                        services.toast(Toast::info(tr!("subtitle-sync-unchanged")));
                    }
                    crate::views::subtitle_sync::Finished::Synced { sources, output_path } => {
                        guard.subtitle_sync = None;
                        let mut on_selected = false;
                        let version = guard.version;
                        let mut new_version = None;
                        if let Load::Loaded(data) = &mut guard.data {
                            let selected_id = data.item.media_sources.get(version).map(|source| source.id.clone());
                            data.item.media_sources = sources;
                            if let Some(id) = selected_id {
                                new_version = data.item.media_sources.iter().position(|source| source.id == id);
                            }
                            on_selected = data
                                .item
                                .media_sources
                                .get(new_version.unwrap_or(version))
                                .is_some_and(|source| crate::tracks::external_subtitle(source, &output_path).is_some());
                        }
                        if let Some(index) = new_version {
                            guard.version = index;
                        }
                        guard.synced_subtitle = crate::config::Config::load()
                            .subtitle_sync_auto_select()
                            .then_some(output_path);
                        services.user_data += 1;
                        services.toast(if on_selected {
                            Toast::success(tr!("subtitle-sync-added"))
                        } else {
                            Toast::info(tr!("subtitle-sync-other-version"))
                        });
                    }
                }
            }
        }
        // The dialogs' requests.
        {
            let mut guard = match self.add_slot.lock() {
                Ok(guard) => guard,
                Err(_) => return changed,
            };
            if let Some(dialog) = guard.as_mut() {
                let was_busy = dialog.busy() || dialog.has_loading();
                if !dialog.poll(services) {
                    *guard = None;
                }
                changed |= was_busy;
            }
        }
        {
            let slot = self.edit_slot();
            let mut guard = match slot.lock() {
                Ok(guard) => guard,
                Err(_) => return changed,
            };
            if let Some(dialog) = guard.as_mut() {
                let was_busy = dialog.busy() || dialog.has_loading();
                if !dialog.poll(services) {
                    *guard = None;
                }
                changed |= was_busy;
            }
        }
        {
            let slot = self.delete_slot();
            let mut guard = match slot.lock() {
                Ok(guard) => guard,
                Err(_) => return changed,
            };
            if let Some(dialog) = guard.as_mut() {
                let was_busy = dialog.busy();
                let keep_open = dialog.poll(services);
                let deleted = dialog.deleted();
                if !keep_open {
                    *guard = None;
                }
                if deleted {
                    // Back to the page before the playlist's, which is gone.
                    nav.push(NavRequest::Back);
                }
                changed |= was_busy;
            }
        }
        if self.cursor.take_reveal() {
            if let Some(key) = self.reveal_key() {
                tx.scroll_into_view(key);
            }
            changed = true;
        }
        changed
    }
}

impl Browse for ItemPage {
    fn cursor(&mut self) -> &mut Cursor {
        &mut self.cursor
    }

    /// The sections in the order they appear on the page (a phone's top to bottom, or
    /// Spotlight's, which leads with the cast and More like this): a series' or collection's
    /// children as the grid or shelf last shown, and the open season's episodes in theirs.
    fn sections(&self) -> Vec<Section> {
        let guard = lock_shared(&self.shared);
        let Load::Loaded(data) = &guard.data else {
            return Vec::new();
        };
        let slots = self.slots();
        let episodes = episodes_state(data, &guard).loaded().map_or(0, |list| list.len());
        let mut sections = vec![
            (ACTIONS, Section::row(self.actions_for(data).len())),
            (
                PICKERS,
                Section::grid(
                    usize::from(!self.compact_page.get() && data.item.media_sources.len() > 1),
                    1,
                ),
            ),
            (slots.chapters, Section::row(chapters(&data.item).len())),
            (slots.children, self.children_section(data)),
            (
                slots.episodes,
                match self.compact_page.get() {
                    true => Section::row(episodes),
                    false => Section::grid(episodes, self.episode_columns.get()),
                },
            ),
            (slots.people, Section::row(data.item.people.len())),
            (slots.extras, Section::row(data.extras.len())),
            (slots.similar, Section::row(data.similar.len())),
        ];
        sections.sort_by_key(|(slot, _)| *slot);
        sections.into_iter().map(|(_, section)| section).collect()
    }

    fn activate(&mut self, position: Position, services: &mut Services, nav: &mut Vec<NavRequest>) {
        let wake = self.page_wake();
        let slots = self.slots();
        // What the position names, cloned out from under the lock.
        enum Target {
            Action(ItemAction),
            CycleVersion,
            Chapter(Ticks),
            Person(String, String, BaseItemDto),
            PlayItem(BaseItemDto),
            Open(BaseItemDto),
            OpenSeason(BaseItemDto),
            ToggleSeason(BaseItemDto),
            OpenEpisode(BaseItemDto),
        }
        let target: Option<Target> = {
            let guard = lock_shared(&self.shared);
            let Load::Loaded(data) = &guard.data else {
                return;
            };
            match position.section {
                ACTIONS => self
                    .actions_for(data)
                    .get(position.index)
                    .map(|&action| Target::Action(action)),
                PICKERS => Some(Target::CycleVersion),
                section if section == slots.chapters => chapters(&data.item)
                    .get(position.index)
                    .map(|chapter| Target::Chapter(chapter.start_position_ticks)),
                section if section == slots.people => data
                    .item
                    .people
                    .get(position.index)
                    .map(|person| Target::Person(person.id.clone(), person.name.clone(), data.item.clone())),
                section if section == slots.extras => data.extras.get(position.index).cloned().map(Target::PlayItem),
                section if section == slots.similar => data.similar.get(position.index).cloned().map(Target::Open),
                section if section == slots.children => {
                    if series::heads(data.item.kind) {
                        data.seasons().get(position.index).cloned().map(Target::OpenSeason)
                    } else if let Some(child) = data.children.get(position.index) {
                        match child.kind {
                            BaseItemKind::Season => Some(Target::ToggleSeason(child.clone())),
                            _ => Some(Target::Open(child.clone())),
                        }
                    } else {
                        None
                    }
                }
                section if section == slots.episodes => episodes_state(data, &guard)
                    .loaded()
                    .and_then(|list| list.get(position.index))
                    .cloned()
                    .map(Target::OpenEpisode),
                _ => None,
            }
        };
        let Some(target) = target else {
            return;
        };
        match target {
            Target::Action(action) => {
                // Opened from the keyboard, the More menu highlights its first entry: queued
                // in the shared state (a key handler has no app state to open it with).
                run_action(
                    services,
                    nav,
                    &wake,
                    &self.shared,
                    &self.add_slot,
                    &self.media_slot,
                    action,
                    None,
                );
            }
            Target::CycleVersion => {
                let mut guard = lock_shared(&self.shared);
                if let Load::Loaded(data) = &guard.data {
                    let count = data.item.media_sources.len();
                    if count > 1 {
                        guard.version = (guard.version + 1) % count;
                    }
                }
            }
            Target::Chapter(start) => play_item(services, &self.shared, Some(start)),
            Target::Person(id, name, from) => {
                nav.push(NavRequest::Push(Route::person(&id, &name, Some(&from))));
            }
            Target::PlayItem(item) => {
                services.play(&item, PlayOptions::default());
            }
            Target::Open(item) => {
                nav.push(NavRequest::Push(Route::for_item(&item)));
            }
            Target::OpenSeason(season) => {
                // A phone's shelf opens the season in place; on Spotlight the band is below
                // the fold, so the key brings it into view.
                self.open_season_for(&season, &wake, services);
                if !self.compact_page.get() {
                    self.reveal_band.set(true);
                }
            }
            Target::ToggleSeason(season) => {
                let opened = {
                    let mut guard = lock_shared(&self.shared);
                    toggle_season_in(&mut guard, &season, &services.session.client, &wake)
                };
                if opened {
                    self.reveal_band.set(true);
                }
            }
            Target::OpenEpisode(episode) => {
                nav.push(NavRequest::Push(Route::for_item(&episode)));
            }
        }
    }

    /// Left and Right on the version picker step it, and stay on it at either end.
    fn adjust(
        &mut self,
        position: Position,
        forward: bool,
        _services: &mut Services,
        _nav: &mut Vec<NavRequest>,
    ) -> bool {
        if position.section != PICKERS {
            return false;
        }
        let mut guard = lock_shared(&self.shared);
        if let Load::Loaded(data) = &guard.data {
            let count = data.item.media_sources.len();
            if count > 1 {
                guard.version = if forward {
                    (guard.version + 1).min(count - 1)
                } else {
                    guard.version.saturating_sub(1)
                };
            }
        }
        true
    }
}

impl ItemPage {
    /// Opens `season`'s episodes in the season line (the keyboard's version of a press).
    fn open_season_for(&mut self, season: &BaseItemDto, wake: &Wake, services: &Services) {
        let mut guard = lock_shared(&self.shared);
        open_season_in_shared(&mut guard, season, &services.session.client, wake);
    }
}

async fn load(client: Client, item_id: String) -> jellyfin::Result<ItemData> {
    let item = client
        .item(
            &item_id,
            &[
                ItemField::Overview,
                ItemField::Genres,
                ItemField::MediaSources,
                ItemField::People,
                ItemField::Studios,
                ItemField::Tags,
                ItemField::Taglines,
                ItemField::RemoteTrailers,
                ItemField::CanDelete,
                ItemField::CanDownload,
                ItemField::Chapters,
            ],
        )
        .await?;
    let children = match item.kind {
        BaseItemKind::Series => client.seasons(&item.id, &[]).await?.items,
        BaseItemKind::Season => {
            let series_id = item.series_id.as_deref().unwrap_or_default();
            season_episodes(&client, series_id, &item.id).await?
        }
        BaseItemKind::BoxSet => {
            collection_items(
                &client,
                &item.id,
                &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
            )
            .await?
        }
        BaseItemKind::Playlist => client.playlist_items(&item.id, &[ItemField::Overview]).await?.items,
        _ => Vec::new(),
    };
    let (extras, similar, up_next) = tokio::join!(
        extras(&client, &item),
        similar(&client, &item),
        up_next(&client, &item, &children)
    );
    // A season's page leads with its series, as a show's does: the series' picture, logo and
    // facts, and its seasons for the line (or a phone's shelf) under the hero. Without them (a
    // server that won't say) the page falls back to the season's own.
    let (series, seasons) = match item.kind {
        BaseItemKind::Season => match item.series_id.clone() {
            Some(series_id) => {
                let series = client
                    .item(
                        &series_id,
                        &[
                            ItemField::Overview,
                            ItemField::Genres,
                            ItemField::Studios,
                            ItemField::Taglines,
                        ],
                    )
                    .await
                    .inspect_err(|err| tracing::warn!("couldn't load a season's series: {err}"))
                    .ok();
                let seasons = client
                    .seasons(&series_id, &[])
                    .await
                    .inspect_err(|err| tracing::warn!("couldn't load a season's series' seasons: {err}"))
                    .map(|result| result.items)
                    .unwrap_or_default();
                (series, seasons)
            }
            None => (None, Vec::new()),
        },
        _ => (None, Vec::new()),
    };
    Ok(ItemData {
        item,
        children,
        extras,
        similar,
        up_next,
        series,
        seasons,
    })
}

/// A season's own episodes. Jellyfin also lists the specials that air within the season (their
/// `AirsBeforeSeasonNumber` and so on) among them; those belong to the Specials season, which
/// lists them itself.
async fn season_episodes(client: &Client, series_id: &str, season_id: &str) -> jellyfin::Result<Vec<BaseItemDto>> {
    let episodes = client
        .episodes(
            series_id,
            Some(season_id),
            &[ItemField::Overview, ItemField::CanDownload],
        )
        .await?;
    Ok(own_episodes(episodes.items, season_id))
}

/// `episodes` without those of another season (an episode that names no season stays).
fn own_episodes(mut episodes: Vec<BaseItemDto>, season_id: &str) -> Vec<BaseItemDto> {
    episodes.retain(|episode| episode.season_id.as_deref().is_none_or(|id| id == season_id));
    episodes
}

/// The episode Play starts on a series' or season's page. Without it there's no Play button,
/// so a failure only leaves that out.
async fn up_next(client: &Client, item: &BaseItemDto, children: &[BaseItemDto]) -> Option<BaseItemDto> {
    match item.kind {
        BaseItemKind::Season => first_unwatched(children).cloned(),
        BaseItemKind::Series => episodes_of(client, item)
            .await
            .inspect_err(|err| tracing::warn!("couldn't load the series' episodes: {err}"))
            .ok()
            .and_then(|episodes| first_unwatched(&episodes).cloned()),
        _ => None,
    }
}

/// Trailers first, then the other extras. They're secondary, so a failure leaves them out.
async fn extras(client: &Client, item: &BaseItemDto) -> Vec<BaseItemDto> {
    let count = |count: Option<u32>| count.unwrap_or(0) > 0;
    let (trailers, features) = tokio::join!(
        async {
            match count(item.local_trailer_count) {
                true => client.local_trailers(&item.id).await,
                false => Ok(Vec::new()),
            }
        },
        async {
            match count(item.special_feature_count) {
                true => client.special_features(&item.id).await,
                false => Ok(Vec::new()),
            }
        },
    );
    let mut extras = trailers
        .inspect_err(|err| tracing::warn!("couldn't load trailers: {err}"))
        .unwrap_or_default();
    extras.extend(
        features
            .inspect_err(|err| tracing::warn!("couldn't load extras: {err}"))
            .unwrap_or_default(),
    );
    extras
}

/// "More like this" for movies and shows.
async fn similar(client: &Client, item: &BaseItemDto) -> Vec<BaseItemDto> {
    if !matches!(item.kind, BaseItemKind::Movie | BaseItemKind::Series) {
        return Vec::new();
    }
    client
        .similar(&item.id, SIMILAR_LIMIT, &[ItemField::PrimaryImageAspectRatio])
        .await
        .map(|result| result.items)
        .inspect_err(|err| tracing::warn!("couldn't load similar items: {err}"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use jellyfin::Ticks;
    use jellyfin::models::BaseItemDto;

    use super::{
        EntryAction, Episodes, ItemAction, ItemData, ItemPage, Shared, Slots, episodes_state, hero_actions,
        item_actions, more_actions, move_entry_in, own_episodes,
    };
    use crate::browse::{Position, Section};
    use crate::item_menu::{Mark, PlaylistEdit, is_favorite, is_played};
    use crate::widgets::menu::{REFUSED_MARKS_KEPT, RefusedMarks};
    use crate::widgets::text::Load;

    fn movie(resume: bool, local_trailers: u32) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": "movie",
            "Name": "Movie",
            "Type": "Movie",
            "LocalTrailerCount": local_trailers,
            "UserData": {
                "Played": false,
                "PlaybackPositionTicks": if resume { 10_000_000 } else { 0 },
                "IsFavorite": false,
            },
        }))
        .expect("movie")
    }

    /// A collection, for the hero's row: Play all and Shuffle, with nothing to play itself.
    fn collection() -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": "collection",
            "Name": "Collection",
            "Type": "BoxSet",
            "UserData": { "Played": false, "PlaybackPositionTicks": 0, "IsFavorite": false },
        }))
        .expect("collection")
    }

    /// A show with a next episode to resume, so its hero has a Resume with From start behind it.
    fn show() -> (BaseItemDto, BaseItemDto) {
        let series: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "series",
            "Name": "Show",
            "Type": "Series",
            "UserData": { "Played": false, "PlaybackPositionTicks": 0, "IsFavorite": false },
        }))
        .expect("series");
        let episode: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "episode",
            "Name": "Episode",
            "Type": "Episode",
            "SeriesId": "series",
            "UserData": { "Played": false, "PlaybackPositionTicks": 10_000_000, "IsFavorite": false },
        }))
        .expect("episode");
        (series, episode)
    }

    /// What leaves Spotlight's hero goes into its More menu, so it has everything the header's row
    /// has: a collection's Watched and Favorite (which is why a collection always has a More). A
    /// show's row is a film's, From start and Download included.
    #[test]
    fn the_heros_row_keeps_what_its_more_menu_takes() {
        let collection = collection();
        let row = hero_actions(&collection, None, false);
        assert_eq!(
            row,
            [ItemAction::PlayAll, ItemAction::Shuffle, ItemAction::More],
            "a list's Watched and Favorite go to More"
        );
        let more = more_actions(&collection, false, true);
        assert_eq!(more, [ItemAction::TogglePlayed, ItemAction::ToggleFavorite]);

        let (series, episode) = show();
        let row = hero_actions(&series, Some(&episode), false);
        assert_eq!(
            row,
            [
                ItemAction::Resume(Ticks(10_000_000)),
                ItemAction::PlayFromStart,
                ItemAction::TogglePlayed,
                ItemAction::ToggleFavorite,
                ItemAction::Download,
                ItemAction::More,
            ],
            "a show's row is a film's"
        );
        assert_eq!(more_actions(&series, false, true), [ItemAction::AddToPlaylist]);
        assert_eq!(
            row,
            item_actions(&series, Some(&episode), false),
            "the phone's row is the same"
        );
    }

    /// The sections' order: Spotlight leads with the item's own cards, then the chapters, the cast
    /// and More like this, and keeps the extras for last; a phone has the chapters and the cards
    /// first, as it always has.
    #[test]
    fn the_sections_follow_the_layouts_order() {
        let spotlight = Slots::of(true);
        assert_eq!(
            [
                spotlight.children,
                spotlight.episodes,
                spotlight.chapters,
                spotlight.people,
                spotlight.similar
            ],
            [2, 3, 4, 5, 6],
            "the chapters before the cast and More like this on a desktop"
        );
        let phone = Slots::of(false);
        assert_eq!(
            [phone.chapters, phone.children, phone.episodes, phone.people],
            [2, 3, 4, 5],
            "a phone keeps its own shelves first"
        );
    }

    #[test]
    fn the_actions_follow_the_item_state() {
        let fresh = item_actions(&movie(false, 0), None, false);
        assert_eq!(
            fresh,
            [
                ItemAction::Play,
                ItemAction::TogglePlayed,
                ItemAction::ToggleFavorite,
                // A movie can go in a playlist, so it has the More menu.
                ItemAction::More,
            ]
        );
        let partway = item_actions(&movie(true, 1), None, false);
        assert_eq!(
            partway,
            [
                ItemAction::Resume(Ticks(10_000_000)),
                ItemAction::PlayFromStart,
                ItemAction::Trailer,
                ItemAction::TogglePlayed,
                ItemAction::ToggleFavorite,
                ItemAction::More,
            ]
        );
    }

    fn loaded_page(played: bool, favorite: bool, marks_seen: u64) -> ItemPage {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "movie",
            "Name": "Movie",
            "Type": "Movie",
            "UserData": {
                "Played": played,
                "PlaybackPositionTicks": 0,
                "IsFavorite": favorite,
            },
        }))
        .expect("movie");
        let mut page = ItemPage::new("movie".into(), "Movie".into());
        page.marks_seen = Some(marks_seen);
        page.shared.lock().expect("shared").data = Load::Loaded(ItemData {
            item,
            children: Vec::new(),
            extras: Vec::new(),
            similar: Vec::new(),
            up_next: None,
            series: None,
            seasons: Vec::new(),
        });
        page
    }

    fn shown(page: &ItemPage) -> (bool, bool) {
        let guard = page.shared.lock().expect("shared");
        let Load::Loaded(data) = &guard.data else {
            panic!("the page should be loaded");
        };
        (is_played(&data.item), is_favorite(&data.item))
    }

    #[test]
    fn a_page_takes_back_every_refusal_it_missed_once() {
        let mut refused = RefusedMarks::default();
        refused.push("movie".into(), Mark::Played(true));
        refused.push("elsewhere".into(), Mark::Favorite(true));
        refused.push("movie".into(), Mark::Favorite(true));

        // It showed both ahead of the server; the refusals came while it was off screen.
        let mut page = loaded_page(true, true, 0);
        page.take_back_refused_marks(&refused);
        assert_eq!(shown(&page), (false, false));

        // Its sequence caught up: the same log doesn't take a later mark back.
        {
            let mut guard = page.shared.lock().expect("shared");
            super::show_mark_in(&mut guard, "movie", Mark::Played(true), false);
            super::show_mark_in(&mut guard, "movie", Mark::Favorite(true), false);
        }
        page.take_back_refused_marks(&refused);
        assert_eq!(shown(&page), (true, true));

        // A page made after the refusals starts at the log's sequence and takes nothing back.
        let mut fresh = loaded_page(true, true, refused.sequence());
        fresh.take_back_refused_marks(&refused);
        assert_eq!(shown(&fresh), (true, true));

        // Only the newest refusals are kept.
        let mut many = RefusedMarks::default();
        for i in 0..REFUSED_MARKS_KEPT + 5 {
            many.push(format!("item-{i}"), Mark::Played(true));
        }
        assert_eq!(many.after(0).count(), REFUSED_MARKS_KEPT);
        assert_eq!(many.sequence(), (REFUSED_MARKS_KEPT + 5) as u64);
    }

    /// A page whose item is of `kind`, with `children` under it.
    fn page_with_children(kind: &str, children: Vec<BaseItemDto>) -> ItemPage {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "item",
            "Name": "Item",
            "Type": kind,
        }))
        .expect("item");
        let page = ItemPage::new("item".into(), "Item".into());
        page.shared.lock().expect("shared").data = Load::Loaded(ItemData {
            item,
            children,
            extras: Vec::new(),
            similar: Vec::new(),
            up_next: None,
            series: None,
            seasons: Vec::new(),
        });
        page
    }

    /// A playlist entry, whose entry id is its item id (as Jellyfin 12.2 gives them).
    fn entry(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": id.to_uppercase(),
            "Type": "Movie",
            "PlaylistItemId": id,
        }))
        .expect("entry")
    }

    fn data_of(page: &ItemPage) -> ItemData {
        let guard = page.shared.lock().expect("shared");
        match &guard.data {
            Load::Loaded(data) => ItemData {
                item: data.item.clone(),
                children: data.children.clone(),
                extras: data.extras.clone(),
                similar: data.similar.clone(),
                up_next: data.up_next.clone(),
                series: data.series.clone(),
                seasons: data.seasons.clone(),
            },
            _ => panic!("the page should be loaded"),
        }
    }

    fn order_in(shared: &Shared) -> Vec<String> {
        match &shared.data {
            Load::Loaded(data) => data.children.iter().map(|entry| entry.id.clone()).collect(),
            _ => panic!("loaded"),
        }
    }

    /// Jellyfin lists a special that airs within Season 1 among Season 1's episodes; the page
    /// leaves it to the Specials season.
    #[test]
    fn a_seasons_episodes_leave_out_specials_airing_within_it() {
        let episode = |id: &str, season: Option<&str>| -> BaseItemDto {
            serde_json::from_value(serde_json::json!({
                "Id": id, "Name": id, "Type": "Episode", "SeasonId": season,
            }))
            .expect("episode")
        };
        let listed = vec![
            episode("e1", Some("s1")),
            episode("special", Some("s0")),
            episode("e2", Some("s1")),
            episode("unknown", None),
        ];
        let ids: Vec<_> = own_episodes(listed, "s1").into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["e1", "e2", "unknown"]);
    }

    /// A show's seasons are one section on every layout: a phone's shelf of posters (one row)
    /// or Spotlight's line (its posters); a season's page is the same
    /// with that season open. A playlist's entries and a movie's have their own layouts.
    #[test]
    fn a_show_lays_its_seasons_out_as_one_shelf_or_line() {
        let series_page = page_with_children("Series", vec![entry("s1"), entry("s2"), entry("s3"), entry("s4")]);
        let data = data_of(&series_page);
        assert_eq!(series_page.children_section(&data), Section::row(4));
        series_page.hero_page.set(true);
        assert_eq!(series_page.children_section(&data), Section::row(4));

        let season = page_with_children("Season", vec![entry("e1"), entry("e2")]);
        {
            let mut guard = season.shared.lock().expect("shared");
            if let Load::Loaded(data) = &mut guard.data {
                data.seasons = vec![entry("s1"), entry("s2")];
            }
        }
        let data = data_of(&season);
        assert_eq!(season.children_section(&data), Section::row(2));

        // A playlist's entries are one per row, so Up and Down walk them.
        let playlist = page_with_children("Playlist", vec![entry("a")]);
        let data = data_of(&playlist);
        assert_eq!(playlist.children_section(&data), Section::grid(1, 1));
        // Nothing under a movie.
        let movie = page_with_children("Movie", Vec::new());
        let data = data_of(&movie);
        assert_eq!(movie.children_section(&data), Section::row(0));
    }

    #[test]
    fn a_playlist_entry_follows_its_move_and_stops_at_the_ends() {
        let mut page = page_with_children("Playlist", vec![entry("a"), entry("b"), entry("c")]);
        // Down from the top swaps the first two, and the change carries the entry's id.
        assert_eq!(
            page.move_entry(0, EntryAction::Down),
            Some(PlaylistEdit::Move {
                entry_id: "a".into(),
                to: 1,
            })
        );
        {
            let guard = page.shared.lock().expect("shared");
            assert_eq!(order_in(&guard), ["b", "a", "c"]);
        }
        // At either end there's nothing to send.
        assert_eq!(page.move_entry(0, EntryAction::Up), None);
        assert_eq!(page.move_entry(2, EntryAction::Down), None);
        {
            let guard = page.shared.lock().expect("shared");
            assert_eq!(order_in(&guard), ["b", "a", "c"]);
        }

        // A highlighted entry's cursor follows it, and the move brings it back into view.
        page.cursor.show_at(Position {
            section: Slots::of(false).children,
            index: 1,
        });
        page.cursor.take_reveal();
        assert_eq!(
            page.move_entry(1, EntryAction::Down),
            Some(PlaylistEdit::Move {
                entry_id: "a".into(),
                to: 2,
            })
        );
        {
            let guard = page.shared.lock().expect("shared");
            assert_eq!(order_in(&guard), ["b", "c", "a"]);
        }
        assert_eq!(
            page.cursor.selected(),
            Some(Position {
                section: Slots::of(false).children,
                index: 2,
            })
        );
        assert!(page.cursor.take_reveal());

        // Removing it leaves the cursor on the row that takes its place.
        assert_eq!(
            page.move_entry(2, EntryAction::Remove),
            Some(PlaylistEdit::Remove { entry_id: "a".into() })
        );
        {
            let guard = page.shared.lock().expect("shared");
            assert_eq!(order_in(&guard), ["b", "c"]);
        }
        assert_eq!(
            page.cursor.selected(),
            Some(Position {
                section: Slots::of(false).children,
                index: 1,
            })
        );
    }

    /// The open season's episodes on a season's own page are its children; elsewhere they are
    /// the opened season's loaded list.
    #[test]
    fn a_seasons_own_episodes_come_with_the_page() {
        let mut page = page_with_children("Season", vec![entry("e1"), entry("e2")]);
        {
            let mut guard = page.shared.lock().expect("shared");
            guard.open_season = Some(super::OpenSeason {
                id: "item".into(),
                name: "Item".into(),
                episodes: Load::Loaded(Vec::new()),
            });
            let Load::Loaded(data) = &guard.data else {
                panic!("loaded");
            };
            assert!(matches!(episodes_state(data, &guard), Episodes::Loaded(list) if list.len() == 2));
        }
        let _ = &mut page;
    }

    #[test]
    fn moving_an_entry_the_server_did_not_id_sends_nothing() {
        let mut page = page_with_children(
            "Playlist",
            vec![{
                let mut orphan = entry("orphan");
                orphan.playlist_item_id = None;
                orphan
            }],
        );
        assert_eq!(page.move_entry(0, EntryAction::Remove), None);
        let mut guard = page.shared.lock().expect("shared");
        assert_eq!(move_entry_in(&mut guard, 0, EntryAction::Down), None);
    }
}
