//! Detail page for a movie, series, season or episode, and for collections and playlists
//! (whose entries can be reordered and removed here).
//!
//! The page follows `views/home.rs`: data loads through a [`Task`] polled in `show` and what's on
//! screen stays until new data arrives, the page loads again when `services.user_data` moves on,
//! the browse cursor moves over its sections, and what the drawing asked for is carried out
//! after the frame. This file holds the page's state, keys and loading; `spotlight.rs` and
//! `series.rs` draw Spotlight's top for a desktop, `compact.rs` a phone's page and its More
//! sheet, `children.rs` the seasons and rows, and `shelves.rs` the shelves under them.
//!
//! A show's page leads with its series on every layout: a desktop's is Spotlight's (the hero, the
//! season line and the open season's grid, `series.rs`); a phone's is a 300-point band, its
//! seasons as a shelf of posters and the open season's episodes as one sideways shelf of stills,
//! scrolled to the next episode (`compact.rs`). A season's page is the same with that season
//! open. A playlist's entries are rows with the image, heading, runtime, overview and the Watched
//! toggle; they also move and remove their entry: on screen at once, then on the server one edit
//! at a time in the order they were made. The queue is the services' (`item_menu.rs`), so leaving
//! the page doesn't lose an edit on its way.
//!
//! Watched and Favorite show at once and go back if the server refuses: the services remember
//! the refusal in a numbered log (`Services::refused_marks`) and the page takes the change back
//! whenever it next draws, since a reload would fail too while the server is down. The icons pop
//! as the item turns watched or favorite ([`crate::motion`]).
//!
//! The desktop's More and version menus are [`PopupMenu`]s, so the keyboard can walk them; Enter
//! on More opens its menu with the first entry highlighted. A phone's More is a bottom sheet
//! (`widgets::sheet`), with the item's every other action in its groups, versions included.

mod children;
mod compact;
mod header;
mod media_info;
pub mod prefetch;
mod series;
mod shelves;
mod spotlight;

use std::collections::HashSet;

use egui::{Align, Id, Margin, Rect, RectAlign, Response, Ui};
use egui_material_icons::icons::{
    ICON_CHECK, ICON_CHECK_CIRCLE, ICON_DELETE, ICON_EDIT, ICON_FAVORITE, ICON_INFO, ICON_PLAYLIST_ADD, ICON_REPLAY,
    ICON_SUBTITLES, ICON_SYNC,
};
use jellyfin::models::{BaseItemDto, BaseItemKind, ChapterInfo, ItemField, ItemSortBy};
use jellyfin::{Client, ItemsQuery, Ticks};

use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::config::Config;
use crate::i18n::{self, tr};
use crate::item_menu::{
    Mark, PlaylistEdit, can_add_to_playlist, can_search_subtitles, episodes_of, first_unwatched, is_favorite,
    is_playable, is_played, resume_point,
};
use crate::keys::{Action, Scope};
use crate::nav::{NavRequest, Route};
use crate::playback::{PlayOptions, SubtitleChoice};
use crate::task::Task;
use crate::toasts::Toast;
use crate::tracks;
use crate::views::dialogs::{AddToPlaylist, DeletePlaylist, EditPlaylist};
use crate::views::item::header::DownloadLook;
use crate::views::subtitle_search::{Finished, SubtitleSearch};
use crate::views::subtitle_sync::{self, SubtitleSync};
use crate::views::{Page, PageCx};
use crate::widgets::episode_card;
use crate::widgets::menu::{MenuAction, RefusedMarks};
use crate::widgets::popup::{Entry, Opened, PopupMenu};
use crate::widgets::text::{Load, POSTER_W, episode_label, runtime_text};
use crate::widgets::{backdrop, button, media_row, state, surface};
use crate::{motion, theme};
use children::{band_reveal, with_gap_above};
use header::version_label;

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

/// How many of a collection's or a playlist's children one page of the item page fetches: the
/// library grid's page size.
const CHILDREN_PAGE: u32 = 100;

/// One page of a collection's children, in the order [`collection_items`] lists them.
async fn collection_items_page(
    client: &Client,
    collection_id: &str,
    fields: &[ItemField],
    start_index: u32,
    limit: u32,
) -> jellyfin::Result<jellyfin::models::QueryResult<BaseItemDto>> {
    let query = ItemsQuery {
        parent_id: Some(collection_id.to_owned()),
        sort_by: vec![ItemSortBy::PremiereDate, ItemSortBy::SortName],
        fields: fields.to_vec(),
        start_index: Some(start_index),
        limit: Some(limit),
        ..Default::default()
    };
    client.items(&query).await
}

/// Page `page` (`CHILDREN_PAGE` entries) of a collection's or a playlist's children, in the
/// whole list's order.
async fn children_page(
    client: &Client,
    kind: BaseItemKind,
    id: &str,
    page: usize,
) -> jellyfin::Result<Vec<BaseItemDto>> {
    let start = (page as u32) * CHILDREN_PAGE;
    let result = match kind {
        BaseItemKind::BoxSet => {
            collection_items_page(
                client,
                id,
                &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
                start,
                CHILDREN_PAGE,
            )
            .await?
        }
        BaseItemKind::Playlist => {
            client
                .playlist_items_page(id, &[ItemField::Overview], start, CHILDREN_PAGE)
                .await?
        }
        _ => return Ok(Vec::new()),
    };
    Ok(result.items)
}

/// Every child of a collection or playlist from `start` on: what a *Play all* (or a *Play from
/// here* past the loaded pages) plays. Stops at the first short page, so a server that
/// under-reports its count still ends.
async fn all_children(
    client: &Client,
    kind: BaseItemKind,
    id: &str,
    start: usize,
) -> jellyfin::Result<Vec<BaseItemDto>> {
    let mut out = Vec::new();
    let mut at = start;
    loop {
        let result = match kind {
            BaseItemKind::BoxSet => {
                collection_items_page(
                    client,
                    id,
                    &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
                    at as u32,
                    CHILDREN_PAGE,
                )
                .await?
            }
            BaseItemKind::Playlist => {
                client
                    .playlist_items_page(id, &[ItemField::Overview], at as u32, CHILDREN_PAGE)
                    .await?
            }
            _ => return Ok(out),
        };
        let came = result.items.len();
        out.extend(result.items);
        if came < CHILDREN_PAGE as usize {
            return Ok(out);
        }
        at += came;
    }
}

/// `2024 · 1h 42m · PG-13 · ★ 7.8`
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
        parts.push(format!("★ {}", i18n::decimal(format!("{score:.1}"))));
    }
    parts.join(" · ")
}

/// The chapters worth a shelf: a playable item's, when it has more than one.
pub fn chapters(item: &BaseItemDto) -> &[ChapterInfo] {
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
pub enum ItemAction {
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
    /// Opens the subtitle search ([`SubtitleSearch`]): movies and episodes, for users who may
    /// manage subtitles.
    SearchSubtitles,
    SyncSubtitles,
    /// Opens *Media info* ([`media_info::MediaInfo`]) on the version the page shows.
    MediaInfo,
    /// Rename or share. Offered on every playlist; the server refuses other users' ones.
    EditPlaylist,
    /// Only offered when the server says the user may delete it.
    DeletePlaylist,
    /// Start, cancel, remove or retry the download, by where it stands ([`header::download_look`]).
    Download,
    /// Opens a menu of the item's less frequent actions ([`more_actions`]).
    More,
}

/// The buttons under an item's title, in order. A series or season plays `up_next`, its next
/// episode.
pub fn item_actions(item: &BaseItemDto, up_next: Option<&BaseItemDto>, subtitles: bool) -> Vec<ItemAction> {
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

/// Whether the item's own Download button is offered: a series or a season downloads its
/// episodes, whatever its own `CanDownload` says.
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
pub fn hero_actions(item: &BaseItemDto, up_next: Option<&BaseItemDto>, subtitles: bool) -> Vec<ItemAction> {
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
pub fn more_actions(item: &BaseItemDto, subtitles: bool, hero: bool) -> Vec<ItemAction> {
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
struct ItemData {
    item: BaseItemDto,
    /// Seasons of a series, episodes of a season: the kinds whose children are short enough
    /// to load whole. A collection's or a playlist's children live in [`Self::children_paged`].
    children: Vec<BaseItemDto>,
    /// A collection's or a playlist's children, fetched a page at a time as their rows come
    /// into view (the library grid's pattern): `total` slots, the loaded ones filled, the
    /// rest placeholders until their page lands. `None` for every other kind.
    children_paged: Option<PagedChildren>,
    /// Local trailers, then featurettes and other special features.
    extras: Vec<BaseItemDto>,
    /// "More like this".
    similar: Vec<BaseItemDto>,
    /// The episode a series' or season's Play starts ([`item_menu::first_unwatched`]).
    up_next: Option<BaseItemDto>,
    /// A season's series, whose picture, logo and facts its page leads with.
    series: Option<BaseItemDto>,
    /// A season page's series' seasons, the line under its hero. A series' own are its
    /// `children`.
    seasons: Vec<BaseItemDto>,
}

/// A paged list of children: a slot per child (the loaded ones filled), so the cursor's
/// positions and the rows' keys don't shift as a page arrives.
#[derive(Clone)]
struct PagedChildren {
    slots: Vec<Option<BaseItemDto>>,
    total: usize,
}

impl PagedChildren {
    /// `total` slots, the first page's entries in them. A server that under-reports its
    /// count (or a fixture without one) still shows what came.
    fn first_page(result: jellyfin::models::QueryResult<BaseItemDto>) -> Self {
        let total = (result.total_record_count as usize).max(result.items.len());
        let mut slots = vec![None; total];
        for (slot, item) in slots.iter_mut().zip(result.items) {
            *slot = Some(item);
        }
        Self { slots, total }
    }

    /// Whether any slot past `from` on is still waiting for its page.
    fn missing_after(&self, from: usize) -> bool {
        let end = self.total.min(self.slots.len());
        self.slots
            .get(from..end)
            .is_some_and(|tail| tail.iter().any(|slot| slot.is_none()))
    }
}

impl ItemData {
    /// The show a page leads with: a season's series, or the item itself.
    fn series_item(&self) -> &BaseItemDto {
        self.series.as_ref().unwrap_or(&self.item)
    }

    /// A show's seasons: a series' own children, or the ones a season's page loaded for it.
    fn seasons(&self) -> &[BaseItemDto] {
        match self.item.kind {
            BaseItemKind::Series => &self.children,
            _ => &self.seasons,
        }
    }

    /// The child at `index`, when it has loaded; `None` for a placeholder (a collection's
    /// or a playlist's page that hasn't arrived) or past the end.
    fn child_at(&self, index: usize) -> Option<&BaseItemDto> {
        match &self.children_paged {
            Some(paged) => paged.slots.get(index).and_then(|slot| slot.as_ref()),
            None => self.children.get(index),
        }
    }

    /// How many children the item has, counting the ones whose pages haven't loaded.
    fn children_total(&self) -> usize {
        match &self.children_paged {
            Some(paged) => paged.total,
            None => self.children.len(),
        }
    }

    /// The children that have loaded, in order.
    fn loaded_children(&self) -> Vec<&BaseItemDto> {
        match &self.children_paged {
            Some(paged) => paged.slots.iter().flatten().collect(),
            None => self.children.iter().collect(),
        }
    }
}

/// How many items "More like this" shows.
const SIMILAR_LIMIT: u32 = 12;
const PICKER_W: f32 = 260.;
const PICKER_H: f32 = 28.;
/// The version label's column.
const PICKER_LABEL_W: f32 = 90.;
/// Between the page's sections.
const SECTION_GAP: f32 = 24.;
const BOTTOM_PADDING: f32 = 32.;
/// Between a shelf's title and its cards.
const SHELF_TITLE_GAP: f32 = 16.;
/// Cast & crew, "More like this" and the seasons: larger cards, further apart, like Home's.
const BIG_CARD_SCALE: f32 = 1.2;
const BIG_CARD_GAP: f32 = 24.;
/// How many lines of a film's synopsis a phone shows until *More* opens the rest.
const COMPACT_OVERVIEW_ROWS: usize = 4;
/// A phone's version row: the label's column and the select's height.
const COMPACT_PICKER_LABEL_W: f32 = 76.;
const COMPACT_PICKER_H: f32 = 40.;
/// A phone's cast: round faces this wide.
const COMPACT_FACE: f32 = 64.;
/// Spotlight's page margin, the hero's words' 40 points.
pub(super) const SPOTLIGHT_PADDING: f32 = 40.;
/// Spotlight's posters on an item's page: 112 wide, 21 apart in a collection (the library grid's
/// size), and 18 apart in More like this.
pub(super) const SPOTLIGHT_POSTER_SCALE: f32 = 112. / POSTER_W;
pub(super) const SPOTLIGHT_POSTER_GAP: f32 = 21.;
pub(super) const SPOTLIGHT_SIMILAR_GAP: f32 = 18.;
/// Spotlight's cast: round faces 88 across in 108-wide cells, 8 apart (116 to the next face's
/// left edge), as the picked mockup has them.
pub(super) const SPOTLIGHT_FACE: f32 = 88.;
pub(super) const SPOTLIGHT_FACE_GAP: f32 = 8.;
/// The More menu's width.
const MENU_W: f32 = 220.;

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
            // The item's own cards first (a collection's films, a show's season line and its
            // episodes), then the chapters, the cast, More like this and the extras.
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

/// The item's own shelves, as a page draws them in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shelf {
    Chapters,
    Children,
    People,
    Similar,
    Extras,
}

/// A series' season opened on its page, and its episodes once loaded.
struct OpenSeason {
    id: String,
    name: String,
    episodes: Load<Vec<BaseItemDto>>,
}

/// An open season's episodes as the page draws them: a season page's own are its `children`, a
/// season opened on a series' page is loaded when it opens.
enum Episodes<'a> {
    Loading,
    Loaded(&'a [BaseItemDto]),
    Failed(&'a str),
}

/// The band of a season the keyboard just opened, and what its reveal still has to do: it's
/// scrolled into view as it opens, and again when its episodes are there, since the loaded band
/// is taller than the spinner's line and the first scroll would leave its cards' bottoms below
/// the fold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BandReveal {
    /// The band has just opened: bring its spinner (or its episodes, if they were that quick)
    /// into view.
    Opening,
    /// The spinner is in view and the episodes are on their way.
    Waiting,
    /// The episodes arrived (or their failure did), so the band is at its final height.
    Loaded,
}

/// What a playlist entry's buttons (or Alt+Up, Alt+Down and Delete) do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EntryAction {
    Up,
    Down,
    Remove,
}

/// A play waiting for pages not loaded yet: the rest is fetched first and the poll plays it.
/// A later press replaces it (dropping the task cancels the request).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingPlay {
    /// Every child, shuffled where the Shuffle button was pressed.
    All { shuffle: bool },
    /// A playlist's entries from the pressed one on.
    FromHere,
}

/// What a row's *Play from here* plays: the entries the page already holds, or (a playlist
/// whose later pages haven't loaded) a request that fetches the rest from `from` first.
#[derive(Clone, Debug)]
enum PlayFromHere {
    Entries(Vec<BaseItemDto>),
    Rest { from: usize },
}

/// When the Watched and Favorite toggles last turned on.
#[derive(Default)]
struct Fills {
    played: Fill,
    favorite: Fill,
}

impl Fills {
    /// Starts each icon's pop whose toggle went from off to on.
    fn update(&mut self, before: (bool, bool), after: (bool, bool), now: f64) {
        self.played.update(before.0, after.0, now);
        self.favorite.update(before.1, after.1, now);
    }
}

/// When a toggle last turned on, so its icon pops for [`motion::POP`] after that and not when the
/// page shows again later.
#[derive(Default)]
struct Fill {
    at: Option<f64>,
}

impl Fill {
    /// Starts the fill if `before` was off and `now` is on.
    fn update(&mut self, before: bool, now_on: bool, now: f64) {
        if !before && now_on {
            self.at = Some(now);
        }
    }

    /// The icon's scale at `now`: popping just after it turned on, at its size after that.
    fn scale(&self, now: f64) -> f32 {
        self.at.map_or(1., |at| motion::pop_scale(now - at))
    }

    /// Whether the pop is still running, so the page asks for the next frame.
    fn popping(&self, now: f64) -> bool {
        self.at.is_some_and(|at| now - at < motion::POP)
    }
}

/// A paged children list's pages being fetched: generation, page and result.
type ChildrenRequest = (u64, usize, jellyfin::Result<Vec<BaseItemDto>>);

pub struct ItemPage {
    /// The top bar's title: the route's name until the item loads.
    name: String,
    item_id: String,
    data: Load<ItemData>,
    loading: Option<Task<jellyfin::Result<ItemData>>>,
    /// [`ItemPage::loading`] was taken over from [`prefetch::Prefetch`]. It may be a while old, so
    /// if it failed the page asks again rather than show the error.
    prefetched: bool,
    /// The `services.user_data` the data was loaded at; `None` before the first load or after
    /// Retry.
    loaded_at: Option<u64>,
    /// A paged children list's pages being fetched: generation, page and result.
    children_requests: Vec<Task<ChildrenRequest>>,
    /// The pages asked for, including those still in flight: a row only asks once.
    children_pages_requested: HashSet<usize>,
    /// Pages whose request failed, waiting for their rows to leave the screen and come back.
    children_failed: HashSet<usize>,
    /// Why a paged children request failed, for the page's notice with Retry.
    children_error: Option<String>,
    /// Why the last refresh failed while the page already had its item. What's on screen stays
    /// up and the notice carries Retry; only a page with nothing loaded shows the error state.
    refresh_failed: Option<String>,
    /// The pages on screen in the last frame, for retrying a failed page once its rows return.
    children_visible: HashSet<usize>,
    /// Bumped whenever the item's data is replaced, so a page landing from the data before it
    /// is dropped rather than filled into the new slots.
    children_generation: u64,
    /// A play of the item's children waiting for the pages it needs.
    play_request: Option<(PendingPlay, Task<jellyfin::Result<Vec<BaseItemDto>>>)>,
    /// The Watched and Favorite icons fill in when the item turns watched or favorite.
    fills: Fills,
    /// The chosen media source, an index into the item's versions. Used only when there is
    /// more than one (`selected_version`).
    version: usize,
    cursor: Cursor,
    /// Season cards per row from the last frame: the keys use the layout the page last showed,
    /// since the column count only comes out of its width.
    columns: usize,
    /// Episode rows per row from the last frame (a season's own and the open season's), for
    /// the keys as `columns` is.
    episode_columns: usize,
    /// A series' season whose episodes show in a band under the seasons.
    open_season: Option<OpenSeason>,
    /// A season just closed, kept while its band folds away under the seasons.
    closing_season: Option<OpenSeason>,
    /// A band the page still has to scroll into view, set by Enter on a season card: the band
    /// opens below the fold at the default window size, so without this the key looks like a
    /// no-op until the next one.
    reveal_band: Option<BandReveal>,
    /// The open season's episodes request, and the season it's for: one that arrives after
    /// another season opened (or the page's own season came back) is dropped with it.
    episodes: Option<(String, Task<jellyfin::Result<Vec<BaseItemDto>>>)>,
    /// A phone shows the whole synopsis rather than its first lines (*More*).
    overview_open: bool,
    /// The page is Spotlight's, with the hero at its top (a film, an episode, a collection or a
    /// playlist on a desktop): its actions are [`hero_actions`]'. A phone's page is laid out by
    /// `compact.rs`, with Resume (or Play) and More as its row. Set as the page draws, for the
    /// cursor's sections too.
    hero_page: bool,
    /// The page is a phone's (`layout::Size::Compact`): its header, its shelves and its More
    /// sheet are `compact.rs`'. Set as the page draws, for the actions the cursor walks.
    compact_page: bool,
    /// The More menu was asked for this frame, by the button or by Enter on the cursor (which
    /// starts its highlight on the first entry): its popup opens before the frame draws it.
    more_requested: Option<Opened>,
    /// The last [`RefusedMarks`] sequence this page has applied. Refusals after it are taken
    /// back as the page draws, even ones that came while it was off screen; a page made after a
    /// refusal starts at the current sequence.
    marks_seen: u64,
    add_to_playlist: Option<AddToPlaylist>,
    subtitle_search: Option<SubtitleSearch>,
    subtitle_sync: Option<SubtitleSync>,
    synced_subtitle: Option<String>,
    /// The signed-in user may search for subtitles; read from the services as the page draws.
    can_search_subtitles: bool,
    edit_playlist: Option<EditPlaylist>,
    delete_playlist: Option<DeletePlaylist>,
    media_info: Option<media_info::MediaInfo>,
}

impl ItemPage {
    /// `marks_seen` is the services' refusal sequence when the page is made
    /// (`RefusedMarks::sequence`): a page opened after a refusal shows the server's state and
    /// has nothing to take back.
    pub fn new(item_id: String, name: String, marks_seen: u64) -> Self {
        Self {
            name,
            item_id,
            data: Load::Loading,
            loading: None,
            prefetched: false,
            loaded_at: None,
            children_requests: Vec::new(),
            children_pages_requested: HashSet::new(),
            children_failed: HashSet::new(),
            children_error: None,
            refresh_failed: None,
            children_visible: HashSet::new(),
            children_generation: 0,
            play_request: None,
            fills: Fills::default(),
            version: 0,
            cursor: Cursor::default(),
            columns: 1,
            episode_columns: 1,
            open_season: None,
            closing_season: None,
            reveal_band: None,
            episodes: None,
            overview_open: false,
            hero_page: false,
            compact_page: false,
            more_requested: None,
            marks_seen,
            add_to_playlist: None,
            subtitle_search: None,
            subtitle_sync: None,
            synced_subtitle: None,
            can_search_subtitles: false,
            edit_playlist: None,
            delete_playlist: None,
            media_info: None,
        }
    }

    /// Fetches the item again. What's on screen stays up until the new data arrives; a load
    /// still running is replaced, which cancels it.
    fn reload(&mut self, cx: &mut PageCx) {
        // A reload in the middle of playlist edits would show the playlist half-edited; the
        // services bump `user_data` when its last edit is done, which loads it again.
        if cx.services.playlist_edits_pending(&self.item_id) {
            return;
        }
        self.loaded_at = Some(cx.services.user_data);
        // Hovering its card may have started this already.
        let started = cx.services.prefetch.take(&self.item_id, cx.services.user_data);
        self.prefetched = started.is_some();
        self.loading = Some(started.unwrap_or_else(|| {
            let client = cx.services.session.client.clone();
            Task::spawn(cx.ctx, load(client, self.item_id.clone()))
        }));
    }

    /// The pages of a paged children list whose rows were on screen this frame: ask for the
    /// ones missing, retrying a failed page once its rows left the screen and came back.
    fn note_children_visible(&mut self, visible: HashSet<usize>, cx: &mut PageCx) {
        let total = match &self.data {
            Load::Loaded(data) => data.children_paged.as_ref().map(|paged| paged.total),
            _ => None,
        };
        let Some(total) = total else {
            self.children_visible.clear();
            return;
        };
        if total == 0 {
            self.children_visible.clear();
            return;
        }
        let previous = std::mem::take(&mut self.children_visible);
        for page in visible {
            self.children_visible.insert(page);
            let start = page * CHILDREN_PAGE as usize;
            let end = (start + CHILDREN_PAGE as usize).min(total);
            if start >= end {
                continue;
            }
            let filled = match &self.data {
                Load::Loaded(data) => data.children_paged.as_ref().is_some_and(|paged| {
                    paged
                        .slots
                        .get(start..end)
                        .is_some_and(|slots| slots.iter().all(|slot| slot.is_some()))
                }),
                _ => false,
            };
            if filled {
                continue;
            }
            if self.children_failed.contains(&page) && previous.contains(&page) {
                continue;
            }
            self.children_failed.remove(&page);
            self.request_children_page(page, cx);
        }
    }

    /// Starts a page's request, once per page per data (the data's replacement resets the
    /// sets).
    fn request_children_page(&mut self, page: usize, cx: &mut PageCx) {
        if !self.children_pages_requested.insert(page) {
            return;
        }
        let kind = match &self.data {
            Load::Loaded(data) if data.children_paged.is_some() => Some(data.item.kind),
            _ => None,
        };
        let Some(kind) = kind else {
            self.children_pages_requested.remove(&page);
            return;
        };
        let id = self.item_id.clone();
        let client = cx.services.session.client.clone();
        let generation = self.children_generation;
        self.children_requests.push(Task::spawn(cx.ctx, async move {
            let result = children_page(&client, kind, &id, page).await;
            (generation, page, result)
        }));
    }

    /// Plays the item, a series' or season's next episode, or from `start` (a chapter) with the
    /// chosen version's tracks left to the server's defaults unless a subtitle was synced here
    /// and automatic selection is on.
    fn play(&mut self, start: Option<Ticks>, cx: &mut PageCx) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let item = data.up_next.clone().unwrap_or_else(|| data.item.clone());
        let media_source_id = self.selected_version(&data.item);
        let subtitle = self
            .synced_subtitle
            .as_deref()
            .and_then(|path| {
                if matches!(
                    cx.services.downloads.state(&item.id),
                    Some(crate::downloads::DownloadState::Done { .. })
                ) {
                    return None;
                }
                item.media_sources
                    .iter()
                    .find(|source| media_source_id.is_none_or(|id| source.id == id))
                    .and_then(|source| tracks::external_subtitle(source, path))
                    .map(|stream| SubtitleChoice::Stream(stream.index))
            })
            .unwrap_or_default();
        let options = PlayOptions {
            start,
            media_source_id: media_source_id.map(str::to_owned),
            subtitle,
            ..Default::default()
        };
        cx.services.play(&item, options);
    }

    /// The chosen version's media source id, when the item has more than one.
    fn selected_version<'a>(&self, item: &'a BaseItemDto) -> Option<&'a str> {
        let count = item.media_sources.len();
        (count > 1).then(|| item.media_sources[self.version.min(count - 1)].id.as_str())
    }

    fn set_played(&mut self, item_id: String, played: bool, cx: &mut PageCx) {
        self.mark(item_id, Mark::Played(played), cx);
    }

    /// Marks an item watched or favorite: on screen right away, then on the server. A refusal
    /// comes back through `Services::refused_marks` and [`ItemPage::show_mark`] takes it back.
    fn mark(&mut self, item_id: String, change: Mark, cx: &mut PageCx) {
        self.show_mark(&item_id, change, false, cx.ctx.input(|input| input.time));
        cx.services.mark(item_id, change);
    }

    /// Shows `change` on each copy of the item on the page (itself, a child or an episode of
    /// the open season), or with `undo`, takes it back from those still showing it. The item's
    /// own toggle pops its icon when it turns on.
    fn show_mark(&mut self, item_id: &str, change: Mark, undo: bool, now: f64) {
        let Load::Loaded(data) = &mut self.data else {
            return;
        };
        let before = (is_played(&data.item), is_favorite(&data.item));
        let episodes = match self.open_season.as_mut().map(|season| &mut season.episodes) {
            Some(Load::Loaded(episodes)) => Some(episodes),
            _ => None,
        };
        // A collection's or a playlist's loaded children live in the paged slots, not in
        // `children`: chain them too, so a Watched toggle lands on a card that's on screen.
        let paged = data
            .children_paged
            .iter_mut()
            .flat_map(|paged| paged.slots.iter_mut().flatten());
        for item in std::iter::once(&mut data.item)
            .chain(data.children.iter_mut())
            .chain(data.seasons.iter_mut())
            .chain(episodes.into_iter().flatten())
            .chain(paged)
            .filter(|item| item.id == item_id)
        {
            if !undo {
                change.apply(item);
            } else if change.shown_on(item) {
                change.undone().apply(item);
            }
        }
        let after = (is_played(&data.item), is_favorite(&data.item));
        self.fills.update(before, after, now);
    }

    /// Opens `season`'s episodes under the seasons, or closes them if they're open. Returns
    /// whether it opened them.
    fn toggle_season(&mut self, season: &BaseItemDto, cx: &mut PageCx) -> bool {
        let opened = !self.open_season.as_ref().is_some_and(|open| open.id == season.id);
        if opened {
            self.open_season = Some(OpenSeason {
                id: season.id.clone(),
                name: season.name.clone(),
                episodes: Load::Loading,
            });
            self.load_episodes(cx);
            // The band unfolds again from where the closing one had folded to.
            self.closing_season = None;
        } else {
            // Its band folds away rather than vanishing; with the animations off there's
            // nothing to fold.
            let open = self.open_season.take();
            self.closing_season = open.filter(|_| theme::animations(cx.ctx));
            // Its episodes aren't shown any more, so their request goes with them.
            self.episodes = None;
            // A band that isn't drawn has nothing left to reveal.
            self.reveal_band = None;
        }
        cx.ctx.request_repaint();
        opened
    }

    /// Opens `season`'s episodes in the season line, without closing it if it's already open: the
    /// line always shows one season. They load as it opens, unless they're the page's own (a
    /// season's page already has them).
    fn open_season_episodes(&mut self, season: &BaseItemDto, cx: &mut PageCx) {
        if self.open_season.as_ref().is_some_and(|open| open.id == season.id) {
            return;
        }
        let own = matches!(&self.data, Load::Loaded(data) if data.item.kind == BaseItemKind::Season && season.id == data.item.id);
        self.open_season = Some(OpenSeason {
            id: season.id.clone(),
            name: season.name.clone(),
            episodes: match own {
                true => Load::Loaded(Vec::new()),
                false => Load::Loading,
            },
        });
        self.closing_season = None;
        match own {
            // Its own episodes came with the page: a sibling's request still on its way goes,
            // and its result with it.
            true => self.episodes = None,
            false => self.load_episodes(cx),
        }
        cx.ctx.request_repaint();
    }

    /// A show's page opens one season from the start: a season's page its own, a series' the one
    /// its next episode is in (or the first).
    fn open_season_for_page(&mut self, cx: &mut PageCx) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        match data.item.kind {
            BaseItemKind::Season => {
                // The page opens on its own season; a season picked from the line afterwards
                // is the reader's, and stays open rather than being reset here every frame.
                if self.open_season.is_some() {
                    return;
                }
                self.open_season = Some(OpenSeason {
                    id: data.item.id.clone(),
                    name: data.item.name.clone(),
                    episodes: Load::Loaded(Vec::new()),
                });
            }
            BaseItemKind::Series => {
                if self.open_season.is_some() || data.children.is_empty() {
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
                    self.open_season_episodes(&season, cx);
                }
            }
            _ => {}
        }
    }

    /// A series' season opened from the keyboard: its episodes are below the fold at the app's
    /// window sizes, so the page scrolls them into view.
    fn activate_season(&mut self, season: &BaseItemDto, cx: &mut PageCx) {
        self.open_season_episodes(season, cx);
        self.reveal_band = Some(BandReveal::Opening);
    }

    /// Fetches the open season's episodes, unless another season opens meanwhile (its request
    /// replaces this one, which cancels it).
    fn load_episodes(&mut self, cx: &mut PageCx) {
        let Some(open) = &self.open_season else {
            return;
        };
        let Load::Loaded(data) = &self.data else {
            return;
        };
        // A season's page leads with its series, so its seasons are fetched under the series'
        // id; a series' own page is the series.
        let series_id = match data.item.kind {
            BaseItemKind::Season => data
                .series
                .as_ref()
                .map(|series| series.id.clone())
                .or_else(|| data.item.series_id.clone())
                .unwrap_or_else(|| data.item.id.clone()),
            _ => data.item.id.clone(),
        };
        let client = cx.services.session.client.clone();
        let season_id = open.id.clone();
        let asked = season_id.clone();
        self.episodes = Some((
            season_id,
            Task::spawn(
                cx.ctx,
                async move { season_episodes(&client, &series_id, &asked).await },
            ),
        ));
    }

    /// The open season's episodes, once loaded.
    fn open_episodes(&self) -> &[BaseItemDto] {
        match self.episodes_state() {
            Episodes::Loaded(episodes) => episodes,
            _ => &[],
        }
    }

    /// The open season's episodes as the page draws them: a season page's own episodes are what
    /// it loaded for the season itself, a season opened on a series' page is fetched as it opens.
    fn episodes_state(&self) -> Episodes<'_> {
        let Load::Loaded(data) = &self.data else {
            return Episodes::Loading;
        };
        if data.item.kind == BaseItemKind::Season
            && self.open_season.as_ref().is_some_and(|open| open.id == data.item.id)
        {
            return Episodes::Loaded(&data.children);
        }
        match self.open_season.as_ref().map(|open| &open.episodes) {
            Some(Load::Loaded(episodes)) => Episodes::Loaded(episodes),
            Some(Load::Failed(message)) => Episodes::Failed(message),
            _ => Episodes::Loading,
        }
    }

    /// The actions the page's buttons row shows: a phone's Resume (or Play) and More, or
    /// Spotlight's hero (a collection's and a playlist's leave Watched and Favorite out).
    fn actions(&self, data: &ItemData) -> Vec<ItemAction> {
        match (self.compact_page, self.hero_page) {
            (true, _) => compact::row_actions(data, self.can_search_subtitles),
            (false, true) => hero_actions(&data.item, data.up_next.as_ref(), self.can_search_subtitles),
            (false, false) => item_actions(&data.item, data.up_next.as_ref(), self.can_search_subtitles),
        }
    }

    /// Where the page's sections sit in the layout it draws: Spotlight's leads with the cast and
    /// More like this, a phone's with the item's own shelves.
    fn slots(&self) -> Slots {
        Slots::of(self.hero_page)
    }

    /// The children's layout: a show page's season shelf (Spotlight's line, a phone's posters),
    /// a collection's cards, a season's episodes and a playlist's entries in the grids last
    /// shown.
    fn children_section(&self, data: &ItemData) -> Section {
        if series::heads(data.item.kind) {
            return Section::row(data.seasons().len());
        }
        match data.item.kind {
            // A collection's and a playlist's children count the pages not yet loaded: the
            // cursor walks their placeholders too, so a card's place doesn't shift as its
            // page lands.
            BaseItemKind::Series | BaseItemKind::BoxSet => Section::grid(data.children_total(), self.columns),
            BaseItemKind::Season => Section::grid(data.children.len(), self.episode_columns),
            BaseItemKind::Playlist => Section::grid(data.children_total(), 1),
            _ => Section::row(0),
        }
    }

    /// Moves or removes a playlist entry on screen (its highlight following it), ready to be
    /// sent to the server. `None` when there's nothing to do: not a playlist, an end of the
    /// list, or an entry the server didn't give an id.
    fn move_entry(&mut self, index: usize, action: EntryAction) -> Option<PlaylistEdit> {
        let Load::Loaded(data) = &mut self.data else {
            return None;
        };
        let children = Slots::of(self.hero_page).children;
        // A playlist's entries live in the paged slots: an edit moves (or removes) the slot,
        // keeping every other entry's place, so only the rows the edit touches move. An
        // unloaded placeholder has no entry id to send, so there's nothing to do with it.
        let paged = data.children_paged.as_mut()?;
        if data.item.kind != BaseItemKind::Playlist || index >= paged.total {
            return None;
        }
        let entry_id = paged.slots.get(index)?.as_ref()?.playlist_item_id.clone()?;
        let len = paged.total;
        let to = match action {
            EntryAction::Up if index > 0 => index - 1,
            EntryAction::Down if index + 1 < len => index + 1,
            EntryAction::Up | EntryAction::Down => return None,
            EntryAction::Remove => {
                paged.slots.remove(index);
                paged.total -= 1;
                // The cursor stays on the row that took this one's place.
                let len = paged.total;
                if self.cursor.is_selected(children, index) && len > 0 {
                    self.cursor.show_at(Position {
                        section: children,
                        index: index.min(len - 1),
                    });
                }
                return Some(PlaylistEdit::Remove { entry_id });
            }
        };
        let entry = paged.slots.remove(index);
        paged.slots.insert(to, entry);
        if self.cursor.is_selected(children, index) {
            self.cursor.show_at(Position {
                section: children,
                index: to,
            });
        }
        Some(PlaylistEdit::Move { entry_id, to })
    }

    /// Moves or removes a playlist entry: on screen right away, then on the server. The services
    /// queue it (they send them one at a time in order, whatever page is on top).
    fn edit_entry(&mut self, index: usize, action: EntryAction, cx: &mut PageCx) {
        let Some(edit) = self.move_entry(index, action) else {
            return;
        };
        cx.services.edit_playlist(self.item_id.clone(), edit);
    }

    /// What Alt+Up, Alt+Down and Delete do to a playlist's highlighted entry.
    fn entry_action(action: Action) -> Option<EntryAction> {
        match action {
            Action::MoveEntryUp => Some(EntryAction::Up),
            Action::MoveEntryDown => Some(EntryAction::Down),
            Action::RemoveEntry => Some(EntryAction::Remove),
            _ => None,
        }
    }

    /// The children rows' keys: W toggles the highlighted entry (or open season's episode)
    /// watched, and a playlist's entries also move and remove. Returns whether the page used the
    /// key.
    fn children_key(&mut self, action: Action, cx: &mut PageCx) -> bool {
        let Some(position) = self.cursor.selected() else {
            return false;
        };
        let slots = self.slots();
        if position.section == slots.episodes && action == Action::ToggleWatched {
            let Some(episode) = self.open_episodes().get(position.index) else {
                return false;
            };
            let (id, played) = (episode.id.clone(), is_played(episode));
            self.set_played(id, !played, cx);
            return true;
        }
        if position.section != slots.children {
            return false;
        }
        let Load::Loaded(data) = &self.data else {
            return false;
        };
        if action == Action::ToggleWatched {
            // A show's shelf marks the season it names watched; elsewhere the rows are episodes
            // or entries.
            let child = match series::heads(data.item.kind) {
                true => data.seasons().get(position.index),
                false => data.child_at(position.index),
            };
            let Some(child) = child else {
                return false;
            };
            let (id, played) = (child.id.clone(), is_played(child));
            self.set_played(id, !played, cx);
            return true;
        }
        if data.item.kind != BaseItemKind::Playlist {
            return false;
        }
        let Some(action) = Self::entry_action(action) else {
            return false;
        };
        self.edit_entry(position.index, action, cx);
        true
    }

    /// Takes back what this page showed ahead of the server for every mark it was refused since
    /// it last looked, then catches up with the log. The page may have been off screen when the
    /// server refused (under another page, behind the player, or with the window hidden), so the
    /// refusal waits for it here instead of being lost.
    fn take_back_refused_marks(&mut self, refused: &RefusedMarks, now: f64) {
        let refusals: Vec<(String, Mark)> = refused
            .after(self.marks_seen)
            .map(|entry| (entry.item_id.clone(), entry.mark))
            .collect();
        self.marks_seen = refused.sequence();
        // Newest first, so two quick toggles both refused unwind to where they started.
        for (item_id, mark) in refusals.into_iter().rev() {
            self.show_mark(&item_id, mark, true, now);
        }
    }

    /// Does what a button, a card or a menu entry asked for.
    fn run_action(&mut self, action: ItemAction, cx: &mut PageCx) {
        match action {
            ItemAction::More => {
                self.more_requested.get_or_insert(Opened::Pointer);
                return;
            }
            ItemAction::Resume(position) => {
                self.play(Some(position), cx);
                return;
            }
            ItemAction::PlayFromStart | ItemAction::Play => {
                self.play(None, cx);
                return;
            }
            _ => {}
        }
        let Load::Loaded(data) = &self.data else {
            return;
        };
        match action {
            ItemAction::TogglePlayed => {
                let (item_id, played) = (data.item.id.clone(), is_played(&data.item));
                self.set_played(item_id, !played, cx);
            }
            ItemAction::ToggleFavorite => {
                let (item_id, favorite) = (data.item.id.clone(), is_favorite(&data.item));
                self.mark(item_id, Mark::Favorite(!favorite), cx);
            }
            ItemAction::Download => {
                if let Some(offer) = cx.services.downloads.offer(&data.item) {
                    let item = data.item.clone();
                    // The version the page shows, so the file that arrives is the one whose size
                    // the row gave, rather than whatever the server negotiates by default.
                    let source = spotlight::selected_source(&data.item, self.version).map(|source| source.id.clone());
                    cx.services.download_source(offer, &item, source);
                }
            }
            ItemAction::PlayAll | ItemAction::Shuffle => {
                // A paged list still missing pages can't be played from what's loaded: fetch the
                // rest first and let the poll play it.
                if data.children_paged.as_ref().is_some_and(|paged| paged.missing_after(0)) {
                    let shuffle = matches!(action, ItemAction::Shuffle);
                    let client = cx.services.session.client.clone();
                    let kind = data.item.kind;
                    let id = data.item.id.clone();
                    self.play_request = Some((
                        PendingPlay::All { shuffle },
                        Task::spawn(cx.ctx, async move { all_children(&client, kind, &id, 0).await }),
                    ));
                    return;
                }
                let mut items: Vec<BaseItemDto> = data
                    .loaded_children()
                    .into_iter()
                    .filter(|child| is_playable(child))
                    .cloned()
                    .collect();
                if matches!(action, ItemAction::Shuffle) {
                    shuffle(&mut items);
                }
                if items.is_empty() {
                    cx.services.toast(Toast::info(tr!("item-nothing-to-play")));
                } else {
                    cx.services.play_all(items);
                }
            }
            // A trailer file plays here; a trailer on the web opens in the browser.
            ItemAction::Trailer => {
                if let Some(trailer) = data
                    .extras
                    .iter()
                    .find(|extra| extra.kind == BaseItemKind::Trailer)
                    .cloned()
                {
                    cx.services.play(&trailer, PlayOptions::default());
                } else if let Some(trailer) = data.item.remote_trailers.first() {
                    cx.ctx.open_url(egui::OpenUrl::new_tab(&trailer.url));
                }
            }
            ItemAction::AddToPlaylist => {
                self.add_to_playlist = Some(AddToPlaylist::new(cx, &data.item));
            }
            ItemAction::SearchSubtitles => {
                self.subtitle_search = Some(SubtitleSearch::new(cx, &data.item));
            }
            ItemAction::SyncSubtitles => {
                self.subtitle_sync = Some(SubtitleSync::new(cx, &data.item, None));
            }
            ItemAction::EditPlaylist => {
                self.edit_playlist = Some(EditPlaylist::new(cx, &data.item));
            }
            ItemAction::DeletePlaylist => {
                self.delete_playlist = Some(DeletePlaylist::new(&data.item));
            }
            ItemAction::MediaInfo => {
                if let Some(source) = spotlight::selected_source(&data.item, self.version) {
                    self.media_info = Some(media_info::MediaInfo::new(&data.item.name, source));
                }
            }
            // Handled above.
            ItemAction::More | ItemAction::Resume(_) | ItemAction::PlayFromStart | ItemAction::Play => {}
        }
    }

    /// The More menu while it's open: the item's less frequent actions. Returns the one picked,
    /// for the caller to carry out once the menu is closed.
    fn more_menu(&mut self, response: &Response, id: Id, cx: &mut PageCx) -> Option<ItemAction> {
        let Load::Loaded(data) = &self.data else {
            return None;
        };
        let actions = more_actions(&data.item, self.can_search_subtitles, self.hero_page);
        let download = header::download_look(&cx.services.downloads, &data.item);
        let entries: Vec<Entry> = actions
            .iter()
            .map(|&action| more_entry(action, &data.item, &download))
            .collect();
        let shown = PopupMenu::new(id)
            .title(&data.item.name)
            .align(RectAlign::BOTTOM_END)
            .width(MENU_W)
            .show(response, &entries);
        if shown.search {
            cx.nav.push(NavRequest::OpenSearch);
        }
        shown.chosen.map(|index| actions[index])
    }

    /// The version picker's menu while it's open: an item's versions, the chosen one checked.
    /// The keyboard can walk it once it's open; on the cursor, the picker changes the choice
    /// without it (Left and Right step, Enter cycles).
    fn versions_menu(&mut self, response: &Response, id: Id, cx: &mut PageCx) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let sources = &data.item.media_sources;
        let current = self.version.min(sources.len().saturating_sub(1));
        let entries: Vec<Entry> = sources
            .iter()
            .enumerate()
            .map(|(index, source)| Entry::new(version_label(source, index)).checked(index == current))
            .collect();
        let shown = PopupMenu::new(id)
            .title(&tr!("item-version"))
            .width(PICKER_W)
            .show(response, &entries);
        if shown.search {
            cx.nav.push(NavRequest::OpenSearch);
        }
        if let Some(index) = shown.chosen {
            self.version = index;
            cx.ctx.request_repaint();
        }
    }

    fn show_content(&mut self, ui: &mut egui::Ui, cx: &mut PageCx) {
        let more_id = more_menu_id(ui);
        let versions_id = versions_menu_id(ui);
        let compact = crate::layout::compact(ui.ctx());
        self.compact_page = compact;
        let kind = match &self.data {
            Load::Loaded(data) => data.item.kind,
            _ => return,
        };
        // Spotlight heads every item's page with the hero, at the page's 40-point margin; a
        // phone has its own layout for them. A show's page (a series' or a season's) has its own
        // layout over the same hero.
        let hero_page = !compact;
        self.hero_page = hero_page;
        let slots = Slots::of(hero_page);
        // A show's page (a series' or a season's) opens one season from the start, and the page
        // always shows the open season's episodes.
        let show_page = series::heads(kind);
        if show_page {
            self.open_season_for_page(cx);
        }
        let Load::Loaded(data) = &self.data else {
            return;
        };
        // The seasons' (or a collection's posters') column count comes from the page's width,
        // which the padded content area has; the keys then use the layout the page last showed.
        let padding = match hero_page {
            true => SPOTLIGHT_PADDING,
            false => crate::layout::side(ui.ctx()),
        };
        let width = (ui.available_width() - 2. * padding).max(1.);
        let columns = children::grid_columns(data.item.kind, width, compact);
        self.columns = columns;
        let episode_columns = match show_page {
            true => episode_card::columns(width),
            false => media_row::episode_columns(width),
        };
        self.episode_columns = episode_columns;
        let actions = self.actions(data);
        let version = self.version;
        let open = self.open_season.as_ref().map(|season| season.id.clone());
        let season = self.open_season.as_ref();
        let episodes = if data.item.kind == BaseItemKind::Season && season.is_some_and(|open| open.id == data.item.id) {
            Episodes::Loaded(&data.children)
        } else {
            match season.map(|open| &open.episodes) {
                Some(Load::Loaded(episodes)) => Episodes::Loaded(episodes),
                Some(Load::Failed(message)) => Episodes::Failed(message),
                _ => Episodes::Loading,
            }
        };
        // A playlist's rows are the only children one per line; a show's seasons are one row
        // whether they're a line (a desktop) or a phone's shelf.
        let children_columns = match (show_page, data.item.kind) {
            (true, _) => data.seasons().len().max(1),
            (false, BaseItemKind::Series | BaseItemKind::BoxSet) => columns,
            (false, BaseItemKind::Season) => episode_columns,
            _ => 1,
        };
        let moved = self.cursor.take_reveal();
        let selected = self.cursor.selected();
        let images = &mut cx.services.images;
        let downloads = &cx.services.downloads;
        let download = header::download_look(downloads, &data.item);
        let cursor = &mut self.cursor;
        let fills = &self.fills;
        let overview_open = self.overview_open;
        let mut asked = Asked::default();
        // The page's own scroll target, set once every shelf is drawn: the next scroll area to
        // finish takes a target, and a shelf's row shouldn't be it.
        let mut target = None;
        // The closing band has folded away.
        let mut folded = false;
        // A refresh that failed left the whole page as it was: say that, rather than that
        // parts of it are missing. A later children page that failed gets the parts notice.
        let notice = match (&self.refresh_failed, &self.children_error) {
            (Some(message), _) => Some(tr!("page-refresh-failed", message = message.clone())),
            (None, Some(message)) => Some(tr!("item-subload-failed", message = message.clone())),
            (None, None) => None,
        };
        let mut notice_retry = false;

        // A fling, from a shelf or the page, goes on here (`smooth_scroll::Coast`).
        let area = crate::smooth_scroll::page(ui, egui::ScrollArea::vertical(), |ui| {
            // The hero is the page's top, edge to edge; everything under it keeps the margin.
            let hero = if compact {
                compact::header(
                    ui,
                    data,
                    selected,
                    version,
                    self.can_search_subtitles,
                    images,
                    &mut asked,
                )
            } else if show_page {
                series::hero(ui, data, &actions, selected, fills, &download, images, &mut asked)
            } else {
                spotlight::top(
                    ui, data, &actions, selected, fills, &download, version, images, &mut asked,
                )
            };
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: padding as i8,
                    right: padding as i8,
                    top: 0,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    let header = hero;
                    let mut pickers = None;
                    let mut chapters_row = None;
                    let mut show_body = None;
                    let mut children_title = None;
                    let mut children_row = None;
                    let mut band = None;
                    let mut band_settled = true;
                    let mut people_row = None;
                    let mut extras_row = None;
                    let mut similar_row = None;
                    if let Some(message) = notice.as_deref() {
                        ui.add_space(SECTION_GAP);
                        notice_retry = notice_row(ui, message);
                    }
                    if compact {
                        compact::summary(ui, data, overview_open, &mut asked);
                    }
                    if show_page && !compact {
                        show_body = Some(series::body(
                            ui, data, season, episodes, moved, slots, cursor, images, downloads, &mut asked,
                        ));
                    } else if show_page {
                        show_body = Some(compact::show_body(
                            ui, data, season, episodes, moved, slots, cursor, images, downloads, &mut asked,
                        ));
                    } else if !compact && data.item.media_sources.len() > 1 {
                        ui.add_space(SECTION_GAP);
                        pickers = Some(header::pickers_row(ui, data, selected, version, hero_page, &mut asked));
                    }
                    // The shelves in the layout's order: Spotlight leads with the item's own cards
                    // where it has any (a collection's films under its hero), then the chapters,
                    // the cast and More like this, keeping the extras for last; a phone has the
                    // chapters and the cards first too, and also keeps the extras last.
                    let order: &[Shelf] = match hero_page {
                        true => &[
                            Shelf::Children,
                            Shelf::Chapters,
                            Shelf::People,
                            Shelf::Similar,
                            Shelf::Extras,
                        ],
                        false => &[
                            Shelf::Chapters,
                            Shelf::Children,
                            Shelf::People,
                            Shelf::Similar,
                            Shelf::Extras,
                        ],
                    };
                    for shelf in order {
                        match shelf {
                            Shelf::Chapters => {
                                if !show_page && !chapters(&data.item).is_empty() {
                                    ui.add_space(SECTION_GAP);
                                    chapters_row = Some(shelves::chapters_shelf(
                                        ui,
                                        data,
                                        slots.chapters,
                                        moved,
                                        cursor,
                                        images,
                                        &mut asked,
                                    ));
                                }
                            }
                            Shelf::Children => {
                                if show_page {
                                    continue;
                                }
                                if let Some(title) = children::children_heading(data) {
                                    // Spotlight's hero already says what the page is (COLLECTION,
                                    // PLAYLIST): its films and entries follow it without a second heading.
                                    if !hero_page {
                                        ui.add_space(SECTION_GAP);
                                        children_title = Some(children::heading(ui, &title));
                                        ui.add_space(children::HEADING_GAP);
                                    }
                                    children_row = match data.item.kind {
                                        BaseItemKind::Series => children::seasons(
                                            ui,
                                            data,
                                            columns,
                                            open.as_deref(),
                                            slots.children,
                                            cursor,
                                            images,
                                            downloads,
                                            &mut asked,
                                        ),
                                        BaseItemKind::BoxSet => children::posters(
                                            ui,
                                            data,
                                            columns,
                                            slots.children,
                                            cursor,
                                            images,
                                            downloads,
                                            &mut asked,
                                        ),
                                        BaseItemKind::Playlist => {
                                            children::playlist_rows(
                                                ui,
                                                data,
                                                slots.children,
                                                cursor,
                                                images,
                                                downloads,
                                                &mut asked,
                                            )
                                            .selected
                                        }
                                        _ => {
                                            let rows = children::rows(
                                                ui,
                                                &data.children,
                                                slots.children,
                                                false,
                                                episode_columns,
                                                None,
                                                cursor,
                                                images,
                                                downloads,
                                                &mut asked,
                                            );
                                            rows.selected
                                        }
                                    };
                                }
                                if let Some((season, open)) = match (&self.open_season, &self.closing_season) {
                                    (Some(open), _) => Some((open, true)),
                                    (None, Some(closing)) => Some((closing, false)),
                                    (None, None) => None,
                                } {
                                    // The episodes unfold under the seasons, and fold away when it
                                    // closes. The gap above is the band's, so it goes with it.
                                    let unfolded = motion::unfold(ui, "season-band", open, |ui| {
                                        ui.add_space(SECTION_GAP);
                                        if open {
                                            children::episodes_band(
                                                ui,
                                                season,
                                                episode_columns,
                                                slots.episodes,
                                                cursor,
                                                images,
                                                downloads,
                                                &mut asked,
                                            )
                                        } else {
                                            // A closing band is only drawn: it has no cursor and
                                            // takes no clicks.
                                            let mut cursor = Cursor::default();
                                            let mut asked = Asked::default();
                                            children::episodes_band(
                                                ui,
                                                season,
                                                episode_columns,
                                                slots.episodes,
                                                &mut cursor,
                                                images,
                                                downloads,
                                                &mut asked,
                                            )
                                        }
                                    });
                                    band_settled = unfolded.settled;
                                    if open {
                                        band = Some(unfolded.inner);
                                    } else if unfolded.settled {
                                        folded = true;
                                    }
                                }
                            }
                            Shelf::People => {
                                if !data.item.people.is_empty() {
                                    ui.add_space(SECTION_GAP);
                                    people_row = Some(shelves::people_shelf(
                                        ui,
                                        data,
                                        slots.people,
                                        moved,
                                        cursor,
                                        images,
                                        &mut asked,
                                    ));
                                }
                            }
                            Shelf::Similar => {
                                if !data.similar.is_empty() {
                                    ui.add_space(SECTION_GAP);
                                    similar_row = Some(shelves::similar_shelf(
                                        ui,
                                        data,
                                        slots.similar,
                                        moved,
                                        cursor,
                                        images,
                                        downloads,
                                        &mut asked,
                                    ));
                                }
                            }
                            Shelf::Extras => {
                                if !data.extras.is_empty() {
                                    ui.add_space(SECTION_GAP);
                                    extras_row = Some(shelves::extras_shelf(
                                        ui,
                                        data,
                                        slots.extras,
                                        moved,
                                        cursor,
                                        images,
                                        &mut asked,
                                    ));
                                }
                            }
                        }
                    }
                    ui.add_space(BOTTOM_PADDING + crate::layout::page_end(ui.ctx()));

                    if moved {
                        // A key moved the cursor: its card comes into view, and a band that
                        // was still waiting for its reveal has been left behind.
                        self.reveal_band = None;
                        target = match selected {
                            Some(position) if position.section == ACTIONS => Some((header, Some(Align::TOP))),
                            Some(position) if position.section == PICKERS => pickers.map(|rect| (rect, None)),
                            Some(position) if position.section == slots.chapters => {
                                chapters_row.map(|rect| (rect, None))
                            }
                            // The season line is one row: the cursor's poster scrolls into view
                            // inside it (`season_line`), and the line into the page's.
                            Some(position) if position.section == slots.children => {
                                if show_page {
                                    Some((show_body.as_ref().map_or(Rect::NOTHING, |body| body.seasons), None))
                                } else {
                                    children_row.map(|row| {
                                        let first_row = position.index / children_columns.max(1) == 0;
                                        let rect = match children_title {
                                            Some(title) if first_row => title.union(row),
                                            _ => row,
                                        };
                                        (rect, None)
                                    })
                                }
                            }
                            // The first row of episodes comes with the season's name above it and
                            // the section's gap; the others alone, scrolled as little as shows them.
                            Some(position) if position.section == slots.episodes => match &show_body {
                                Some(body) => Some(match body.selected {
                                    Some(card) => (card, None),
                                    None => (body.episodes, None),
                                }),
                                None => band.as_ref().and_then(|band| {
                                    let rect = match position.index < episode_columns {
                                        true => with_gap_above(band.top, SECTION_GAP),
                                        false => band.selected?,
                                    };
                                    Some((rect, None))
                                }),
                            },
                            Some(position) if position.section == slots.people => people_row.map(|rect| (rect, None)),
                            Some(position) if position.section == slots.extras => extras_row.map(|rect| (rect, None)),
                            Some(position) if position.section == slots.similar => similar_row.map(|rect| (rect, None)),
                            _ => None,
                        };
                    } else if self.reveal_band.is_some()
                        && show_page
                        && let Some(body) = &show_body
                    {
                        // Enter opened a season: the grid's top comes into view, as it starts
                        // below the fold at the app's window sizes.
                        target = Some((body.episodes, Some(Align::TOP)));
                        self.reveal_band = None;
                    } else if let Some(reveal) = self.reveal_band
                        && let Some(band) = &band
                        && reveal != BandReveal::Waiting
                    {
                        // Enter opened a season: the least scroll that shows its row with the
                        // season's name and first episode, once as it opens and once more when
                        // its episodes arrive (a row is taller than the mascot's line).
                        // Asked for again each pass while the band unfolds, since the page under
                        // it isn't long enough yet for the scroll to get there.
                        target = Some((band_reveal(children_row, band.top, ui.clip_rect().height()), None));
                        // The loaded band gets a reveal of its own when its episodes arrive.
                        // Episodes that arrived while it unfolded were part of this reveal.
                        let loading = self
                            .open_season
                            .as_ref()
                            .is_some_and(|open| matches!(open.episodes, Load::Loading));
                        if band_settled {
                            self.reveal_band = if reveal == BandReveal::Opening && loading {
                                Some(BandReveal::Waiting)
                            } else {
                                None
                            };
                        }
                    }
                    if let Some((rect, align)) = target {
                        crate::layout::reveal(ui, rect, align);
                    }
                });
        });
        match hero_page {
            // The hero runs to the window's top: nothing above the content to separate from.
            true => backdrop::note_scroll(ui, &area),
            false => backdrop::scroll_edge(ui, &area),
        }
        if folded {
            self.closing_season = None;
        }

        // Whether More's menu was open before it draws: a click on More is a click outside the
        // menu, which closes it as it draws, and that click mustn't then open it again.
        let more_was_open = PopupMenu::is_open(cx.ctx, more_id);
        // More's sheet, over the page: it is drawn before the page's marks so its row's action
        // can run with the item's data still at hand.
        if let Some(response) = &asked.more {
            if let Some(opened) = self.more_requested.take() {
                PopupMenu::open(cx.ctx, more_id, opened);
            }
            if compact {
                if let Some(choice) =
                    compact::more_sheet(cx.ctx, more_id, data, version, &download, self.can_search_subtitles)
                {
                    PopupMenu::close(cx.ctx, more_id);
                    match choice {
                        compact::SheetChoice::Action(action) => self.run_action(action, cx),
                        compact::SheetChoice::Version(index) => self.version = index,
                    }
                }
            } else if let Some(action) = self.more_menu(response, more_id, cx) {
                self.run_action(action, cx);
            }
        } else {
            PopupMenu::close(cx.ctx, more_id);
            self.more_requested = None;
        }

        // The rows on screen ask for their pages, and a failed one's Retry asks for it again.
        let visible_children = std::mem::take(&mut asked.children_pages);
        self.note_children_visible(visible_children, cx);
        if notice_retry {
            let refresh = self.refresh_failed.take().is_some();
            let failed: Vec<usize> = self.children_failed.drain().collect();
            self.children_error = None;
            for page in failed {
                self.children_pages_requested.remove(&page);
                self.request_children_page(page, cx);
            }
            if refresh {
                self.loaded_at = None;
                cx.ctx.request_repaint();
            }
        }

        if let Some(action) = asked.action {
            // A second click on More closes its menu, as its trigger does.
            if action == ItemAction::More && more_was_open {
                PopupMenu::close(cx.ctx, more_id);
            } else {
                self.run_action(action, cx);
            }
        }
        if let Some((action, item)) = asked.menu
            && let Some(MenuAction::AddToPlaylist) = cx.services.carry_out(action, &item)
        {
            self.add_to_playlist = Some(AddToPlaylist::new(cx, &item));
        }
        if let Some(play) = asked.play_from_here {
            match play {
                PlayFromHere::Entries(items) => cx.services.play_from_here(items),
                PlayFromHere::Rest { from } => {
                    let client = cx.services.session.client.clone();
                    let id = self.item_id.clone();
                    self.play_request = Some((
                        PendingPlay::FromHere,
                        Task::spawn(cx.ctx, async move {
                            all_children(&client, BaseItemKind::Playlist, &id, from).await
                        }),
                    ));
                }
            }
        }
        if let Some(route) = asked.hovered {
            cx.services.prefetch.hover(route);
        }
        if let Some(route) = asked.open {
            cx.nav.push(NavRequest::Push(route));
        }
        if let Some(season) = asked.season {
            if show_page {
                // The season line always shows one season: a click opens that one in place, and
                // clicking the open one leaves it open.
                self.open_season_episodes(&season, cx);
            } else {
                // A click leaves the band where it opens: only the keyboard's Enter scrolls to
                // it, and a click that moved the page under the pointer would surprise.
                let is_open = self.open_season.as_ref().is_some_and(|open| open.id == season.id);
                if !is_open {
                    self.toggle_season(&season, cx);
                }
            }
        }
        if asked.toggle_overview {
            self.overview_open = !self.overview_open;
        }
        if let Some((index, action)) = asked.entry {
            self.edit_entry(index, action, cx);
        }
        if let Some((item_id, played)) = asked.played {
            self.set_played(item_id, played, cx);
        }
        if let Some(start) = asked.play_from {
            self.play(Some(start), cx);
        }
        if let Some(extra) = asked.extra {
            cx.services.play(&extra, PlayOptions::default());
        }
        if let Some(episode) = asked.play_episode {
            let options = PlayOptions {
                start: resume_point(&episode),
                ..Default::default()
            };
            cx.services.play(&episode, options);
        }
        if let Some(response) = &asked.version_picker {
            if response.clicked() {
                PopupMenu::toggle(cx.ctx, versions_id, Opened::Pointer);
            }
            self.versions_menu(response, versions_id, cx);
        } else {
            PopupMenu::close(cx.ctx, versions_id);
        }
    }
}

/// What the page's drawing asked for this frame, carried out once the page is drawn.
#[derive(Default)]
struct Asked {
    /// A button of the actions row was clicked.
    action: Option<ItemAction>,
    /// A chapter was chosen: play from its start.
    play_from: Option<Ticks>,
    /// An extra was chosen: play it from the start.
    extra: Option<BaseItemDto>,
    /// A phone's episode shelf play disc was pressed: play that episode.
    play_episode: Option<BaseItemDto>,
    /// A card opens a page.
    open: Option<Route>,
    /// Where the card under the pointer leads ([`prefetch::Prefetch`]).
    hovered: Option<Route>,
    /// A card's context menu was used.
    menu: Option<(MenuAction, BaseItemDto)>,
    /// *Play from here* on a row: it and the rows after it, to play in order.
    play_from_here: Option<PlayFromHere>,
    /// The pages of a paged children list whose rows were drawn on screen this frame.
    children_pages: HashSet<usize>,
    /// A season card was clicked: its episodes open under the seasons, or close.
    season: Option<BaseItemDto>,
    /// A playlist entry's buttons were used: move or remove the entry at the index.
    entry: Option<(usize, EntryAction)>,
    /// An entry's Watched toggle was pressed: the item and the state to show.
    played: Option<(String, bool)>,
    /// The More button's response, which its menu hangs from.
    more: Option<Response>,
    /// The version picker's response, which its menu hangs from.
    version_picker: Option<Response>,
    /// A phone's *More* (or *Less*) under the synopsis was tapped.
    toggle_overview: bool,
}

impl Asked {
    /// A row of paged children covering `start..end` is on screen: remember its pages, so the
    /// page can fetch the ones still missing.
    fn see_children_rows(&mut self, start: usize, end: usize) {
        if start >= end {
            return;
        }
        let per_page = CHILDREN_PAGE as usize;
        for page in start / per_page..=(end - 1) / per_page {
            self.children_pages.insert(page);
        }
    }
}

/// The page's notice row: what the last load or children page couldn't fetch, with a *Retry*
/// that asks again. Returns whether Retry was pressed.
fn notice_row(ui: &mut Ui, message: &str) -> bool {
    let mut retry = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.;
        let button_w = 96.;
        let gap = 12.;
        let notice_w = (ui.available_width() - button_w - gap).max(0.);
        ui.allocate_ui_with_layout(
            egui::vec2(notice_w, 0.),
            egui::Layout::top_down(egui::Align::Min),
            |ui| surface::notice(ui, surface::Kind::Danger, message),
        );
        if button::quiet(
            ui,
            &tr!("widget-retry"),
            button_w,
            button::State::Ready,
            button::Focus::Skip,
        )
        .clicked()
        {
            retry = true;
        }
    });
    ui.add_space(12.);
    retry
}

/// A More menu row. Deleting a playlist can't be taken back, so it's set apart and in red.
fn more_entry(action: ItemAction, item: &BaseItemDto, download: &DownloadLook) -> Entry<'static> {
    match action {
        // A show's hero leaves these two to its menu; the download says where it stands.
        ItemAction::PlayFromStart => Entry::new(tr!("item-from-start")).icon(ICON_REPLAY),
        ItemAction::Download => Entry::new(download.tooltip.clone()).icon(download.icon),
        // A collection's or a playlist's hero has no Watched or Favorite toggle of its own.
        ItemAction::TogglePlayed => Entry::new(tr!("item-watched"))
            .icon(if is_played(item) {
                ICON_CHECK_CIRCLE
            } else {
                ICON_CHECK.outlined()
            })
            .toggled(is_played(item)),
        ItemAction::ToggleFavorite => Entry::new(tr!("item-favorite"))
            .icon(if is_favorite(item) {
                ICON_FAVORITE
            } else {
                ICON_FAVORITE.outlined()
            })
            .toggled(is_favorite(item)),
        ItemAction::AddToPlaylist => Entry::new(tr!("item-add-to-playlist")).icon(ICON_PLAYLIST_ADD),
        ItemAction::SearchSubtitles => Entry::new(tr!("item-search-subtitles")).icon(ICON_SUBTITLES),
        ItemAction::SyncSubtitles => Entry::new(tr!("subtitle-sync-entry")).icon(ICON_SYNC),
        ItemAction::MediaInfo => Entry::new(tr!("item-media-info")).icon(ICON_INFO),
        ItemAction::EditPlaylist => Entry::new(tr!("item-edit")).icon(ICON_EDIT),
        _ => Entry::new(tr!("item-delete-playlist"))
            .icon(ICON_DELETE)
            .danger()
            .separated(),
    }
}

/// A popup's id, scoped to the page: the shell gives every page its own id scope, so stacked
/// item pages don't share a menu.
fn more_menu_id(ui: &Ui) -> Id {
    ui.make_persistent_id("item_more_menu")
}

fn versions_menu_id(ui: &Ui) -> Id {
    ui.make_persistent_id("item_versions")
}

impl Page for ItemPage {
    fn title(&self) -> String {
        self.name.clone()
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn on_key(&mut self, action: Action, cx: &mut PageCx) -> bool {
        // The children rows' own keys come before the cursor's: W is a letter, not a move.
        if self.children_key(action, cx) {
            return true;
        }
        browse::on_key(self, action, cx)
    }

    fn hide_cursor(&mut self) {
        self.cursor.hide();
    }

    fn show(&mut self, ui: &mut egui::Ui, cx: &mut PageCx) {
        let now = ui.input(|input| input.time);
        self.can_search_subtitles = cx.services.session.user.can_manage_subtitles();
        if self.loaded_at != Some(cx.services.user_data) {
            self.reload(cx);
        }
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            // An edit in flight would be overwritten by what the server had before it: the
            // playlist shows its edits until the last one bumps `user_data`.
            if !cx.services.playlist_edits_pending(&self.item_id) {
                match result {
                    Ok(data) => {
                        // Marked watched or favorite (here or elsewhere) since it last loaded.
                        if let Load::Loaded(old) = &self.data {
                            self.fills.update(
                                (is_played(&old.item), is_favorite(&old.item)),
                                (is_played(&data.item), is_favorite(&data.item)),
                                now,
                            );
                        }
                        if !data.item.name.is_empty() {
                            self.name = data.item.name.clone();
                        }
                        self.refresh_failed = None;
                        // Its episodes' watched state and progress may have changed too; a
                        // season page's own episodes came with the page.
                        let reload_episodes = self
                            .open_season
                            .as_ref()
                            .is_some_and(|open| !(data.item.kind == BaseItemKind::Season && open.id == data.item.id));
                        self.data = Load::Loaded(data);
                        if reload_episodes {
                            self.load_episodes(cx);
                        }
                        // The new data's children start over; pages still in flight are
                        // dropped by the generation check below.
                        self.children_generation += 1;
                        self.children_requests.clear();
                        self.children_pages_requested.clear();
                        self.children_failed.clear();
                        self.children_error = None;
                        self.children_visible.clear();
                    }
                    Err(_) if self.prefetched => self.reload(cx),
                    Err(err) => {
                        let message = cx.services.handle_error(&err);
                        if matches!(self.data, Load::Loaded(_)) {
                            // The refresh didn't land: keep the item on screen (it was good a
                            // moment ago) and say so in the page's notice, whose Retry asks
                            // again. Only a page with nothing loaded shows the error state.
                            self.refresh_failed = Some(message);
                        } else {
                            self.data = Load::Failed(message);
                        }
                    }
                }
            }
        }
        // A paged children list's pages: fill the ones that came into their slots, and hold a
        // failed one back for the next frame's visible rows to retry.
        {
            let mut arrived: Vec<(usize, Vec<BaseItemDto>)> = Vec::new();
            let mut failed: Vec<usize> = Vec::new();
            let mut still_pending = Vec::new();
            for mut task in std::mem::take(&mut self.children_requests) {
                match task.poll() {
                    Some((generation, page, Ok(items))) => {
                        if generation == self.children_generation {
                            arrived.push((page, items));
                        }
                    }
                    Some((generation, page, Err(err))) => {
                        if generation == self.children_generation {
                            let message = cx.services.handle_error(&err);
                            tracing::warn!("couldn't load the item's children page {page}: {message}");
                            self.children_error = Some(message);
                            failed.push(page);
                        }
                    }
                    None => still_pending.push(task),
                }
            }
            self.children_requests = still_pending;
            let had_arrived = !arrived.is_empty();
            let had_failed = !failed.is_empty();
            if had_arrived || had_failed {
                for (page, items) in arrived {
                    self.children_failed.remove(&page);
                    if let Load::Loaded(data) = &mut self.data
                        && let Some(paged) = data.children_paged.as_mut()
                    {
                        let start = page * CHILDREN_PAGE as usize;
                        for (offset, item) in items.into_iter().enumerate() {
                            // A shorter page than its range means the list shrank; the
                            // slots past it stay empty and the total still counts them,
                            // so the cursor doesn't walk into a wall.
                            if let Some(slot) = paged.slots.get_mut(start + offset) {
                                *slot = Some(item);
                            }
                        }
                    }
                }
                for page in failed {
                    self.children_failed.insert(page);
                    // A failed page's rows are still on screen; drop it from `requested`
                    // so the retry after they leave and come back can ask again.
                    self.children_pages_requested.remove(&page);
                }
                if had_arrived && !had_failed && self.children_failed.is_empty() {
                    self.children_error = None;
                }
            }
        }
        // A play that waited for its pages.
        if let Some((pending, result)) = self
            .play_request
            .as_mut()
            .and_then(|(pending, task)| task.poll().map(|result| (*pending, result)))
        {
            self.play_request = None;
            match result {
                Ok(items) => {
                    let mut items: Vec<BaseItemDto> = items.into_iter().filter(is_playable).collect();
                    if pending == (PendingPlay::All { shuffle: true }) {
                        shuffle(&mut items);
                    }
                    if items.is_empty() {
                        cx.services.toast(Toast::info(tr!("item-nothing-to-play")));
                    } else {
                        match pending {
                            PendingPlay::All { .. } => cx.services.play_all(items),
                            PendingPlay::FromHere => cx.services.play_from_here(items),
                        }
                    }
                }
                Err(err) => {
                    let message = cx.services.handle_error(&err);
                    cx.services.toast(Toast::info(message));
                }
            }
        }
        // A season's episodes that arrive after another season opened (or after the page's own
        // came back) are dropped with the request that was replaced.
        let answered = self
            .episodes
            .as_mut()
            .and_then(|(season, task)| task.poll().map(|result| (season.clone(), result)));
        if let Some((season, result)) = answered {
            self.episodes = None;
            if let Some(open) = &mut self.open_season
                && open.id == season
            {
                open.episodes = match result {
                    Ok(episodes) => Load::Loaded(episodes),
                    Err(err) => Load::Failed(cx.services.handle_error(&err)),
                };
                // The band's height is final now, so the reveal that waited for the episodes can
                // scroll it into view with its season's row.
                if self.reveal_band == Some(BandReveal::Waiting) {
                    self.reveal_band = Some(BandReveal::Loaded);
                }
            }
        }
        // Marks the server refused: take back what the page showed ahead of it, however long
        // ago the refusal came.
        self.take_back_refused_marks(&cx.services.refused_marks, now);
        browse::hide_on_click(&mut self.cursor, ui);

        match &self.data {
            Load::Loading => state::spinner(ui),
            Load::Failed(message) => {
                let retry = state::error(ui, message.clone());
                if retry {
                    self.data = Load::Loading;
                    self.refresh_failed = None;
                    self.loaded_at = None;
                }
            }
            Load::Loaded(_) => {}
        }
        if matches!(self.data, Load::Loaded(_)) {
            self.show_content(ui, cx);
        } else {
            // Nothing to hang the menus from while the page loads or failed.
            PopupMenu::close(cx.ctx, more_menu_id(ui));
            PopupMenu::close(cx.ctx, versions_menu_id(ui));
            self.more_requested = None;
        }

        if let Some(dialog) = &mut self.add_to_playlist
            && !dialog.show(cx)
        {
            self.add_to_playlist = None;
        }
        if let Some(dialog) = &mut self.subtitle_search {
            match dialog.show(cx) {
                Finished::Open => {}
                Finished::Closed => self.subtitle_search = None,
                // The page loads again with the new stream in its tracks.
                Finished::Added(_) => {
                    self.subtitle_search = None;
                    cx.services.user_data += 1;
                }
            }
        }
        if let Some(dialog) = &mut self.subtitle_sync {
            match dialog.show(cx) {
                subtitle_sync::Finished::Open => {}
                subtitle_sync::Finished::Closed => self.subtitle_sync = None,
                subtitle_sync::Finished::Unchanged => {
                    self.subtitle_sync = None;
                    cx.services.toast(Toast::info(tr!("subtitle-sync-unchanged")));
                }
                subtitle_sync::Finished::Synced { sources, output_path } => {
                    self.subtitle_sync = None;
                    let mut on_selected = false;
                    if let Load::Loaded(data) = &mut self.data {
                        let selected_id = data
                            .item
                            .media_sources
                            .get(self.version)
                            .map(|source| source.id.clone());
                        data.item.media_sources = sources;
                        if let Some(id) = selected_id
                            && let Some(index) = data.item.media_sources.iter().position(|source| source.id == id)
                        {
                            self.version = index;
                        }
                        on_selected = data
                            .item
                            .media_sources
                            .get(self.version)
                            .is_some_and(|source| tracks::external_subtitle(source, &output_path).is_some());
                    }
                    // The path stays for the version picker: another version may hold the
                    // corrected file, and playing it there selects it. With automatic selection
                    // off, the refreshed list shows the track for the viewer to pick instead.
                    self.synced_subtitle = Config::load().subtitle_sync_auto_select().then_some(output_path);
                    cx.services.user_data += 1;
                    let toast = if on_selected {
                        Toast::success(tr!("subtitle-sync-added"))
                    } else {
                        Toast::info(tr!("subtitle-sync-other-version"))
                    };
                    cx.services.toast(toast);
                }
            }
        }
        if let Some(dialog) = &mut self.edit_playlist
            && !dialog.show(cx)
        {
            self.edit_playlist = None;
        }
        if let Some(dialog) = &mut self.delete_playlist
            && !dialog.show(cx)
        {
            self.delete_playlist = None;
        }
        if let Some(dialog) = &mut self.media_info
            && !dialog.show(cx)
        {
            self.media_info = None;
        }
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
        let Load::Loaded(data) = &self.data else {
            return Vec::new();
        };
        let slots = self.slots();
        let episodes = self.open_episodes().len();
        let mut sections = vec![
            (ACTIONS, Section::row(self.actions(data).len())),
            (
                PICKERS,
                Section::grid(usize::from(!self.compact_page && data.item.media_sources.len() > 1), 1),
            ),
            (slots.chapters, Section::row(chapters(&data.item).len())),
            (slots.children, self.children_section(data)),
            (
                slots.episodes,
                match self.compact_page {
                    true => Section::row(episodes),
                    false => Section::grid(episodes, self.episode_columns),
                },
            ),
            (slots.people, Section::row(data.item.people.len())),
            (slots.extras, Section::row(data.extras.len())),
            (slots.similar, Section::row(data.similar.len())),
        ];
        sections.sort_by_key(|(slot, _)| *slot);
        sections.into_iter().map(|(_, section)| section).collect()
    }

    fn activate(&mut self, position: Position, cx: &mut PageCx) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let slots = self.slots();
        match position.section {
            ACTIONS => {
                let actions = self.actions(data);
                if let Some(&action) = actions.get(position.index) {
                    // Opened from the keyboard, the menu highlights its first entry.
                    if action == ItemAction::More {
                        self.more_requested = Some(Opened::Keyboard);
                    }
                    self.run_action(action, cx);
                }
            }
            PICKERS => {
                let count = data.item.media_sources.len();
                if count > 1 {
                    self.version = (self.version + 1) % count;
                }
            }
            section if section == slots.chapters => {
                if let Some(chapter) = chapters(&data.item).get(position.index) {
                    let start = chapter.start_position_ticks;
                    self.play(Some(start), cx);
                }
            }
            section if section == slots.people => {
                if let Some(person) = data.item.people.get(position.index) {
                    cx.nav.push(NavRequest::Push(Route::person(
                        &person.id,
                        &person.name,
                        Some(&data.item),
                    )));
                }
            }
            section if section == slots.extras => {
                if let Some(extra) = data.extras.get(position.index) {
                    let extra = extra.clone();
                    cx.services.play(&extra, PlayOptions::default());
                }
            }
            section if section == slots.similar => {
                if let Some(item) = data.similar.get(position.index) {
                    cx.nav.push(NavRequest::Push(Route::for_item(item)));
                }
            }
            // A season card opens its episodes under the seasons; a collection's card, a
            // season's episode and a playlist's entry open their pages.
            section if section == slots.children => {
                if series::heads(data.item.kind) {
                    // A show's seasons: a poster opens its season in place (the episodes switch
                    // to it).
                    if let Some(season) = data.seasons().get(position.index) {
                        let season = season.clone();
                        match self.compact_page {
                            true => self.open_season_episodes(&season, cx),
                            false => self.activate_season(&season, cx),
                        }
                    }
                } else if let Some(child) = data.child_at(position.index) {
                    if child.kind == BaseItemKind::Season {
                        let child = child.clone();
                        // The band opens below the fold at the default window size: the key
                        // brings it into view, as a move onto the band would.
                        if self.toggle_season(&child, cx) {
                            self.reveal_band = Some(BandReveal::Opening);
                        }
                    } else {
                        cx.nav.push(NavRequest::Push(Route::for_item(child)));
                    }
                }
            }
            section if section == slots.episodes => {
                if let Some(episode) = self.open_episodes().get(position.index) {
                    cx.nav.push(NavRequest::Push(Route::for_item(episode)));
                }
            }
            _ => {}
        }
    }

    /// Left and Right on the version picker step it, and stay on it at either end.
    fn adjust(&mut self, position: Position, forward: bool, _cx: &mut PageCx) -> bool {
        if position.section != PICKERS {
            return false;
        }
        let Load::Loaded(data) = &self.data else {
            return true;
        };
        let count = data.item.media_sources.len();
        if count > 1 {
            self.version = if forward {
                (self.version + 1).min(count - 1)
            } else {
                self.version.saturating_sub(1)
            };
        }
        true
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
    // A series' seasons and a season's episodes are short and load whole. A collection's and a
    // playlist's children can run to thousands: only their first page loads here.
    let (children, children_paged) = match item.kind {
        BaseItemKind::Series => (client.seasons(&item.id, &[]).await?.items, None),
        BaseItemKind::Season => {
            let series_id = item.series_id.as_deref().unwrap_or_default();
            (season_episodes(&client, series_id, &item.id).await?, None)
        }
        BaseItemKind::BoxSet => (
            Vec::new(),
            Some(PagedChildren::first_page(
                collection_items_page(
                    &client,
                    &item.id,
                    &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
                    0,
                    CHILDREN_PAGE,
                )
                .await?,
            )),
        ),
        BaseItemKind::Playlist => (
            Vec::new(),
            Some(PagedChildren::first_page(
                client
                    .playlist_items_page(&item.id, &[ItemField::Overview], 0, CHILDREN_PAGE)
                    .await?,
            )),
        ),
        _ => (Vec::new(), None),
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
        children_paged,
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
    use egui::{Rect, pos2};
    use jellyfin::Ticks;
    use jellyfin::models::BaseItemDto;

    use super::{
        EntryAction, ItemAction, ItemData, ItemPage, PagedChildren, Slots, band_reveal, hero_actions, item_actions,
        more_actions, own_episodes,
    };
    use crate::browse::{self, Position, Section};
    use crate::item_menu::{Mark, PlaylistEdit, is_favorite, is_played};
    use crate::keys::Action;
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
        let mut page = ItemPage::new("movie".into(), "Movie".into(), marks_seen);
        page.data = Load::Loaded(ItemData {
            item,
            children: Vec::new(),
            children_paged: None,
            extras: Vec::new(),
            similar: Vec::new(),
            up_next: None,
            series: None,
            seasons: Vec::new(),
        });
        page
    }

    fn shown(page: &ItemPage) -> (bool, bool) {
        let Load::Loaded(data) = &page.data else {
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
        page.take_back_refused_marks(&refused, 0.);
        assert_eq!(shown(&page), (false, false));

        // Its sequence caught up: the same log doesn't take a later mark back.
        page.show_mark("movie", Mark::Played(true), false, 1.);
        page.show_mark("movie", Mark::Favorite(true), false, 1.);
        page.take_back_refused_marks(&refused, 1.);
        assert_eq!(shown(&page), (true, true));

        // A page made after the refusals starts at the log's sequence and takes nothing back.
        let mut fresh = loaded_page(true, true, refused.sequence());
        fresh.take_back_refused_marks(&refused, 2.);
        assert_eq!(shown(&fresh), (true, true));

        // Only the newest refusals are kept.
        let mut many = RefusedMarks::default();
        for i in 0..REFUSED_MARKS_KEPT + 5 {
            many.push(format!("item-{i}"), Mark::Played(true));
        }
        assert_eq!(many.after(0).count(), REFUSED_MARKS_KEPT);
        assert_eq!(many.sequence(), (REFUSED_MARKS_KEPT + 5) as u64);
    }

    /// A page whose item is of `kind`, with `children` under it. A playlist's (or a
    /// collection's) children ride the paged slots, as the page's own loads put them.
    fn page_with_children(kind: &str, children: Vec<BaseItemDto>) -> ItemPage {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "item",
            "Name": "Item",
            "Type": kind,
        }))
        .expect("item");
        let paged = matches!(kind, "Playlist" | "BoxSet").then(|| PagedChildren {
            total: children.len(),
            slots: children.iter().cloned().map(Some).collect(),
        });
        let children = if paged.is_some() { Vec::new() } else { children };
        let mut page = ItemPage::new("item".into(), "Item".into(), 0);
        page.data = Load::Loaded(ItemData {
            item,
            children,
            children_paged: paged,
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

    fn data(page: &ItemPage) -> &ItemData {
        match &page.data {
            Load::Loaded(data) => data,
            _ => panic!("the page should be loaded"),
        }
    }

    fn order(page: &ItemPage) -> Vec<&str> {
        data(page)
            .loaded_children()
            .into_iter()
            .map(|entry| entry.id.as_str())
            .collect()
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
        let mut series = page_with_children("Series", vec![entry("s1"), entry("s2"), entry("s3"), entry("s4")]);
        assert_eq!(series.children_section(data(&series)), Section::row(4));
        series.hero_page = true;
        assert_eq!(series.children_section(data(&series)), Section::row(4));

        let mut season = page_with_children("Season", vec![entry("e1"), entry("e2")]);
        if let Load::Loaded(data) = &mut season.data {
            data.seasons = vec![entry("s1"), entry("s2")];
        }
        assert_eq!(season.children_section(data(&season)), Section::row(2));

        // A playlist's entries are one per row, so Up and Down walk them.
        let playlist = page_with_children("Playlist", vec![entry("a")]);
        assert_eq!(playlist.children_section(data(&playlist)), Section::grid(1, 1));
        // Nothing under a movie.
        let movie = page_with_children("Movie", Vec::new());
        assert_eq!(movie.children_section(data(&movie)), Section::row(0));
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
        assert_eq!(order(&page), ["b", "a", "c"]);
        // At either end there's nothing to send.
        assert_eq!(page.move_entry(0, EntryAction::Up), None);
        assert_eq!(page.move_entry(2, EntryAction::Down), None);
        assert_eq!(order(&page), ["b", "a", "c"]);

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
        assert_eq!(order(&page), ["b", "c", "a"]);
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
        assert_eq!(order(&page), ["b", "c"]);
        assert_eq!(
            page.cursor.selected(),
            Some(Position {
                section: Slots::of(false).children,
                index: 1,
            })
        );
    }

    /// A season the keyboard opened scrolls to its row and its band, unless the window is too
    /// short for both, which shows the band alone.
    #[test]
    fn an_opened_bands_reveal_shows_its_season_row_with_the_band() {
        let row = Rect::from_min_max(pos2(0., 100.), pos2(400., 350.));
        let band = Rect::from_min_max(pos2(0., 374.), pos2(1000., 574.));
        // Room for both: the union, so the least scroll shows the season's row and its band.
        assert_eq!(band_reveal(Some(row), band, 600.), row.union(band));
        let band_alone = Rect::from_min_max(pos2(0., 350.), pos2(1000., 574.));
        // A window too short for the two shows the band with the gap above it, as a move onto
        // the band does.
        assert_eq!(band_reveal(Some(row), band, 300.), band_alone);
        // And the same when there's no row to hold in view.
        assert_eq!(band_reveal(None, band, 600.), band_alone);
    }

    #[test]
    fn only_a_playlists_entries_take_the_row_keys() {
        assert_eq!(ItemPage::entry_action(Action::MoveEntryUp), Some(EntryAction::Up));
        assert_eq!(ItemPage::entry_action(Action::MoveEntryDown), Some(EntryAction::Down));
        assert_eq!(ItemPage::entry_action(Action::RemoveEntry), Some(EntryAction::Remove));
        // W toggles watched, on any children row; the move keys are the playlist's alone.
        assert_eq!(ItemPage::entry_action(Action::ToggleWatched), None);
        assert_eq!(ItemPage::entry_action(Action::Move(browse::Move::Up)), None);
    }

    /// A paged list keeps a slot per child, so the children total counts the pages not yet
    /// loaded and the loaded ones stay at their places.
    #[test]
    fn a_paged_list_counts_unloaded_slots_as_children() {
        let result: jellyfin::models::QueryResult<BaseItemDto> = serde_json::from_value(serde_json::json!({
            "Items": [{ "Id": "a", "Name": "A", "Type": "Movie" }],
            "TotalRecordCount": 150,
        }))
        .expect("a page");
        let paged = PagedChildren::first_page(result);
        assert_eq!(paged.total, 150);
        assert_eq!(paged.slots.len(), 150);
        assert!(paged.missing_after(0));
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "item", "Name": "Item", "Type": "BoxSet",
        }))
        .expect("item");
        let data = ItemData {
            item,
            children: Vec::new(),
            children_paged: Some(paged),
            extras: Vec::new(),
            similar: Vec::new(),
            up_next: None,
            series: None,
            seasons: Vec::new(),
        };
        assert_eq!(data.children_total(), 150);
        assert_eq!(data.child_at(0).map(|child| child.id.as_str()), Some("a"));
        assert!(data.child_at(1).is_none(), "the second page is a placeholder");
        assert_eq!(data.loaded_children().len(), 1);
    }

    /// A playlist's move or remove needs the entry's id: a placeholder has none, so the key
    /// isn't sent and the loaded entries keep their places.
    #[test]
    fn a_playlist_edit_skips_an_unloaded_entry() {
        let mut page = page_with_children("Playlist", vec![entry("a")]);
        if let Load::Loaded(data) = &mut page.data {
            let paged = data.children_paged.as_mut().expect("a paged playlist");
            paged.total = 2;
            paged.slots.push(None);
        }
        assert_eq!(page.move_entry(1, EntryAction::Down), None);
        assert_eq!(page.move_entry(1, EntryAction::Remove), None);
        assert_eq!(order(&page), ["a"]);
    }

    /// A Watched or Favorite change lands on the loaded children in their paged slots too.
    #[test]
    fn a_mark_updates_a_loaded_paged_child() {
        let mut page = page_with_children("BoxSet", vec![entry("a")]);
        page.show_mark("a", Mark::Played(true), false, 0.);
        assert!(is_played(data(&page).child_at(0).expect("the loaded child")));
    }
}
