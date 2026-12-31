//! An item's page: its hero and actions, the version picker, a show's season line and episodes,
//! a collection's posters, a playlist's entries, chapters, cast, extras and "More like this".
//!
//! The page follows the egui app's Spotlight layout: what it shows stays up while new data
//! loads, marks are applied at once and taken back when the server refuses them, and a
//! playlist's entries move and remove on screen ahead of the server.

mod children;
mod data;
mod localtime;
mod media_info;
mod series;
mod shelves;
mod spotlight;

#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::time::Duration;

use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType};
use jellyfin::{ImageRequest, Ticks};
use rune::{El, Key, KeyEvent, Tx, Waker, col, el, row};
use tabbyfin_core::CoreError;
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::item_menu::Mark;
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::item_menu::{PlaylistEdit, is_favorite, is_playable, is_played, resume_point};
use tabbyfin_engine::playback::PlayOptions;
use tabbyfin_engine::services::Services;
use tabbyfin_engine::toast::{Kind, Toast};
use tabbyfin_i18n::item_text::poster_image;
use tabbyfin_i18n::tr;

use self::data::{CHILDREN_PAGE, ItemAction, ItemData, load};
use super::prefetch::Loading;
use super::{Load, Page, Requests, Work, failure};
use crate::scene::Scene;
use crate::screens::State;
use crate::ui::{Button, Entry, Item, ShelfScroll, icons, loading, notice, place_key, place_of};

/// How many sections the cursor walks; their slots are laid out by [`Slots`].
const SECTION_COUNT: usize = 8;

/// Where the page's sections sit in the cursor's walk. A show's page keeps its seasons and
/// episodes in the first two sections, as it always has.
#[derive(Clone, Copy, Debug)]
pub(super) struct Slots {
    pub actions: usize,
    pub pickers: usize,
    pub chapters: usize,
    pub children: usize,
    pub episodes: usize,
    pub people: usize,
    pub similar: usize,
    pub extras: usize,
}

impl Slots {
    fn of(show_page: bool) -> Self {
        if show_page {
            Self {
                children: 0,
                episodes: 1,
                actions: 2,
                pickers: 3,
                chapters: 4,
                people: 5,
                similar: 6,
                extras: 7,
            }
        } else {
            Self {
                actions: 0,
                pickers: 1,
                children: 2,
                episodes: 3,
                chapters: 4,
                people: 5,
                similar: 6,
                extras: 7,
            }
        }
    }
}

/// The open season's episodes as the page draws them.
pub(super) enum Episodes<'a> {
    Loading,
    Loaded(&'a [BaseItemDto]),
    Failed(&'a CoreError),
}

/// A season opened on a show's page, and its episodes once loaded.
pub(super) struct OpenSeason {
    pub id: String,
    pub episodes: Load<Vec<BaseItemDto>>,
}

/// What a playlist entry's buttons, Alt+Up, Alt+Down and Delete do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntryAction {
    Up,
    Down,
    Remove,
}

/// A play waiting for pages not loaded yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingPlay {
    All { shuffle: bool },
    FromHere,
}

/// What a row's *Play from here* plays: these items, or the open playlist from an entry on. A row
/// holds only its place, since every row holding what follows it would copy the list each time.
#[derive(Clone, Debug)]
pub(super) enum RowPlay {
    Entries(Vec<BaseItemDto>),
    From(usize),
}

type ChildrenRequest = (u64, usize, jellyfin::Result<Vec<BaseItemDto>>);

pub struct ItemPage {
    id: String,
    data: Load<ItemData>,
    loading: Option<Loading>,
    /// [`Self::loading`] started before the page did: it may be a while old, so its failure isn't
    /// shown but tried again.
    ahead: bool,
    wake: Waker,
    children_requests: Vec<Task<ChildrenRequest>>,
    children_pages_requested: HashSet<usize>,
    children_failed: HashSet<usize>,
    children_error: Option<CoreError>,
    refresh_failed: Option<CoreError>,
    children_visible: HashSet<usize>,
    wanted: RefCell<HashSet<usize>>,
    children_generation: u64,
    play_request: Option<(PendingPlay, Task<jellyfin::Result<Vec<BaseItemDto>>>)>,
    version: usize,
    open_season: Option<OpenSeason>,
    episodes_task: Option<(String, Task<jellyfin::Result<Vec<BaseItemDto>>>)>,
    marks_seen: Option<u64>,
    synced_subtitle: Option<String>,
    popped: spotlight::Popped,
    can_search_subtitles: Cell<bool>,
    columns: Cell<usize>,
    episode_columns: Cell<usize>,
    chapters_scroll: ShelfScroll,
    cast_scroll: ShelfScroll,
    similar_scroll: ShelfScroll,
    extras_scroll: ShelfScroll,
}

/// Turns a structured failure into the page's words.
pub(super) fn describe_error(error: &CoreError) -> String {
    tabbyfin_engine::session::describe_core_error(error)
}

impl ItemPage {
    fn base(id: String, wake: Waker) -> Self {
        Self {
            loading: None,
            ahead: false,
            id,
            data: Load::Loading,
            wake,
            children_requests: Vec::new(),
            children_pages_requested: HashSet::new(),
            children_failed: HashSet::new(),
            children_error: None,
            refresh_failed: None,
            children_visible: HashSet::new(),
            wanted: RefCell::default(),
            children_generation: 0,
            play_request: None,
            version: 0,
            open_season: None,
            episodes_task: None,
            marks_seen: None,
            synced_subtitle: None,
            popped: spotlight::Popped::default(),
            can_search_subtitles: Cell::new(false),
            columns: Cell::new(1),
            episode_columns: Cell::new(1),
            chapters_scroll: ShelfScroll::default(),
            cast_scroll: ShelfScroll::default(),
            similar_scroll: ShelfScroll::default(),
            extras_scroll: ShelfScroll::default(),
        }
    }

    pub fn new(id: String, requests: &Requests) -> Self {
        let mut page = Self::base(id, requests.wake.clone());
        page.start_load(requests);
        page
    }

    /// A page whose load started before it opened.
    pub fn started(id: String, loading: Loading, requests: &Requests) -> Self {
        let mut page = Self::base(id, requests.wake.clone());
        page.loading = Some(loading);
        page.ahead = true;
        page
    }

    #[cfg(test)]
    fn loaded_for_test(id: &str, data: ItemData, marks_seen: u64) -> Self {
        let mut page = Self::base(id.to_owned(), std::sync::Arc::new(|| {}));
        page.data = Load::Loaded(data);
        page.marks_seen = Some(marks_seen);
        page
    }

    fn start_load(&mut self, requests: &Requests) {
        self.loading = Some(requests.spawn(load(requests.client.clone(), self.id.clone())));
    }

    fn show_page(&self) -> bool {
        matches!(&self.data, Load::Loaded(data) if series::heads(data.item.kind))
    }

    fn slots(&self) -> Slots {
        Slots::of(self.show_page())
    }

    fn actions(&self, data: &ItemData) -> Vec<ItemAction> {
        data::hero_actions(&data.item, data.up_next.as_ref(), self.can_search_subtitles.get())
    }

    /// The open season's episodes, once loaded.
    fn open_episodes(&self) -> &[BaseItemDto] {
        match self.episodes_state() {
            Episodes::Loaded(episodes) => episodes,
            Episodes::Loading | Episodes::Failed(_) => &[],
        }
    }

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
            Some(Load::Failed(error)) => Episodes::Failed(error),
            _ => Episodes::Loading,
        }
    }

    fn children_section(&self, data: &ItemData) -> Section {
        if series::heads(data.item.kind) {
            return Section::row(data.seasons().len());
        }
        match data.item.kind {
            BaseItemKind::BoxSet => Section::grid(data.children_total(), self.columns.get().max(1)),
            BaseItemKind::Playlist => Section::grid(data.children_total(), 1),
            _ => Section::row(0),
        }
    }

    /// Opens \`season\`'s episodes in the season line, without closing it if it's already open.
    pub(super) fn open_season_episodes(&mut self, season: &BaseItemDto, requests: &Requests) {
        if self.open_season.as_ref().is_some_and(|open| open.id == season.id) {
            return;
        }
        let own = matches!(
            &self.data,
            Load::Loaded(data) if data.item.kind == BaseItemKind::Season && season.id == data.item.id
        );
        self.open_season = Some(OpenSeason {
            id: season.id.clone(),
            episodes: if own { Load::Loaded(Vec::new()) } else { Load::Loading },
        });
        if own {
            self.episodes_task = None;
        } else {
            self.load_episodes(requests);
        }
    }

    fn load_episodes(&mut self, requests: &Requests) {
        let Some(open_id) = self.open_season.as_ref().map(|open| open.id.clone()) else {
            return;
        };
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let series_id = match data.item.kind {
            BaseItemKind::Season => data
                .series
                .as_ref()
                .map(|series| series.id.clone())
                .or_else(|| data.item.series_id.clone())
                .unwrap_or_else(|| data.item.id.clone()),
            _ => data.item.id.clone(),
        };
        let client = requests.client.clone();
        let asked = open_id.clone();
        let task = requests.spawn(async move { data::season_episodes(&client, &series_id, &asked).await });
        if let Some(open) = &mut self.open_season {
            open.episodes = Load::Loading;
        }
        self.episodes_task = Some((open_id, task));
    }

    fn reload_open_episodes(&mut self, requests: &Requests) {
        let own = self.open_season.as_ref().is_some_and(|open| {
            matches!(&self.data, Load::Loaded(data) if data.item.kind == BaseItemKind::Season && open.id == data.item.id)
        });
        if own {
            self.episodes_task = None;
        } else {
            self.load_episodes(requests);
        }
    }

    /// Opens the season the show starts on: a season's page its own, a series' the one its next
    /// episode is in (or the first).
    fn open_season_for_page(&mut self, preloaded: Option<(String, Vec<BaseItemDto>)>, requests: &Requests) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        if self.open_season.is_some() {
            self.reload_open_episodes(requests);
            return;
        }
        match data.item.kind {
            BaseItemKind::Season => {
                self.open_season = Some(OpenSeason {
                    id: data.item.id.clone(),
                    episodes: Load::Loaded(Vec::new()),
                });
            }
            BaseItemKind::Series => {
                if let Some((id, episodes)) = preloaded {
                    self.open_season = Some(OpenSeason {
                        id,
                        episodes: Load::Loaded(episodes),
                    });
                } else if let Some(season) = data.children.first() {
                    let season = season.clone();
                    self.open_season_episodes(&season, requests);
                }
            }
            _ => {}
        }
    }

    /// Plays the item, a series' or season's next episode, or from \`start\` with the chosen
    /// version and a synced subtitle.
    pub(super) fn play(&self, start: Option<Ticks>, services: &mut Services) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let item = data.up_next.clone().unwrap_or_else(|| data.item.clone());
        let media_source_id = spotlight::selected_version_id(&data.item, self.version).map(str::to_owned);
        let downloaded = matches!(
            services.downloads.state(&item.id),
            Some(tabbyfin_engine::downloads::DownloadState::Done { .. })
        );
        let options = super::play::play_options(
            &item,
            media_source_id,
            start,
            self.synced_subtitle.as_deref(),
            downloaded,
        );
        services.play(&item, options);
    }

    fn set_played(&mut self, item_id: String, played: bool, services: &mut Services) {
        self.mark(item_id, Mark::Played(played), services);
    }

    /// Marks an item watched or favorite on screen right away, then on the server.
    pub(super) fn mark(&mut self, item_id: String, change: Mark, services: &mut Services) {
        if item_id == self.id {
            match change {
                Mark::Played(played) => self.popped.played = played,
                Mark::Favorite(favorite) => self.popped.favorite = favorite,
            }
        }
        self.show_mark(&item_id, change, false);
        services.mark(item_id, change);
    }

    /// Shows \`change\` on each copy of the item on the page, or with \`undo\` takes it back from
    /// those still showing it.
    fn show_mark(&mut self, item_id: &str, change: Mark, undo: bool) -> bool {
        let Self { data, open_season, .. } = self;
        let Load::Loaded(data) = data else {
            return false;
        };
        let episodes = match open_season.as_mut().map(|season| &mut season.episodes) {
            Some(Load::Loaded(episodes)) => Some(episodes),
            _ => None,
        };
        let ItemData {
            item,
            children,
            seasons,
            children_paged,
            ..
        } = data;
        let paged = children_paged
            .iter_mut()
            .flat_map(|paged| paged.slots.iter_mut().flatten());
        let mut changed = false;
        for target in std::iter::once(item)
            .chain(children.iter_mut())
            .chain(seasons.iter_mut())
            .chain(episodes.into_iter().flatten())
            .chain(paged)
            .filter(|target| target.id == item_id)
        {
            if !undo {
                change.apply(target);
                changed = true;
            } else if change.shown_on(target) {
                change.undone().apply(target);
                changed = true;
            }
        }
        changed
    }

    fn take_back_refused_marks(&mut self, refused: &tabbyfin_engine::item_actions::RefusedMarks) -> bool {
        let Some(seen) = self.marks_seen else {
            return false;
        };
        let refusals: Vec<(String, Mark)> = refused
            .after(seen)
            .map(|entry| (entry.item_id.clone(), entry.mark))
            .collect();
        self.marks_seen = Some(refused.sequence());
        let mut changed = false;
        for (item_id, mark) in refusals.into_iter().rev() {
            changed |= self.show_mark(&item_id, mark, true);
        }
        changed
    }

    /// Moves or removes a playlist entry on screen, ready to be sent to the server.
    fn move_entry(
        &mut self,
        index: usize,
        action: EntryAction,
        selected: Option<Position>,
    ) -> Option<(PlaylistEdit, Option<Position>)> {
        let children = self.slots().children;
        let Load::Loaded(data) = &mut self.data else {
            return None;
        };
        if data.item.kind != BaseItemKind::Playlist {
            return None;
        }
        let paged = data.children_paged.as_mut()?;
        if index >= paged.total {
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
                let len = paged.total;
                let new_selection = (selected
                    == Some(Position {
                        section: children,
                        index,
                    })
                    && len > 0)
                    .then_some(Position {
                        section: children,
                        index: index.min(len - 1),
                    });
                return Some((PlaylistEdit::Remove { entry_id }, new_selection));
            }
        };
        let entry = paged.slots.remove(index);
        paged.slots.insert(to, entry);
        let new_selection = (selected
            == Some(Position {
                section: children,
                index,
            }))
        .then_some(Position {
            section: children,
            index: to,
        });
        Some((PlaylistEdit::Move { entry_id, to }, new_selection))
    }

    /// Moves or removes a playlist entry on screen and queues the change.
    pub(super) fn edit_entry(
        &mut self,
        index: usize,
        action: EntryAction,
        selected: Option<Position>,
        services: &mut Services,
    ) -> Option<Option<Position>> {
        let (edit, new_selection) = self.move_entry(index, action, selected)?;
        services.edit_playlist(self.id.clone(), edit);
        Some(new_selection)
    }

    /// Plays a playlist from its entry at `from`, fetching the rest first when some of it isn't
    /// loaded.
    fn play_from(&mut self, from: usize, requests: &Requests, services: &mut Services) {
        if let Load::Loaded(data) = &self.data
            && !data
                .children_paged
                .as_ref()
                .is_some_and(|paged| paged.missing_after(from))
        {
            let items: Vec<BaseItemDto> = (from..data.children_total())
                .filter_map(|index| data.child_at(index))
                .filter(|item| is_playable(item))
                .cloned()
                .collect();
            if items.is_empty() {
                services.toast(Toast::info(tr!("item-nothing-to-play")));
            } else {
                services.play_from_here(items);
            }
            return;
        }
        let client = requests.client.clone();
        let id = self.id.clone();
        let task = requests.spawn(async move { data::all_children(&client, BaseItemKind::Playlist, &id, from).await });
        self.play_request = Some((PendingPlay::FromHere, task));
    }

    fn retry_notice(&mut self, requests: &Requests) {
        if self.refresh_failed.take().is_some() {
            self.start_load(requests);
        }
        self.children_error = None;
        let failed: Vec<usize> = self.children_failed.drain().collect();
        for page in failed {
            self.children_pages_requested.remove(&page);
            self.request_children_page(page, requests);
        }
    }

    fn request_children_page(&mut self, page: usize, requests: &Requests) {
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
        let id = self.id.clone();
        let client = requests.client.clone();
        let generation = self.children_generation;
        self.children_requests.push(requests.spawn(async move {
            let result = data::children_page(&client, kind, &id, page).await;
            (generation, page, result)
        }));
    }

    fn cycle_version(&mut self) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let count = data.item.media_sources.len();
        if count > 1 {
            self.version = (self.version + 1) % count;
        }
    }

    fn adjust_version(&mut self, forward: bool) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let count = data.item.media_sources.len();
        if count > 1 {
            self.version = if forward {
                (self.version + 1).min(count - 1)
            } else {
                self.version.saturating_sub(1)
            };
        }
    }

    fn children_key_toggle(&mut self, position: Option<Position>, services: &mut Services) -> bool {
        let Some(position) = position else {
            return false;
        };
        let slots = self.slots();
        if position.section == slots.episodes {
            let Some(episode) = self.open_episodes().get(position.index) else {
                return false;
            };
            let (id, played) = (episode.id.clone(), is_played(episode));
            self.set_played(id, !played, services);
            return true;
        }
        if position.section != slots.children {
            return false;
        }
        let Load::Loaded(data) = &self.data else {
            return false;
        };
        let target = if series::heads(data.item.kind) {
            data.seasons().get(position.index)
        } else {
            data.child_at(position.index)
        };
        let Some(target) = target else {
            return false;
        };
        let (id, played) = (target.id.clone(), is_played(target));
        self.set_played(id, !played, services);
        true
    }

    fn children_key_entry(&mut self, position: Option<Position>, action: EntryAction, work: &mut Work) -> bool {
        let Some(position) = position else {
            return false;
        };
        let slots = self.slots();
        if position.section != slots.children {
            return false;
        }
        let Load::Loaded(data) = &self.data else {
            return false;
        };
        if data.item.kind != BaseItemKind::Playlist {
            return false;
        }
        match self.edit_entry(position.index, action, Some(position), work.services) {
            Some(new_selection) => {
                if let Some(position) = new_selection {
                    work.tx.focus(place_key(position), true);
                }
                true
            }
            None => false,
        }
    }

    fn run_action(&mut self, action: ItemAction, requests: &Requests, services: &mut Services, tx: &mut Tx) {
        match action {
            ItemAction::More => return,
            ItemAction::Resume(position) => {
                self.play(Some(position), services);
                return;
            }
            ItemAction::PlayFromStart | ItemAction::Play => {
                self.play(None, services);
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
                self.set_played(item_id, !played, services);
            }
            ItemAction::ToggleFavorite => {
                let (item_id, favorite) = (data.item.id.clone(), is_favorite(&data.item));
                self.mark(item_id, Mark::Favorite(!favorite), services);
            }
            ItemAction::Download => {
                if let Some(offer) = services.downloads.offer(&data.item) {
                    let item = data.item.clone();
                    let source = spotlight::selected_source(&data.item, self.version).map(|source| source.id.clone());
                    services.download_source(offer, &item, source);
                }
            }
            ItemAction::PlayAll | ItemAction::Shuffle => {
                if data.children_paged.as_ref().is_some_and(|paged| paged.missing_after(0)) {
                    let shuffle = matches!(action, ItemAction::Shuffle);
                    let client = requests.client.clone();
                    let kind = data.item.kind;
                    let id = data.item.id.clone();
                    let task = requests.spawn(async move { data::all_children(&client, kind, &id, 0).await });
                    self.play_request = Some((PendingPlay::All { shuffle }, task));
                    return;
                }
                let mut items: Vec<BaseItemDto> = data
                    .loaded_children()
                    .into_iter()
                    .filter(|child| is_playable(child))
                    .cloned()
                    .collect();
                if matches!(action, ItemAction::Shuffle) {
                    tabbyfin_core::shuffle(&mut items);
                }
                if items.is_empty() {
                    services.toast(Toast::info(tr!("item-nothing-to-play")));
                } else {
                    services.play_all(items);
                }
            }
            ItemAction::Trailer => {
                if let Some(trailer) = data
                    .extras
                    .iter()
                    .find(|extra| extra.kind == BaseItemKind::Trailer)
                    .cloned()
                {
                    services.play(&trailer, PlayOptions::default());
                } else if let Some(trailer) = data.item.remote_trailers.first() {
                    let _ = tx.open_url(&trailer.url);
                }
            }
            _ => {}
        }
    }

    fn view_loading(scene: Scene) -> El {
        el().w_full().h(scene.height).child(loading(scene.look))
    }
}

/// What the More button's menu lists: the item's own actions, with *Media info* added where the
/// item has a version to describe.
pub(super) fn more_menu(item: BaseItemDto) -> impl Fn(&State) -> Vec<Entry> + 'static {
    move |state| {
        let mut entries = super::item_menu::item_menu(&item)(state);
        let label = tr!("item-media-info");
        if is_playable(&item)
            && !item.media_sources.is_empty()
            && !entries.iter().any(|entry| entry.label() == Some(label.as_str()))
        {
            let chosen = item.clone();
            entries.push(Entry::Item(
                Item::new("item-media-info", label, move |state: &mut State, _: &mut Tx| {
                    state.open_media_info(&chosen);
                })
                .icon(&icons::INFO),
            ));
        }
        entries
    }
}

/// A row's context menu: its item's menu, with *Play from here* for a list.
pub(super) fn row_menu(item: BaseItemDto, play: RowPlay) -> impl Fn(&State) -> Vec<Entry> + 'static {
    move |state| {
        let mut entries = super::item_menu::item_menu(&item)(state);
        let label = tr!("item-play-from-here");
        if is_playable(&item) && !entries.iter().any(|entry| entry.label() == Some(label.as_str())) {
            let play = play.clone();
            entries.push(Entry::Item(
                Item::new(
                    "item-play-from-here",
                    label,
                    move |state: &mut State, _: &mut Tx| match &play {
                        RowPlay::Entries(items) => {
                            let items: Vec<BaseItemDto> =
                                items.iter().filter(|item| is_playable(item)).cloned().collect();
                            if items.is_empty() {
                                state.toast(Toast::info(tr!("item-nothing-to-play")));
                            } else if let Some(browser) = state.browser_mut() {
                                browser.services.play_from_here(items);
                            }
                        }
                        RowPlay::From(from) => {
                            if let Some((page, requests, services)) = state.page_mut::<ItemPage>() {
                                page.play_from(*from, requests, services);
                            }
                        }
                    },
                )
                .icon(&icons::PLAYLIST_PLAY),
            ));
        }
        entries
    }
}

pub(super) fn run_action(state: &mut State, action: ItemAction, tx: &mut Tx) {
    if let Some((page, requests, services)) = state.page_mut::<ItemPage>() {
        page.run_action(action, requests, services, tx);
    }
}

pub(super) fn play_page(state: &mut State, start: Option<Ticks>) {
    if let Some((page, _, services)) = state.page_mut::<ItemPage>() {
        page.play(start, services);
    }
}

pub(super) fn play_episode(state: &mut State, episode: &BaseItemDto) {
    if let Some((_, _, services)) = state.page_mut::<ItemPage>() {
        services.play(
            episode,
            PlayOptions {
                start: resume_point(episode).map(Duration::from),
                ..Default::default()
            },
        );
    }
}

pub(super) fn toggle_played(state: &mut State, item_id: String, played: bool) {
    if let Some((page, _, services)) = state.page_mut::<ItemPage>() {
        page.set_played(item_id, played, services);
    }
}

fn notice_row(scene: Scene, message: String) -> El {
    let look = scene.look;
    row()
        .w_full()
        .px(crate::ui::SIDE)
        .gap(12.)
        .items_center()
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .child(notice(look, Kind::Error, message).key("item-notice")),
        )
        .child(
            Button::quiet("notice-retry", tr!("widget-retry"))
                .compact()
                .build(look)
                .on_press(|state: &mut State| {
                    if let Some((page, requests, _)) = state.page_mut::<ItemPage>() {
                        page.retry_notice(requests);
                    }
                }),
        )
}

impl Page for ItemPage {
    fn loading(&self) -> bool {
        self.loading.is_some()
            || self.episodes_task.is_some()
            || !self.children_requests.is_empty()
            || self.play_request.is_some()
    }

    fn reload(&mut self, requests: &Requests) {
        *self = Self::new(self.id.clone(), requests);
    }

    fn refresh(&mut self, requests: &Requests) {
        self.start_load(requests);
    }

    fn poll(&mut self, work: &mut Work) -> bool {
        let mut changed = false;
        if self.marks_seen.is_none() {
            self.marks_seen = Some(work.services.refused_marks.sequence());
        }
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            if std::mem::take(&mut self.ahead) && result.is_err() {
                self.start_load(work.requests);
                return true;
            }
            if !work.services.playlist_edits_pending(&self.id) {
                match result {
                    Ok(mut details) => {
                        let preloaded = details.preloaded.take().map(|(id, _, episodes)| (id, episodes));
                        let kind = details.item.kind;
                        self.refresh_failed = None;
                        self.children_generation += 1;
                        self.children_requests.clear();
                        self.children_pages_requested.clear();
                        self.children_failed.clear();
                        self.children_error = None;
                        self.children_visible.clear();
                        self.wanted.borrow_mut().clear();
                        self.data = Load::Loaded(details);
                        if series::heads(kind) {
                            self.open_season_for_page(preloaded, work.requests);
                        }
                        changed = true;
                    }
                    Err(error) => {
                        let error = work.failed(error);
                        if matches!(self.data, Load::Loaded(_)) {
                            self.refresh_failed = Some(error);
                        } else {
                            self.data = Load::Failed(error);
                        }
                        changed = true;
                    }
                }
            }
        }
        {
            let mut arrived = Vec::new();
            let mut failed = Vec::new();
            let mut still_pending = Vec::new();
            for mut task in std::mem::take(&mut self.children_requests) {
                match task.poll() {
                    Some((generation, page, Ok(items))) => {
                        if generation == self.children_generation {
                            arrived.push((page, items));
                        }
                    }
                    Some((generation, page, Err(error))) => {
                        if generation == self.children_generation {
                            failed.push((page, error));
                        }
                    }
                    None => still_pending.push(task),
                }
            }
            self.children_requests = still_pending;
            let had_arrived = !arrived.is_empty();
            for (page, items) in arrived {
                self.children_failed.remove(&page);
                if let Load::Loaded(data) = &mut self.data
                    && let Some(paged) = data.children_paged.as_mut()
                {
                    let start = page * CHILDREN_PAGE as usize;
                    for (offset, item) in items.into_iter().enumerate() {
                        if let Some(slot) = paged.slots.get_mut(start + offset) {
                            *slot = Some(item);
                        }
                    }
                }
                changed = true;
            }
            let had_failed = !failed.is_empty();
            for (page, error) in failed {
                let error = work.failed(error);
                tracing::warn!(page, "couldn't load the item's children page: {error:?}");
                self.children_error = Some(error);
                self.children_failed.insert(page);
                self.children_pages_requested.remove(&page);
                changed = true;
            }
            if had_arrived && !had_failed && self.children_failed.is_empty() {
                self.children_error = None;
            }
        }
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
                        tabbyfin_core::shuffle(&mut items);
                    }
                    if items.is_empty() {
                        work.services.toast(Toast::info(tr!("item-nothing-to-play")));
                    } else {
                        match pending {
                            PendingPlay::All { .. } => work.services.play_all(items),
                            PendingPlay::FromHere => work.services.play_from_here(items),
                        }
                    }
                }
                Err(error) => {
                    let message = work.services.handle_error(&error);
                    work.services.toast(Toast::info(message));
                }
            }
            changed = true;
        }
        let answered = self
            .episodes_task
            .as_mut()
            .and_then(|(season, task)| task.poll().map(|result| (season.clone(), result)));
        if let Some((season, result)) = answered {
            self.episodes_task = None;
            if let Some(open) = &mut self.open_season
                && open.id == season
            {
                open.episodes = match result {
                    Ok(episodes) => Load::Loaded(episodes),
                    Err(error) => Load::Failed(work.failed(error)),
                };
            }
            changed = true;
        }
        changed |= self.take_back_refused_marks(&work.services.refused_marks);
        let visible = std::mem::take(&mut *self.wanted.borrow_mut());
        let total = match &self.data {
            Load::Loaded(data) => data.children_paged.as_ref().map(|paged| paged.total),
            _ => None,
        };
        match total.filter(|total| *total > 0) {
            Some(total) => {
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
                    self.request_children_page(page, work.requests);
                }
            }
            None => self.children_visible.clear(),
        }
        changed
    }

    fn sections(&self) -> Vec<Section> {
        let Load::Loaded(data) = &self.data else {
            return Vec::new();
        };
        let slots = self.slots();
        let actions = self.actions(data);
        let episodes = self.open_episodes().len();
        let show = series::heads(data.item.kind);
        let mut sections = vec![Section::row(0); SECTION_COUNT];
        sections[slots.actions] = Section::row(actions.len());
        sections[slots.pickers] = Section::grid(usize::from(!show && data.item.media_sources.len() > 1), 1);
        sections[slots.chapters] = Section::row(shelves::chapters(&data.item).len());
        sections[slots.children] = self.children_section(data);
        sections[slots.episodes] = if show {
            Section::grid(episodes, self.episode_columns.get().max(1))
        } else {
            Section::row(0)
        };
        sections[slots.people] = Section::row(data.item.people.len());
        sections[slots.similar] = Section::row(data.similar.len());
        sections[slots.extras] = Section::row(data.extras.len());
        sections
    }

    fn library(&self) -> Option<CollectionType> {
        let Load::Loaded(data) = &self.data else {
            return None;
        };
        match data.item.kind {
            BaseItemKind::Movie => Some(CollectionType::Movies),
            BaseItemKind::Series | BaseItemKind::Season | BaseItemKind::Episode => Some(CollectionType::TvShows),
            BaseItemKind::BoxSet => Some(CollectionType::BoxSets),
            BaseItemKind::Playlist => Some(CollectionType::Playlists),
            _ => None,
        }
    }

    fn poster(&self) -> Option<ImageRequest> {
        match &self.data {
            Load::Loaded(data) if series::heads(data.item.kind) => poster_image(data.series_item()),
            Load::Loaded(data) => poster_image(&data.item),
            _ => None,
        }
    }

    fn on_key(&mut self, event: &KeyEvent, work: &mut Work) -> bool {
        let mods = event.mods;
        let focused = work.tx.focused().and_then(place_of);
        if mods.is_empty() {
            match &event.key {
                Key::Text(typed) if typed.eq_ignore_ascii_case("w") => {
                    return self.children_key_toggle(focused, work.services);
                }
                Key::Delete => {
                    return self.children_key_entry(focused, EntryAction::Remove, work);
                }
                Key::Left | Key::Right | Key::Enter
                    if focused.is_some_and(|position| position.section == self.slots().pickers) =>
                {
                    if event.key == Key::Enter {
                        self.cycle_version();
                    } else {
                        self.adjust_version(event.key == Key::Right);
                    }
                    return true;
                }
                _ => {}
            }
        }
        if mods.alt && !mods.shift && !mods.cmd && !mods.ctrl && !mods.logo {
            match event.key {
                Key::Up => return self.children_key_entry(focused, EntryAction::Up, work),
                Key::Down => return self.children_key_entry(focused, EntryAction::Down, work),
                _ => {}
            }
        }
        false
    }

    fn view(&self, _state: &State, scene: Scene) -> El {
        self.can_search_subtitles
            .set(scene.services.session.user.can_manage_subtitles());
        let loaded = match &self.data {
            Load::Loading => return Self::view_loading(scene),
            Load::Failed(error) => return failure(scene.look, scene.height, error),
            Load::Loaded(data) => data,
        };
        let slots = self.slots();
        let actions = self.actions(loaded);
        let version = self.version;
        let inner_w = (scene.width - 2. * crate::ui::SIDE).max(1.);
        if loaded.item.kind == BaseItemKind::BoxSet {
            self.columns.set(children::collection_columns(inner_w));
        }
        let episode_columns = if series::heads(loaded.item.kind) {
            let columns = series::episode_columns(inner_w);
            self.episode_columns.set(columns);
            columns
        } else {
            1
        };
        let show_page = series::heads(loaded.item.kind);
        let mut page = col().w_full().shrink_by(0.).pb(32.).gap(24.);
        page = page.child(if show_page {
            series::hero(scene, loaded, &actions, self.popped, slots.actions)
        } else {
            spotlight::top(scene, loaded, &actions, version, self.popped, slots.actions)
        });
        let notice = match (&self.refresh_failed, &self.children_error) {
            (Some(error), _) => Some(tr!("page-refresh-failed", message = describe_error(error))),
            (None, Some(error)) => Some(tr!("item-subload-failed", message = describe_error(error))),
            (None, None) => None,
        };
        if let Some(message) = notice {
            page = page.child(notice_row(scene, message));
        }
        if !show_page && loaded.item.media_sources.len() > 1 {
            page = page.child(spotlight::version_picker(scene, &loaded.item, version, slots.pickers));
        }
        if show_page {
            let episodes = self.episodes_state();
            page = page.child(
                series::body(
                    scene,
                    loaded,
                    self.open_season.as_ref(),
                    episodes,
                    slots,
                    episode_columns,
                )
                .mt(-24.),
            );
        } else {
            match loaded.item.kind {
                BaseItemKind::BoxSet if loaded.children_total() > 0 => {
                    page = page
                        .child(children::posters(scene, loaded, self.columns.get().max(1), slots.children).mt(-54.));
                }
                BaseItemKind::Playlist if loaded.children_total() > 0 => {
                    page = page.child(children::playlist_rows(scene, loaded, slots.children).mt(-24.));
                }
                _ => {}
            }
        }
        let runtime = spotlight::selected_source(&loaded.item, version)
            .and_then(|source| source.run_time_ticks)
            .or(loaded.item.run_time_ticks);
        if let Some(el) = shelves::chapters_shelf(scene, loaded, runtime, &self.chapters_scroll, slots.chapters) {
            page = page.child(el);
        }
        // Side by side where both have room, the posters with the larger share.
        let beside = scene.width >= 1400. && !loaded.item.people.is_empty() && !loaded.similar.is_empty();
        let left = if beside { scene.width * 0.383 } else { scene.width };
        let right = if beside { scene.width - left } else { scene.width };
        let people = shelves::people_shelf(scene, loaded, &self.cast_scroll, slots.people, left);
        let similar = shelves::similar_shelf(scene, loaded, &self.similar_scroll, slots.similar, right);
        if beside {
            page = page.child(row().w_full().items_start().children(people).children(similar));
        } else {
            page = page.children(people).children(similar);
        }
        if let Some(el) = shelves::extras_shelf(scene, loaded, &self.extras_scroll, slots.extras) {
            page = page.child(el);
        }
        page
    }
}
