//! A library's or person's items as a poster grid, with sort and filter: the sort and the
//! filters (progress, rating, genres and tags, year, resolution) as a row of pills under the
//! library's name, the values the filters offer, and where the jump bar's letters scroll to.
//! Rows are virtualised ([`El::virtual_rows`], one Rune row per grid row) and pages of
//! [`PAGE_SIZE`] are fetched as their rows scroll into view ([`El::on_visible_rows`]), with
//! placeholders until they arrive.
//!
//! - The view is remembered per library in the config ([`LibraryView`], upgraded once), and
//!   the library's own genres, tags, ratings and years come from `/Items/Filters`; a remembered
//!   value the library no longer has stays listed, so what's applied is still shown. Opened
//!   from Home's *Latest* shelf title, the library starts sorted by date added, newest first.
//! - Changing the sort or filter bumps a generation: pages fetched before it are dropped.
//! - Excluded genres and tags, and requiring several of either at once, have no server
//!   parameter. While any are set, the page first lists the ids of every item the other
//!   filters leave and drops those with an excluded value ([`order`]); the grid's pages are
//!   then fetched by id from that list.
//! - On a desktop (Spotlight) the library's name is 34 under the bar, the pills (inset, 36
//!   tall, a caret on those that open a menu, `brand` while the filter is on) and the item
//!   count follow it, and the grid fills the width: as many posters across as sit near 112
//!   wide (more on a wider window), the jump bar at the window's right edge.
//! - On a phone the name, the count and the same pills are the top of the grid's scroll, the
//!   pills in one sideways row with the sort first, and three posters across with the jump bar
//!   in the page's right margin.
//! - The keyboard: the toolbar row, then the grid. Enter on a picker steps it to its next
//!   choice; on the order button it flips the order, on the genres and tags button it opens
//!   the popover, and on *Clear filters* it clears them. Typing a letter while sorted by name
//!   jumps like the letter bar (`Page::on_text`), highlighting the first item from that letter.
//! - Watch data changing elsewhere reloads the pages already loaded, keeping the items on
//!   screen until the new ones arrive.
//! - A page that fails is retried when its rows leave the screen and come back, rather than
//!   every frame while they stay there.
//!
//! The popover is `views/value_filters.rs`; the cards are `widgets/card.rs`, and a card's
//! right-click menu is built inline below ([`item_menu_entries`]) until `widgets/menu.rs`
//! grows its entries builder back.
//!
//! Spawning loads needs the app's `Wake`, which only `State` holds, and `Page::poll` doesn't
//! get the state: the page stashes a clone whenever it draws or a handler reaches it
//! (`wake_stash`), and defers work (`pending_load` and friends) to the first poll that has
//! one — the login screen's pending-flag pattern, through the stash. Layout facts views
//! measure (columns, phone or not, touch) are kept in `Cell`s the same way, since `view`
//! takes `&self` and `sections()` reads them between frames.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use jellyfin::models::{
    BaseItemDto, BaseItemKind, CollectionType, ItemField, ItemFilter, ItemFilterValues, ItemSortBy, QueryResult,
};
use jellyfin::{Client, ItemsQuery, SortOrder};
use rune::{Cx, El, GrowthSpec, Live, PointerPress, ScrollSpec, Tx, col, el, row, text};

use crate::app::State;
use crate::browse::{self, Browse, Cursor, Move, Position, Section};
use crate::config::{Config, LibraryView};
use crate::downloads::{Downloads, Offer};
use crate::i18n::tr;
use crate::item_menu;
use crate::keys::{Action, Press, Scope};
use crate::layout;
use crate::nav::{NavRequest, Route};
use crate::services::Services;
use crate::task::{Task, Wake};
use crate::theme::{Tokens, text as text_style};
use crate::views::Page;
use crate::views::dialogs::{AddToPlaylist, AddToPlaylistSlot};
use crate::views::value_filters::{self, ValueFilters};
use crate::widgets::focus;
use crate::widgets::menu::MenuAction;
use crate::widgets::popup::{Entry, MenuOptions, Opened};
use crate::widgets::round_button;
use crate::widgets::text::{POSTER_H, POSTER_W};
use crate::widgets::{button, card, label, pill, select, shelf, state};

/// Items per request: rows show placeholders until the page holding them arrives.
const PAGE_SIZE: usize = 100;
/// Spotlight's grid: the page's left padding, the posters' width at a 1000-point window (they
/// grow with a wider one, up to half again) and the room between them, and the room between
/// the letter bar and the scroll bar, which runs down the window's right edge.
const SPOTLIGHT_PADDING: f32 = 40.;
const SPOTLIGHT_CARD_W: f32 = 112.;
const SPOTLIGHT_GAP: f32 = 21.;
const SPOTLIGHT_LETTERS_EDGE: f32 = 4.;
/// What the grid keeps clear of its scroll bar, at its right.
const SPOTLIGHT_RIGHT: f32 = 12.;
/// The room Rune's scroll bar takes at the window's right edge, estimated (the egui version
/// read its spacing; Rune doesn't report it to a view).
const SCROLL_ROOM: f32 = 16.;
/// Under the title, on a desktop.
const TITLE_GAP: f32 = 36.;
/// The widest a sort or filter pill keeps itself for its longest choice: past it, the pill
/// grows only while that choice is shown.
const PILL_STEADY_MAX: f32 = 180.;
const PILLS_GAP: f32 = 43.;
/// The narrowest a phone's grid makes a card, with 12 points between them and the 16-point
/// sides: three across the phone.
const COMPACT_CARD_MIN_W: f32 = 84.;
const COMPACT_CARD_GAP: f32 = 12.;
/// The room a phone's grid keeps at its right edge for the letter bar, inside its side margin:
/// the bar is 10-point letters there, in the picked design.
const COMPACT_LETTERS_ROOM: f32 = 16.;
/// The order button's diameter: a pill's height.
const ORDER_BUTTON: f32 = 36.;
/// The jump bar's letters; `#` is the top (names starting with digits or symbols).
const LETTERS: &str = "#ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const LETTER_BAR_W: f32 = 28.;
/// The bubble showing the letter a drag along the bar is on, and its room from the bar.
const SCRUB_BUBBLE: f32 = 56.;
const SCRUB_BUBBLE_GAP: f32 = 24.;
/// A letter on the jump bar, and the most room between letters.
const LETTER_LINE: f32 = 12.;
const LETTER_GAP_MAX: f32 = 16.;
/// How often the loading mascot asks for a frame while the first page is out.
#[allow(dead_code)]
const ANIM_STEP: Duration = Duration::from_millis(16);

/// The cursor's sections: the toolbar's controls, then the grid.
const TOOLBAR: usize = 0;
const GRID: usize = 1;
const GRID_START: Position = Position {
    section: GRID,
    index: 0,
};

/// Material Symbols glyphs for the item menu and the order button (filled set).
const GLYPH_PLAY: &str = "\u{e037}";
const GLYPH_REPLAY: &str = "\u{e042}";
const GLYPH_QUEUE_NEXT: &str = "\u{e066}";
const GLYPH_ADD_QUEUE: &str = "\u{e05c}";
const GLYPH_CLOSE: &str = "\u{e5cd}";
const GLYPH_CHECK_CIRCLE: &str = "\u{f0be}";
const GLYPH_CHECK: &str = "\u{e668}";
const GLYPH_FAVORITE: &str = "\u{e87e}";
const GLYPH_PLAYLIST_ADD: &str = "\u{e03b}";
const GLYPH_DOWNLOAD: &str = "\u{f090}";
const GLYPH_DELETE: &str = "\u{e92e}";
const GLYPH_REFRESH: &str = "\u{e5d5}";
const GLYPH_ARROW_DOWN: &str = "\u{e5db}";
const GLYPH_ARROW_UP: &str = "\u{e5d8}";

/// A choice's name, read as the toolbar draws it, so it follows a change of language.
type Name = fn() -> String;

/// Sort choices: config key, its name, server sort, and whether it starts descending.
pub const SORTS: [(&str, Name, ItemSortBy, bool); 6] = [
    ("name", || tr!("library-sort-name"), ItemSortBy::SortName, false),
    ("added", || tr!("library-sort-added"), ItemSortBy::DateCreated, true),
    (
        "released",
        || tr!("library-sort-released"),
        ItemSortBy::PremiereDate,
        true,
    ),
    (
        "rating",
        || tr!("library-sort-rating"),
        ItemSortBy::CommunityRating,
        true,
    ),
    ("runtime", || tr!("library-sort-runtime"), ItemSortBy::Runtime, false),
    ("random", || tr!("library-sort-random"), ItemSortBy::Random, false),
];

/// Progress choices: config key, its name, server filter.
pub const FILTERS: [(&str, Name, Option<ItemFilter>); 4] = [
    ("all", || tr!("library-progress-any"), None),
    (
        "unwatched",
        || tr!("library-progress-unwatched"),
        Some(ItemFilter::IsUnplayed),
    ),
    (
        "watched",
        || tr!("library-progress-watched"),
        Some(ItemFilter::IsPlayed),
    ),
    (
        "in-progress",
        || tr!("library-progress-in-progress"),
        Some(ItemFilter::IsResumable),
    ),
];

/// Resolution choices: config key, its name, and video width bounds (4K from 3800 wide, HD
/// from 1200, which 720p's 1280 clears). 12.2 goes by an item's widest version, 10.11 by its
/// first.
pub const RESOLUTIONS: [(&str, Name, Option<u32>, Option<u32>); 4] = [
    ("any", || tr!("library-resolution-any"), None, None),
    // The shorthand is written the same in every language.
    ("4k", || "4K".to_owned(), Some(3800), None),
    ("hd", || "HD".to_owned(), Some(1200), Some(3799)),
    ("sd", || "SD".to_owned(), None, Some(1199)),
];

/// The value picked from an "any, then `values`" menu; `None` for "any".
pub fn chosen(values: &[String], index: i32) -> Option<String> {
    usize::try_from(index - 1).ok().and_then(|i| values.get(i)).cloned()
}

/// Year menu keys, newest first: each year, preceded by its decade ("2020s") when the library
/// has more than one year from it.
pub fn year_choices(years: &[i32]) -> Vec<String> {
    let mut years = years.to_vec();
    years.sort_unstable_by(|a, b| b.cmp(a));
    years.dedup();
    let decade = |year: i32| year - year.rem_euclid(10);
    let mut keys = Vec::new();
    for (i, &year) in years.iter().enumerate() {
        let starts_decade = i == 0 || decade(years[i - 1]) != decade(year);
        if starts_decade && years.iter().filter(|&&y| decade(y) == decade(year)).count() > 1 {
            keys.push(format!("{}s", decade(year)));
        }
        keys.push(year.to_string());
    }
    keys
}

/// The years a year menu key covers.
pub fn years_of(key: &str) -> Vec<i32> {
    match key.strip_suffix('s').and_then(|decade| decade.parse::<i32>().ok()) {
        Some(decade) => (decade..decade + 10).collect(),
        None => key.parse().ok().into_iter().collect(),
    }
}

/// Where a letter of the jump bar scrolls to.
#[derive(Debug, PartialEq)]
pub enum Jump {
    Top,
    Bottom,
    /// Past the names that sort before this letter (counted by the server).
    After(char),
}

/// `#` is the first row ascending and the last descending. A letter starts where the names
/// before it end; descending, that's after every name from the next letter on.
pub fn jump_target(letter: char, descending: bool) -> Jump {
    match (letter, descending) {
        ('#', false) | ('Z', true) => Jump::Top,
        ('#', true) => Jump::Bottom,
        (letter, false) => Jump::After(letter),
        (letter, true) => Jump::After(char::from(letter as u8 + 1)),
    }
}

/// The library's genres, tags and official ratings, which the popover and the rating picker
/// offer.
#[derive(Clone, Default)]
pub struct FilterValues {
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub ratings: Vec<String>,
}

/// The kinds of values in the genres and tags popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    Genre,
    Tag,
}

/// What the grid lists.
pub enum Source {
    /// A library or folder. Movie and show libraries list their top-level items across all
    /// folders; anything else is browsed folder by folder.
    Folder {
        id: String,
        collection_type: Option<CollectionType>,
        /// Start sorted by date added, newest first, rather than the remembered sort.
        newest_first: bool,
    },
    /// What the user marked favorite of one kind (Favorites' *See all*): the same grid, sorted
    /// and filtered by progress, with no genres or years to offer.
    Favorites { kind: BaseItemKind },
}

/// Where the genre, year and resolution filters apply: movie and show libraries, whose items
/// the server can list those values for.
struct FilterScope {
    parent_id: String,
    item_types: Vec<BaseItemKind>,
    /// Shows have no resolution of their own, so only movie libraries filter by it.
    resolution: bool,
}

/// The toolbar's controls, left to right, as the keyboard cursor sees them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    Show,
    Rating,
    /// Opens the genres and tags popover.
    Values,
    Year,
    Resolution,
    Clear,
    Sort,
    Order,
}

/// What a toolbar control asked for, carried out after the toolbar is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolAction {
    Sort(usize),
    Show(usize),
    Rating(usize),
    Year(usize),
    Resolution(usize),
    ToggleOrder,
    OpenValues,
    Clear,
}

/// A letter jump's counted answer, for [`LibraryPage::land_from_jump`].
struct JumpResult {
    generation: u64,
    letter: char,
    highlight: bool,
    total: usize,
    descending: bool,
    /// How many of the grid's items sort before the letter.
    result: jellyfin::Result<usize>,
}

/// A fetched page's generation, page number and items.
type PageResult = (u64, usize, jellyfin::Result<QueryResult<BaseItemDto>>);
/// The ids of the grid's items in order, while genres or tags are excluded, and the generation
/// they're for.
type OrderResult = (u64, jellyfin::Result<Vec<String>>);

pub struct LibraryPage {
    title: String,
    client: Client,
    /// Key for the remembered sort and filter.
    view_key: String,
    view: LibraryView,
    base_query: ItemsQuery,
    /// The filters the page always has (a favorites grid's), which the progress filter adds to.
    fixed_filters: Vec<ItemFilter>,
    filter_scope: Option<FilterScope>,
    /// `None` until the first page arrives.
    total: Option<usize>,
    items: Vec<Option<BaseItemDto>>,
    /// Pages asked for, including those still in flight: a row only asks once.
    pages_requested: HashSet<usize>,
    /// Pages whose request failed, waiting for their rows to leave the screen and come back.
    failed_pages: HashSet<usize>,
    /// The pages on screen in the last visible-range report, for the retry above.
    visible_pages: HashSet<usize>,
    /// Bumped when the sort or filter changes, so pages fetched before are dropped.
    generation: u64,
    error: Option<String>,
    /// The pages being fetched.
    requests: Vec<Task<PageResult>>,
    /// While genres or tags are excluded: the ids of the grid's items in order, which pages
    /// are fetched by. `None` until they arrive, and whenever nothing is excluded.
    order: Option<Vec<String>>,
    order_task: Option<Task<OrderResult>>,
    /// The library's genres, tags, ratings and years, while they load.
    values_task: Option<Task<jellyfin::Result<ItemFilterValues>>>,
    /// The count a letter jump needs, while it runs.
    jump: Option<Task<JumpResult>>,
    /// The virtual row key a letter jump scrolls to, consumed by the next poll (`Tx` scroll).
    pending_scroll: Option<String>,
    /// A jump asked for before a `Wake` was stashed, consumed by the next poll that has one.
    pending_jump: Option<(char, bool)>,
    /// The letter a drag along the jump bar is on, while it lasts.
    scrubbing: Option<char>,
    /// Spawn flags for work that needs a `Wake` the current caller doesn't have (see the
    /// module doc): consumed by [`LibraryPage::poll`] once one is stashed.
    pending_load: bool,
    pending_values: bool,
    pending_refresh: bool,
    /// Scroll back to the grid's top at the next poll (a view change from a handler).
    scroll_top_pending: bool,
    /// The app's wake, stashed whenever the page draws or a handler reaches it.
    wake_stash: RefCell<Option<Wake>>,
    /// The `services.user_data` the loaded pages were fetched at.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// Cards per row, from the last view: the keys use the layout the page last showed.
    columns: Cell<usize>,
    /// Laid out for a phone last view: the sort and filters are one row of pills.
    compact: Cell<bool>,
    /// Whether the window drives by touch, from the last view.
    touch: Cell<bool>,
    /// A key moved the cursor since the grid last scrolled: this view's reveal pass.
    reveal_now: Cell<bool>,
    /// Where the grid scroll is, from its scroll-offset observer: the letter bar's
    /// current letter reads it a frame late.
    scroll_live: Live<f32>,
    /// The grid scroll's range, from the same observer, for `page_scroll`.
    scroll_max_live: Live<f32>,
    /// The last `page_scroll` reading, for its delta.
    scroll_prev: std::cell::Cell<crate::layout::PageScroll>,
    sort_index: usize,
    filter_index: usize,
    rating_index: usize,
    year_index: usize,
    resolution_index: usize,
    values: FilterValues,
    /// The library's year keys, offered after "Any year".
    years: Vec<String>,
    value_filters: ValueFilters,
    /// *Add to playlist…* from a card's menu, while it's open.
    add_slot: AddToPlaylistSlot,
}

impl LibraryPage {
    /// A library page for `source`, titled `title`. The client and the watch-data counter
    /// come from `services`; the remembered view from the config. Loads start at the first
    /// poll that has a stashed wake (see the module doc).
    pub fn new(source: Source, title: String, client: &Client, user_data: u64) -> Self {
        let (view_key, base_query, filter_scope, newest) = match source {
            Source::Folder {
                id,
                collection_type,
                newest_first,
            } => {
                let newest = newest_first;
                let (include_item_types, recursive) = match collection_type {
                    Some(CollectionType::Movies) => (vec![BaseItemKind::Movie], true),
                    Some(CollectionType::TvShows) => (vec![BaseItemKind::Series], true),
                    _ => (Vec::new(), false),
                };
                let scope = recursive.then(|| FilterScope {
                    parent_id: id.clone(),
                    item_types: include_item_types.clone(),
                    resolution: collection_type == Some(CollectionType::Movies),
                });
                let query = ItemsQuery {
                    parent_id: Some(id.clone()),
                    include_item_types,
                    recursive,
                    ..Default::default()
                };
                (id, query, scope, newest)
            }
            Source::Favorites { kind } => {
                let query = ItemsQuery {
                    include_item_types: vec![kind],
                    recursive: true,
                    filters: vec![ItemFilter::IsFavorite],
                    ..Default::default()
                };
                (
                    format!("favorites-{}", kind.as_str().unwrap_or_default()),
                    query,
                    None,
                    false,
                )
            }
        };
        // What the page lists whatever the progress filter says.
        let fixed_filters = base_query.filters.clone();
        let base_query = ItemsQuery {
            fields: vec![ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
            limit: Some(PAGE_SIZE as u32),
            ..base_query
        };
        let mut view = Config::load()
            .library_views
            .get(&view_key)
            .cloned()
            .unwrap_or_else(|| LibraryView {
                sort: SORTS[0].0.into(),
                descending: SORTS[0].3,
                filter: FILTERS[0].0.into(),
                ..Default::default()
            });
        view.upgrade();
        if newest {
            // Not saved: the remembered sort is back next time, unless the view changes here.
            view.sort = SORTS[1].0.into();
            view.descending = SORTS[1].3;
        }
        let sort_index = SORTS.iter().position(|(key, ..)| *key == view.sort).unwrap_or(0);
        let filter_index = FILTERS.iter().position(|(key, ..)| *key == view.filter).unwrap_or(0);
        view.filter = FILTERS[filter_index].0.into();
        let resolution_index = view
            .resolution
            .as_ref()
            .and_then(|resolution| RESOLUTIONS.iter().position(|(key, ..)| key == resolution))
            .unwrap_or(0);
        // Until the library's own values arrive, the remembered ones are the only choices.
        let values = FilterValues {
            genres: view.genres.iter().chain(&view.exclude_genres).cloned().collect(),
            tags: view.tags.iter().chain(&view.exclude_tags).cloned().collect(),
            ratings: view.rating.iter().cloned().collect(),
        };
        let years: Vec<String> = view.year.iter().cloned().collect();
        let year_index = usize::from(view.year.is_some());
        let rating_index = usize::from(view.rating.is_some());
        let mut this = Self {
            title,
            client: client.clone(),
            view_key,
            view,
            base_query,
            fixed_filters,
            filter_scope,
            total: None,
            items: Vec::new(),
            pages_requested: HashSet::new(),
            failed_pages: HashSet::new(),
            visible_pages: HashSet::new(),
            generation: 0,
            error: None,
            requests: Vec::new(),
            order: None,
            order_task: None,
            values_task: None,
            jump: None,
            pending_scroll: None,
            pending_jump: None,
            scrubbing: None,
            pending_load: true,
            pending_values: true,
            pending_refresh: false,
            scroll_top_pending: false,
            wake_stash: RefCell::new(None),
            loaded_at: Some(user_data),
            cursor: Cursor::starting_at(GRID_START),
            columns: Cell::new(1),
            compact: Cell::new(false),
            touch: Cell::new(false),
            reveal_now: Cell::new(false),
            scroll_live: Live::new(0.0),
            scroll_max_live: Live::new(0.0),
            scroll_prev: std::cell::Cell::default(),
            sort_index,
            filter_index,
            rating_index,
            year_index,
            resolution_index,
            values,
            years,
            value_filters: ValueFilters::default(),
            add_slot: std::sync::Arc::new(std::sync::Mutex::new(None)),
        };
        this.apply_view();
        this
    }

    /// The stashed wake, if a view or handler has provided one yet.
    fn wake_now(&self) -> Option<Wake> {
        self.wake_stash.borrow().clone()
    }

    fn note_wake(&self, wake: &Wake) {
        *self.wake_stash.borrow_mut() = Some(wake.clone());
    }

    pub(crate) fn value_filters_mut(&mut self) -> &mut ValueFilters {
        &mut self.value_filters
    }

    /// The results of the page's requests, as of this frame, and the deferred work a stashed
    /// wake now allows.
    fn poll_tasks(&mut self, services: &mut Services) -> bool {
        let mut changed = false;
        // A finished task is dropped (which is how it ends); the ones still running stay.
        let mut done = Vec::new();
        let mut pending = Vec::new();
        for mut request in std::mem::take(&mut self.requests) {
            match request.poll() {
                Some(result) => done.push(result),
                None => pending.push(request),
            }
        }
        self.requests = pending;
        for (generation, page, result) in done {
            changed = true;
            if generation != self.generation {
                continue;
            }
            match result {
                Ok(result) => match &self.order {
                    // Fetched by id: the server sorts the page by itself, so each item goes
                    // where the list has it.
                    Some(order) => {
                        let start = page * PAGE_SIZE;
                        let end = (start + PAGE_SIZE).min(order.len());
                        let at: HashMap<&str, usize> = order[start.min(end)..end]
                            .iter()
                            .enumerate()
                            .map(|(offset, id)| (id.as_str(), start + offset))
                            .collect();
                        for item in result.items {
                            if let Some(&index) = at.get(item.id.as_str()) {
                                self.items[index] = Some(item);
                            }
                        }
                    }
                    None => {
                        let total = result.total_record_count as usize;
                        self.total = Some(total);
                        // The server's count sizes the slot vec; cap it so a bogus count
                        // from a broken server can't force a multi-GB allocation.
                        self.items.resize(total.min(1_000_000), None);
                        let start = page * PAGE_SIZE;
                        for (offset, item) in result.items.into_iter().enumerate() {
                            if let Some(slot) = self.items.get_mut(start + offset) {
                                *slot = Some(item);
                            }
                        }
                    }
                },
                Err(err) => {
                    // Asked for again when the rows scroll back into view (`note_visible_rows`),
                    // rather than every frame while they stay on screen.
                    self.pages_requested.remove(&page);
                    self.failed_pages.insert(page);
                    let message = services.handle_error(&err);
                    tracing::warn!(page, "{message}");
                    self.error = Some(message);
                }
            }
        }
        if let Some((generation, result)) = self.order_task.as_mut().and_then(Task::poll) {
            self.order_task = None;
            changed = true;
            if generation == self.generation {
                match result {
                    Ok(order) => self.apply_order(order, self.wake_now().as_ref()),
                    Err(err) => {
                        let message = services.handle_error(&err);
                        tracing::warn!("couldn't list the library's items: {message}");
                        self.error = Some(message);
                    }
                }
            }
        }
        if let Some(result) = self.values_task.as_mut().and_then(Task::poll) {
            self.values_task = None;
            changed = true;
            match result {
                Ok(values) => self.apply_filter_values(values),
                Err(err) => tracing::warn!("couldn't load the library's genres and years: {err}"),
            }
        }
        if let Some(jump) = self.jump.as_mut().and_then(Task::poll) {
            self.jump = None;
            changed = true;
            self.land_from_jump(jump);
        }
        changed
    }

    /// Fills the genres, tags and ratings and the year menu with the values found in the
    /// library. A remembered choice the library no longer has stays listed, so what's applied
    /// is still shown.
    fn apply_filter_values(&mut self, values: ItemFilterValues) {
        let with_chosen = |mut found: Vec<String>, chosen: &[String]| {
            let missing: Vec<String> = chosen.iter().filter(|c| !found.contains(c)).cloned().collect();
            if !missing.is_empty() {
                found.extend(missing);
                found.sort_by_key(|value| value.to_lowercase());
            }
            found
        };
        let chosen_genres: Vec<String> = self
            .view
            .genres
            .iter()
            .chain(&self.view.exclude_genres)
            .cloned()
            .collect();
        let chosen_tags: Vec<String> = self.view.tags.iter().chain(&self.view.exclude_tags).cloned().collect();
        let chosen_rating: Vec<String> = self.view.rating.iter().cloned().collect();
        self.values = FilterValues {
            genres: with_chosen(values.genres, &chosen_genres),
            tags: with_chosen(values.tags, &chosen_tags),
            ratings: with_chosen(values.official_ratings, &chosen_rating),
        };
        self.rating_index = self
            .view
            .rating
            .as_ref()
            .and_then(|rating| self.values.ratings.iter().position(|value| value == rating))
            .map_or(0, |index| index + 1);
        let mut years = year_choices(&values.years);
        if let Some(year) = &self.view.year
            && !years.contains(year)
        {
            years.push(year.clone());
        }
        self.year_index = self
            .view
            .year
            .as_ref()
            .and_then(|year| years.iter().position(|value| value == year))
            .map_or(0, |index| index + 1);
        self.years = years;
    }

    fn load_filter_values(&mut self, wake: &Wake) {
        let Some(scope) = &self.filter_scope else {
            return;
        };
        let (client, parent_id, item_types) = (self.client.clone(), scope.parent_id.clone(), scope.item_types.clone());
        self.values_task = Some(Task::spawn(wake, async move {
            client.item_filter_values(&parent_id, &item_types).await
        }));
    }

    /// Puts the sort and filter into the query.
    fn apply_view(&mut self) {
        let sort = SORTS
            .iter()
            .find(|(key, ..)| *key == self.view.sort)
            .unwrap_or(&SORTS[0]);
        // Ties (same date, rating…) fall back to the name.
        self.base_query.sort_by = vec![sort.2, ItemSortBy::SortName];
        self.base_query.sort_order = Some(if self.view.descending {
            SortOrder::Descending
        } else {
            SortOrder::Ascending
        });
        let filter = FILTERS
            .iter()
            .find(|(key, ..)| *key == self.view.filter)
            .unwrap_or(&FILTERS[0]);
        self.base_query.filters = self.fixed_filters.iter().copied().chain(filter.2).collect();
        let Some(scope) = &self.filter_scope else {
            return;
        };
        // The server matches any of the genres given; the rest are intersected in `order`.
        self.base_query.genres = self.view.genres.iter().take(1).cloned().collect();
        self.base_query.tags = self.view.tags.iter().take(1).cloned().collect();
        self.base_query.official_ratings = self.view.rating.iter().cloned().collect();
        self.base_query.years = self.view.year.as_deref().map(years_of).unwrap_or_default();
        let resolution = RESOLUTIONS
            .iter()
            .find(|(key, ..)| scope.resolution && self.view.resolution.as_deref() == Some(key))
            .unwrap_or(&RESOLUTIONS[0]);
        (self.base_query.min_width, self.base_query.max_width) = (resolution.2, resolution.3);
    }

    /// Whether anything is filtered out (the sort aside).
    fn filtered(&self) -> bool {
        self.view.filter != FILTERS[0].0
            || !self.view.genres.is_empty()
            || !self.view.tags.is_empty()
            || !self.view.exclude_genres.is_empty()
            || !self.view.exclude_tags.is_empty()
            || self.view.rating.is_some()
            || self.view.year.is_some()
            || self.view.resolution.is_some()
    }

    /// Whether genres or tags are excluded, or several genres or tags required (the server
    /// matches any of them, we need all), so the grid goes by [`Self::order`].
    fn ordered(&self) -> bool {
        self.filter_scope.is_some()
            && (self.view.genres.len() > 1
                || self.view.tags.len() > 1
                || !(self.view.exclude_genres.is_empty() && self.view.exclude_tags.is_empty()))
    }

    /// Loads the grid from the top: its first page, or first the order it's fetched by.
    fn load(&mut self, wake: &Wake) {
        if self.ordered() {
            self.request_order(wake);
        } else {
            self.request_page(0, wake);
        }
    }

    /// Lists the ids of the grid's items while genres or tags are excluded: every item the
    /// other filters leave, in the grid's order, less those with an excluded value.
    fn request_order(&mut self, wake: &Wake) {
        let client = self.client.clone();
        let query = ItemsQuery {
            fields: Vec::new(),
            start_index: None,
            limit: None,
            lean: true,
            ..self.base_query.clone()
        };
        let (genres, tags) = (self.view.exclude_genres.clone(), self.view.exclude_tags.clone());
        let required: Vec<(Vec<String>, Vec<String>)> = (self.view.genres.iter().skip(1))
            .map(|genre| (vec![genre.clone()], Vec::new()))
            .chain(self.view.tags.iter().skip(1).map(|tag| (Vec::new(), vec![tag.clone()])))
            .collect();
        let generation = self.generation;
        self.order_task = Some(Task::spawn(wake, async move {
            (generation, order(&client, query, required, genres, tags).await)
        }));
    }

    /// The order arrived: the grid is that long, and the pages already shown are fetched again
    /// from it (all of them after a watch-data refresh, else the first).
    fn apply_order(&mut self, order: Vec<String>, wake: Option<&Wake>) {
        self.total = Some(order.len());
        self.items.resize(order.len(), None);
        self.order = Some(order);
        let mut pages: Vec<usize> = self.pages_requested.drain().collect();
        if pages.is_empty() {
            pages.push(0);
        }
        self.failed_pages.clear();
        self.requests.clear();
        match wake {
            Some(wake) => {
                for page in pages {
                    self.request_page(page, wake);
                }
            }
            None => {
                self.pages_requested.extend(pages);
                self.pending_load = true;
            }
        }
    }

    /// The sort or filter changed: remember it and load the grid again from the top.
    fn change_view(&mut self, wake: Option<&Wake>) {
        let mut config = Config::load();
        config.library_views.insert(self.view_key.clone(), self.view.clone());
        if let Err(err) = config.save() {
            tracing::warn!("failed to save config: {err:#}");
        }
        self.apply_view();
        self.generation += 1;
        self.total = None;
        self.items.clear();
        self.pages_requested.clear();
        self.failed_pages.clear();
        self.visible_pages.clear();
        self.requests.clear();
        self.order = None;
        self.order_task = None;
        self.jump = None;
        self.pending_scroll = None;
        self.error = None;
        // Changed from the toolbar, the cursor stays there; otherwise it starts on the grid.
        if self
            .cursor
            .selected()
            .is_none_or(|position| position.section != TOOLBAR)
        {
            self.cursor = Cursor::starting_at(GRID_START);
        }
        self.scroll_top_pending = true;
        match wake {
            Some(wake) => self.load(wake),
            None => self.pending_load = true,
        }
    }

    /// The letter bar shows while sorted by name, where names starting with a letter are
    /// together.
    fn letters_shown(&self) -> bool {
        self.view.sort == SORTS[0].0 && self.total.is_some_and(|total| total > 0)
    }

    /// Scrolls to the first name starting with `letter`. Its index is the number of names
    /// before it (after it, descending), which the server counts with the grid's filters.
    /// From the keyboard, the highlight moves there too (`highlight`: the caller keeps the
    /// cursor there). With no wake yet, the jump waits for the next poll that has one.
    fn jump_to(&mut self, letter: char, highlight: bool, wake: Option<&Wake>) {
        let Some(total) = self.total else {
            return;
        };
        let descending = self.view.descending;
        let bound = match jump_target(letter, descending) {
            Jump::Top => return self.land(0, highlight),
            Jump::Bottom => return self.land(total.saturating_sub(1), highlight),
            Jump::After(bound) => bound,
        };
        let Some(wake) = wake else {
            self.pending_jump = Some((letter, highlight));
            return;
        };
        // Excluding, the server's count would include the excluded items: the names before
        // the letter are listed and those in the grid counted.
        let kept: Option<HashSet<String>> = self.order.as_ref().map(|order| order.iter().cloned().collect());
        let query = ItemsQuery {
            name_less_than: Some(bound.to_string()),
            start_index: None,
            limit: if kept.is_some() { None } else { Some(0) },
            fields: Vec::new(),
            lean: true,
            ..self.base_query.clone()
        };
        let client = self.client.clone();
        let generation = self.generation;
        self.jump = Some(Task::spawn(wake, async move {
            let result = client.items(&query).await.map(|result| match &kept {
                Some(kept) => result.items.iter().filter(|item| kept.contains(&item.id)).count(),
                None => result.total_record_count as usize,
            });
            JumpResult {
                generation,
                letter,
                highlight,
                total,
                descending,
                result,
            }
        }));
    }

    fn land_from_jump(&mut self, jump: JumpResult) {
        if jump.generation != self.generation {
            return;
        }
        match jump.result {
            Ok(before) => {
                let index = if jump.descending {
                    jump.total.saturating_sub(before)
                } else {
                    before
                };
                self.land(index.min(jump.total.saturating_sub(1)), jump.highlight);
            }
            Err(err) => tracing::warn!("couldn't find where {} starts: {err}", jump.letter),
        }
    }

    fn land(&mut self, index: usize, highlight: bool) {
        let columns = self.columns.get().max(1);
        self.pending_scroll = Some(row_key(index / columns));
        if highlight {
            self.cursor.show_at(Position { section: GRID, index });
        }
    }

    /// A control's action, after the toolbar row is drawn: the view's change, or what the
    /// buttons do.
    fn apply_tool(&mut self, action: ToolAction, wake: Option<&Wake>) {
        match action {
            ToolAction::Sort(index) => {
                let Some(sort) = SORTS.get(index) else {
                    return;
                };
                if self.view.sort == sort.0 {
                    return;
                }
                self.view.sort = sort.0.into();
                self.view.descending = sort.3;
                self.sort_index = index;
                self.change_view(wake);
            }
            ToolAction::Show(index) => {
                let Some(filter) = FILTERS.get(index) else {
                    return;
                };
                if self.view.filter == filter.0 {
                    return;
                }
                self.view.filter = filter.0.into();
                self.filter_index = index;
                self.change_view(wake);
            }
            ToolAction::Rating(index) => {
                let rating = chosen(&self.values.ratings, index as i32);
                if self.view.rating == rating {
                    return;
                }
                self.view.rating = rating;
                self.rating_index = index;
                self.change_view(wake);
            }
            ToolAction::Year(index) => {
                let year = chosen(&self.years, index as i32);
                if self.view.year == year {
                    return;
                }
                self.view.year = year;
                self.year_index = index;
                self.change_view(wake);
            }
            ToolAction::Resolution(index) => {
                let Some(resolution) = RESOLUTIONS.get(index) else {
                    return;
                };
                let chosen = (index > 0).then(|| resolution.0.to_owned());
                if self.view.resolution == chosen {
                    return;
                }
                self.view.resolution = chosen;
                self.resolution_index = index;
                self.change_view(wake);
            }
            ToolAction::ToggleOrder => {
                self.view.descending = !self.view.descending;
                self.change_view(wake);
            }
            // A phone's and Spotlight's genres and tags open the popover (a sheet with touch).
            ToolAction::OpenValues => self.value_filters.toggle(self.touch.get()),
            ToolAction::Clear => self.clear_filters(wake),
        }
    }

    /// Enter on a toolbar control: a picker steps to its next choice, wrapping round.
    fn step(&mut self, tool: Tool, wake: Option<&Wake>) {
        let action = match tool {
            Tool::Sort => ToolAction::Sort((self.sort_index + 1) % SORTS.len()),
            Tool::Show => ToolAction::Show((self.filter_index + 1) % FILTERS.len()),
            Tool::Rating => ToolAction::Rating((self.rating_index + 1) % (self.values.ratings.len() + 1)),
            Tool::Year => ToolAction::Year((self.year_index + 1) % (self.years.len() + 1)),
            Tool::Resolution => ToolAction::Resolution((self.resolution_index + 1) % RESOLUTIONS.len()),
            Tool::Order => ToolAction::ToggleOrder,
            Tool::Values => {
                self.value_filters.open(self.touch.get());
                return;
            }
            Tool::Clear if !self.filtered() => return,
            Tool::Clear => ToolAction::Clear,
        };
        self.apply_tool(action, wake);
    }

    fn clear_filters(&mut self, wake: Option<&Wake>) {
        self.view.filter = FILTERS[0].0.into();
        self.filter_index = 0;
        (self.view.year, self.year_index) = (None, 0);
        (self.view.rating, self.rating_index) = (None, 0);
        (self.view.resolution, self.resolution_index) = (None, 0);
        self.view.genres.clear();
        self.view.tags.clear();
        self.view.exclude_genres.clear();
        self.view.exclude_tags.clear();
        self.change_view(wake);
        // The Clear button is gone now; from the keyboard, land on the control before it.
        if let Some(position) = self.cursor.selected()
            && position.section == TOOLBAR
        {
            let last = self.tools().len().saturating_sub(1);
            self.cursor.show_at(Position {
                section: TOOLBAR,
                index: position.index.min(last),
            });
        }
    }

    /// Re-fetches the pages already loaded (e.g. for new watched badges), keeping the current
    /// items on screen until the new ones arrive.
    fn refresh(&mut self, wake: &Wake) {
        // Ordered, the order may have changed too (a watched filter): it comes first, and
        // brings the pages with it (`apply_order`).
        if self.order.is_some() {
            self.requests.clear();
            self.request_order(wake);
            return;
        }
        let pages: Vec<usize> = self.pages_requested.drain().collect();
        self.failed_pages.clear();
        // Requests still running were fetched with the old watch data: let the new ones
        // replace them rather than race them.
        self.requests.clear();
        for page in pages {
            self.request_page(page, wake);
        }
    }

    fn retry(&mut self, wake: Option<&Wake>) {
        self.error = None;
        self.pages_requested.clear();
        self.failed_pages.clear();
        self.requests.clear();
        match wake {
            Some(wake) if self.order.is_some() => self.request_page(0, wake),
            Some(wake) => self.load(wake),
            None => self.pending_load = true,
        }
    }

    fn request_page(&mut self, page: usize, wake: &Wake) {
        if !self.pages_requested.insert(page) {
            return;
        }
        let query = match &self.order {
            Some(order) => {
                let start = (page * PAGE_SIZE).min(order.len());
                let end = (start + PAGE_SIZE).min(order.len());
                // No ids would ask for every item.
                if start == end {
                    return;
                }
                ItemsQuery {
                    ids: order[start..end].to_vec(),
                    start_index: None,
                    limit: None,
                    ..self.base_query.clone()
                }
            }
            // Ordered, pages wait for the order.
            None if self.ordered() => {
                self.pages_requested.remove(&page);
                return;
            }
            None => ItemsQuery {
                start_index: Some((page * PAGE_SIZE) as u32),
                ..self.base_query.clone()
            },
        };
        let client = self.client.clone();
        let generation = self.generation;
        self.requests.push(Task::spawn(wake, async move {
            (generation, page, client.items(&query).await)
        }));
    }

    /// The toolbar's controls shown now, in the cursor's left-to-right order. Spotlight has
    /// the filters from the left and the sort and its order at the row's right end; a phone
    /// has the sort first (the one used most), then its order, then the filters, all in one
    /// row that scrolls sideways. `compact` is the last view's layout.
    fn tools(&self) -> Vec<Tool> {
        let mut filters: Vec<Tool> = self
            .filter_tools()
            .into_iter()
            .filter(|tool| *tool != Tool::Clear || self.filtered())
            .collect();
        if self.compact.get() {
            let mut tools = vec![Tool::Sort, Tool::Order];
            tools.append(&mut filters);
            return tools;
        }
        filters.extend([Tool::Sort, Tool::Order]);
        filters
    }

    /// The filters this library offers, and *Clear filters* after them.
    fn filter_tools(&self) -> Vec<Tool> {
        let mut tools = vec![Tool::Show];
        if let Some(scope) = &self.filter_scope {
            if !self.values.ratings.is_empty() {
                tools.push(Tool::Rating);
            }
            if !(self.values.genres.is_empty() && self.values.tags.is_empty()) {
                tools.push(Tool::Values);
            }
            if !self.years.is_empty() {
                tools.push(Tool::Year);
            }
            if scope.resolution {
                tools.push(Tool::Resolution);
            }
        }
        tools.push(Tool::Clear);
        tools
    }

    /// A pill tap in the genres/tags popover: cycle the value and reload the grid behind it.
    pub(crate) fn apply_value_cycle(&mut self, kind: ValueKind, value: &str, release: bool, wake: &Wake) {
        self.note_wake(wake);
        if value_filters::apply_cycle(&mut self.view, kind, value, release) {
            self.value_filters.highlight(kind, value, &self.values);
            self.change_view(Some(wake));
        }
    }

    /// Enter in the popover's search box: cycle the highlighted pill.
    pub(crate) fn cycle_highlighted_value(&mut self, wake: &Wake) {
        self.note_wake(wake);
        let Some((kind, value)) = self.value_filters.highlighted_entry(&self.values) else {
            return;
        };
        value_filters::cycle(&mut self.view, kind, &value);
        self.change_view(Some(wake));
    }

    /// The rows now visible (from the grid's `on_visible_rows`): ask for their missing pages,
    /// retrying a failed page whose rows left the screen (`visible_pages`) and came back.
    fn note_visible_rows(&mut self, range: Range<usize>, wake: &Wake) {
        let columns = self.columns.get().max(1);
        let total = self.total.unwrap_or(0);
        let previous = std::mem::take(&mut self.visible_pages);
        if total == 0 {
            return;
        }
        let start = (range.start * columns).min(total);
        let end = (range.end * columns).min(total);
        let first_page = start / PAGE_SIZE;
        let last_page = (end.saturating_sub(1)) / PAGE_SIZE;
        for page in first_page..=last_page {
            self.visible_pages.insert(page);
            let page_start = page * PAGE_SIZE;
            let page_end = (page_start + PAGE_SIZE).min(total);
            let missing = self.items[page_start..page_end].iter().any(|slot| slot.is_none());
            if !missing {
                continue;
            }
            if self.failed_pages.contains(&page) && previous.contains(&page) {
                continue;
            }
            self.failed_pages.remove(&page);
            self.request_page(page, wake);
        }
    }

    /// The drag along the jump bar reached `letter`: jump there once per letter passed.
    fn scrub_to(&mut self, letter: char, wake: &Wake) {
        self.note_wake(wake);
        if self.scrubbing != Some(letter) {
            self.scrubbing = Some(letter);
            self.jump_to(letter, false, Some(wake));
        }
    }

    /// The letter of the first row in view (the first whose cards are at least half on
    /// screen), by its first card's name; `None` until that card has arrived. The header's
    /// height is estimated ([`LibraryPage::header_h_est`]) and the offset an observer's,
    /// a frame late.
    fn current_letter(&self, card_height: f32, pitch: f32) -> Option<char> {
        let offset = self.scroll_live.get();
        let row = ((offset - self.header_h_est() - card_height / 2.) / pitch)
            .ceil()
            .max(0.) as usize;
        let item = self.items.get(row * self.columns.get().max(1))?.as_ref()?;
        Some(letter_of(&item.name))
    }

    /// The header's height, estimated from its pieces (the egui version measured it): the
    /// bar's room and its padding, the title's line, the gaps, the pills' row, and the gap
    /// above the rows. Only the letter bar's current letter reads it.
    fn header_h_est(&self) -> f32 {
        if self.compact.get() {
            layout::PHONE_TOP_H + 8. + 44. + 16. + 44. + 16.
        } else {
            layout::SPOTLIGHT_BAR_H + 16. + 44. + TITLE_GAP + pill::CONTROL_H + PILLS_GAP
        }
    }

    /// The bar's top (page-local: the shell's 56-point bar sits above the page, and the
    /// room is measured from the window's top), its height, and the letter spacing, shared
    /// by the bar and its scrub bubble.
    fn letter_metrics(&self, win_h: f32) -> (f32, f32, f32) {
        let room_top = if self.compact.get() {
            layout::PHONE_TOP_H
        } else {
            layout::SPOTLIGHT_BAR_H
        };
        let avail_h = (win_h - room_top).max(0.);
        let count = LETTERS.chars().count() as f32;
        let gap = ((avail_h - LETTER_LINE * count) / (count - 1.)).clamp(0., LETTER_GAP_MAX);
        ((room_top - 56.).max(0.), avail_h, gap)
    }

    /// Spotlight's title and pills row, with the sort at its right end when the row fits
    /// (estimated widths), wrapped otherwise. The genres/tags popover hangs from its pill.
    fn header(&self, s: &State, cx: &mut Cx<State>, tokens: &Tokens, scale: f32, win_w: f32) -> El {
        let tools = self.tools();
        let total = self.total;
        let mut title_row = row()
            .key("library-title-row")
            .px(SPOTLIGHT_PADDING)
            .gap(0.0)
            .align(rune::Align::Start)
            .child(label::page_title(self.title.clone(), tokens));
        if let Some(total) = total {
            // On the title's baseline, as a line of type would set it, not at its middle:
            // estimated from the two sizes (34 against `sm`).
            let drop: f32 = ((34.0 - text_style::SM * scale) * 0.75).max(0.0);
            title_row = title_row.child(el().w(12.0)).child(
                col()
                    .key("library-count")
                    .gap(0.0)
                    .child(el().h(drop))
                    .child(label::muted(item_count(total), tokens, scale)),
            );
        }
        let split = tools.iter().position(|tool| *tool == Tool::Sort).unwrap_or(tools.len());
        let mut left: Vec<El> = Vec::new();
        let mut right: Vec<El> = Vec::new();
        let mut width = 2. * SPOTLIGHT_PADDING;
        for (index, tool) in tools.iter().enumerate() {
            let selected = self.cursor.is_selected(TOOLBAR, index);
            let (el, w) = self.pill_tool(*tool, selected, tokens, scale);
            width += w + 8.;
            if index < split {
                left.push(el);
            } else {
                right.push(el);
            }
        }
        let mut pills_row = row()
            .key("library-pills")
            .w_full()
            .px(SPOTLIGHT_PADDING)
            .gap(8.0)
            .center_y();
        if width <= win_w {
            for el in left {
                pills_row = pills_row.child(el);
            }
            pills_row = pills_row.child(el().key("library-pills-spacer").grow(1.0));
            for el in right {
                pills_row = pills_row.child(el);
            }
        } else {
            pills_row = pills_row.flex_wrap();
            for el in left.into_iter().chain(right) {
                pills_row = pills_row.child(el);
            }
        }
        col()
            .key("library-header")
            .w_full()
            .gap(0.0)
            .child(title_row)
            .child(el().h(TITLE_GAP))
            .child(pills_row)
            .child(self.value_filters.view(
                "library-values-pill",
                &self.values,
                &self.view,
                tokens,
                scale,
                self.touch.get(),
                s,
                cx,
            ))
    }

    /// A phone's controls: the library's name at 34 with the item count on its baseline, then
    /// one row of pills that scrolls sideways: the sort and its order first, then the filters
    /// (and *Clear filters* while something is filtered). The genres and tags open their
    /// sheet from their pill, as every menu does on a phone.
    fn phone_header(&self, s: &State, cx: &mut Cx<State>, tokens: &Tokens, scale: f32, size: layout::Size) -> El {
        let side = layout::side(size);
        let tools = self.tools();
        let mut pills: Vec<El> = Vec::new();
        for (index, tool) in tools.iter().enumerate() {
            let selected = self.cursor.is_selected(TOOLBAR, index);
            let (el, _w) = self.pill_tool(*tool, selected, tokens, scale);
            pills.push(el);
        }
        let mut title_row = row()
            .key("library-title-row")
            .px(side)
            .gap(0.0)
            .align(rune::Align::Start)
            .child(label::page_title(self.title.clone(), tokens));
        if let Some(total) = self.total {
            let drop: f32 = ((34.0 - text_style::SM * scale) * 0.75).max(0.0);
            title_row = title_row.child(el().w(12.0)).child(
                col()
                    .key("library-count")
                    .gap(0.0)
                    .child(el().h(drop))
                    .child(label::muted(item_count(total), tokens, scale)),
            );
        }
        col()
            .key("library-header")
            .w_full()
            .gap(0.0)
            .child(title_row)
            .child(el().h(16.0))
            .child(shelf::row("library_phone_tools", 8.0, side, pills))
            .child(self.value_filters.view(
                "library-values-pill",
                &self.values,
                &self.view,
                tokens,
                scale,
                self.touch.get(),
                s,
                cx,
            ))
    }

    /// One of the toolbar's controls, and about how wide it draws (for the desktop row's fit
    /// estimate). A pill that filters is `brand` while its filter is on; the sort never is.
    /// `selected` is the page's cursor on it.
    fn pill_tool(&self, tool: Tool, selected: bool, tokens: &Tokens, scale: f32) -> (El, f32) {
        let view = &self.view;
        match tool {
            Tool::Sort => {
                let labels: Vec<String> = SORTS.iter().map(|(_, label, ..)| label()).collect();
                let pill = Pill::new("library_sort", tr!("library-filter-sort"), labels, self.sort_index);
                pill.show(selected, tokens, scale, move |s: &mut State, index: usize| {
                    s.library_tool_pick(Tool::Sort, index)
                })
            }
            Tool::Show => {
                let labels: Vec<String> = FILTERS.iter().map(|(_, label, ..)| label()).collect();
                let pill = Pill::new(
                    "library_show",
                    tr!("library-filter-progress"),
                    labels,
                    self.filter_index,
                )
                .filtering(self.filter_index > 0);
                pill.show(selected, tokens, scale, move |s: &mut State, index: usize| {
                    s.library_tool_pick(Tool::Show, index)
                })
            }
            Tool::Rating => {
                let mut labels = vec![tr!("library-any-rating")];
                labels.extend(self.values.ratings.iter().cloned());
                let pill = Pill::new(
                    "library_rating",
                    tr!("library-filter-rating"),
                    labels,
                    self.rating_index,
                )
                .filtering(view.rating.is_some());
                pill.show(selected, tokens, scale, move |s: &mut State, index: usize| {
                    s.library_tool_pick(Tool::Rating, index)
                })
            }
            Tool::Year => {
                let mut labels = vec![tr!("library-any-year")];
                labels.extend(self.years.iter().cloned());
                let pill = Pill::new("library_year", tr!("library-filter-year"), labels, self.year_index)
                    .filtering(view.year.is_some());
                pill.show(selected, tokens, scale, move |s: &mut State, index: usize| {
                    s.library_tool_pick(Tool::Year, index)
                })
            }
            Tool::Resolution => {
                let labels: Vec<String> = RESOLUTIONS.iter().map(|(_, label, ..)| label()).collect();
                let pill = Pill::new(
                    "library_resolution",
                    tr!("library-filter-resolution"),
                    labels,
                    self.resolution_index,
                )
                .filtering(self.resolution_index > 0);
                pill.show(selected, tokens, scale, move |s: &mut State, index: usize| {
                    s.library_tool_pick(Tool::Resolution, index)
                })
            }
            Tool::Values => {
                let label = value_filters::summary(view);
                let name = tr!("library-filter-values");
                let on = value_filters::chosen_count(view) > 0;
                // At least as wide as its name, so a short value doesn't pull the pills after
                // it in.
                let min_width = pill::control_width(&name, true, scale);
                let width = pill::control_width(&label, true, scale).max(min_width);
                let el = pill::control_with(
                    &label,
                    &name,
                    Some(&label),
                    on,
                    true,
                    selected,
                    pill::Options {
                        min_width: Some(min_width),
                        ..Default::default()
                    },
                    tokens,
                    scale,
                )
                .key("library-values-pill")
                .on_press(|s: &mut State| s.library_toggle_values());
                (el, width)
            }
            Tool::Clear => {
                let label = tr!("library-filter-clear");
                let width = pill::text_width(&label, text_style::SM * scale) + 8.;
                let mut wrap = el().key("library-clear").h(pill::CONTROL_H).center().child(
                    button::text_button(&label, self.filtered(), tokens, scale)
                        .on_press(|s: &mut State| s.library_clear_filters()),
                );
                if selected {
                    wrap = wrap.child(
                        focus::ring_el(
                            width,
                            pill::CONTROL_H,
                            pill::CONTROL_H / 2.,
                            focus::Place::Outside,
                            tokens,
                        )
                        .absolute(-focus::GAP, -focus::GAP),
                    );
                }
                (wrap, width)
            }
            Tool::Order => {
                let icon = if self.view.descending {
                    GLYPH_ARROW_DOWN
                } else {
                    GLYPH_ARROW_UP
                };
                let tooltip = if self.view.sort == "random" {
                    tr!("library-shuffle-again")
                } else if self.view.descending {
                    tr!("library-sort-ascending")
                } else {
                    tr!("library-sort-descending")
                };
                let mut wrap = el()
                    .key("library-order")
                    .size(ORDER_BUTTON, ORDER_BUTTON)
                    .center()
                    .child(
                        round_button::icon_button(
                            icon,
                            &tooltip,
                            ORDER_BUTTON,
                            20.,
                            None,
                            false,
                            true,
                            None,
                            tokens,
                            scale,
                        )
                        .on_press(|s: &mut State| s.library_toggle_order()),
                    );
                if selected {
                    wrap = wrap.child(
                        focus::ring_el(
                            ORDER_BUTTON,
                            ORDER_BUTTON,
                            ORDER_BUTTON / 2.,
                            focus::Place::Outside,
                            tokens,
                        )
                        .absolute(-focus::GAP, -focus::GAP),
                    );
                }
                (wrap, ORDER_BUTTON)
            }
        }
    }

    /// The jump bar: the letters in `ink_muted`, `current` (the first row's) in `brand`, and
    /// an `inset_hover` pill under the pointer. A click on a letter jumps there; a drag along
    /// the bar scrubs through them (the bubble is [`LibraryPage::scrub_bubble`]).
    fn letter_bar(&self, tokens: &Tokens, current: Option<char>, win_w: f32, win_h: f32) -> El {
        let compact = self.compact.get();
        let bar_w = if compact { COMPACT_LETTERS_ROOM } else { LETTER_BAR_W };
        let x = win_w
            - bar_w
            - if compact {
                0.
            } else {
                SPOTLIGHT_LETTERS_EDGE + SCROLL_ROOM
            };
        let (room_top, avail_h, gap) = self.letter_metrics(win_h);
        let mut bar = col()
            .key("library-letters")
            .absolute(x, room_top)
            .w(bar_w)
            .h(avail_h)
            .gap(0.0);
        for (index, letter) in LETTERS.chars().enumerate() {
            if index > 0 {
                bar = bar.child(el().h(gap));
            }
            let is_current = self
                .scrubbing
                .map_or(current == Some(letter), |scrubbed| scrubbed == letter);
            let (color, size) = match is_current {
                true => (tokens.brand, if compact { 11. } else { 13. }),
                false => (tokens.ink_muted, if compact { 10. } else { 11. }),
            };
            bar = bar.child(
                el().key(format!("library-letter-{letter}"))
                    .w_full()
                    .h(LETTER_LINE)
                    .radius(LETTER_LINE / 2.)
                    .hover(tokens.inset_hover)
                    .center()
                    .on_press(move |s: &mut State| s.library_jump_letter(letter))
                    .child(
                        text(letter.to_string())
                            .key("library-letter-text")
                            .font(fixed_size(size))
                            .color(color),
                    ),
            );
        }
        bar.on_drag(move |s: &mut State, drag: &mut rune::Drag, _tx: &mut Tx| {
            let pitch = LETTER_LINE + gap;
            let index = ((drag.y - LETTER_LINE / 2.) / pitch).round().clamp(0., 26.) as usize;
            if let Some(letter) = LETTERS.chars().nth(index) {
                s.library_scrub(letter);
            }
        })
        .on_drag_end(|s: &mut State, _outcome: rune::DragOutcome, _tx: &mut Tx| s.library_scrub_end())
    }

    /// The `brand` bubble showing the letter a drag along the bar is on, beside the bar at
    /// that letter's height (kept on screen), while it lasts.
    fn scrub_bubble(&self, tokens: &Tokens, scale: f32, win_w: f32, win_h: f32) -> El {
        let Some(letter) = self.scrubbing else {
            return el().key("library-scrub-bubble-none");
        };
        let compact = self.compact.get();
        let bar_w = if compact { COMPACT_LETTERS_ROOM } else { LETTER_BAR_W };
        let bar_x = win_w
            - bar_w
            - if compact {
                0.
            } else {
                SPOTLIGHT_LETTERS_EDGE + SCROLL_ROOM
            };
        let (room_top, avail_h, gap) = self.letter_metrics(win_h);
        let index = LETTERS.chars().position(|l| l == letter).unwrap_or(0) as f32;
        let radius = SCRUB_BUBBLE / 2.;
        let center_y = (room_top + index * (LETTER_LINE + gap) + LETTER_LINE / 2.)
            .clamp(room_top + radius, room_top + avail_h - radius);
        el().key("library-scrub-bubble")
            .absolute(bar_x - SCRUB_BUBBLE_GAP - SCRUB_BUBBLE, center_y - radius)
            .size(SCRUB_BUBBLE, SCRUB_BUBBLE)
            .radius(radius)
            .fill(tokens.brand)
            .center()
            .child(
                text(letter.to_string())
                    .font(text_style::style("2xl", scale))
                    .color(tokens.brand_foreground),
            )
    }
}

impl Page for LibraryPage {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn page_scroll(&self) -> Option<crate::layout::PageScroll> {
        let note = crate::layout::PageScroll::note(
            self.scroll_prev.get(),
            self.scroll_live.get(),
            self.scroll_max_live.get(),
        );
        self.scroll_prev.set(note);
        Some(note)
    }

    fn as_library(&self) -> Option<&LibraryPage> {
        Some(self)
    }

    fn as_library_mut(&mut self) -> Option<&mut LibraryPage> {
        Some(self)
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let size = s.layout_size(cx);
        let compact = layout::compact(size);
        let touch = cx.touch_controls();
        self.compact.set(compact);
        self.touch.set(touch);
        self.note_wake(&s.wake());
        let (win_w, win_h) = cx.window_size();

        let letters = self.letters_shown();
        let padding = if compact { layout::side(size) } else { SPOTLIGHT_PADDING };
        let gap = if compact { COMPACT_CARD_GAP } else { SPOTLIGHT_GAP };
        // The cards grow to fill the row: on a phone three across with the letter bar in its
        // right margin, in Spotlight as many as sit near the poster width its window asks for.
        // Spotlight keeps the letter bar and the scroll bar's room out of the grid, so the
        // columns don't change as the sort hides the letters.
        let (columns, card_scale) = if compact {
            let letters_room = if letters { COMPACT_LETTERS_ROOM } else { 0. };
            touch_columns(win_w - letters_room, padding, COMPACT_CARD_MIN_W, gap)
        } else {
            let bar = LETTER_BAR_W + 8. + SPOTLIGHT_LETTERS_EDGE + SCROLL_ROOM;
            spotlight_columns(win_w - bar - padding - SPOTLIGHT_RIGHT, win_w)
        };
        self.columns.set(columns);
        let card_height = POSTER_H * card_scale + card::text_height(card_scale);
        let pitch = card_height + gap;

        let header = if compact {
            self.phone_header(s, cx, &tokens, scale, size)
        } else {
            self.header(s, cx, &tokens, scale, win_w)
        };
        // Spotlight's title and pills are the top of the grid's scroll, below the floating
        // bar's room: they go away with the page, so no band is left under a bar that slid
        // away. A phone's too, so its frame rides the page. A page with nothing to scroll
        // keeps them at the top.
        let scrolls_header = self.total.is_some_and(|total| total > 0);
        let animated = s.animations(cx);

        let mut page = col().key("library-page").w_full().h_full().gap(0.0);
        let root = if scrolls_header {
            let total = self.total.unwrap_or(0);
            let rows = total.div_ceil(columns);
            let top_room = layout::bar_room(size);
            let selected_row = self
                .cursor
                .selected()
                .filter(|position| position.section == GRID)
                .map(|position| row_key(position.index / columns));
            let reveal = self.reveal_now.take();
            // The build closure gets no `Cx`; a retyped clone of this view's context travels
            // with it so cards can draw exactly as `card::poster` does elsewhere.
            let cx_cell = Rc::new(RefCell::new(cx.retype::<State>()));
            let build_cx = cx_cell.clone();
            let grid = col()
                .key("library-rows")
                .w_full()
                .gap(gap)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    rows,
                    pitch,
                    |_: &State, row: usize| row_key(row).into(),
                    move |s: &State, row_idx: usize| {
                        let start = row_idx * columns;
                        let end = (start + columns).min(total);
                        let mut row_el = row().key("library-row").w_full().gap(gap).px(padding);
                        let Some(page) = s.signed_in().shell.top().and_then(|page| page.as_library()) else {
                            return row_el;
                        };
                        for index in start..end {
                            let selected = page.cursor.is_selected(GRID, index);
                            match page.items.get(index).and_then(|slot| slot.as_ref()) {
                                Some(item) => {
                                    let press_id = item.id.clone();
                                    let menu_id = item.id.clone();
                                    let hover_id = item.id.clone();
                                    let anchor = format!("library-card-{}", item.id);
                                    let menu_anchor = anchor.clone();
                                    let mut cx = build_cx.borrow_mut();
                                    let poster = card::poster(item, card_scale, selected, false, s, &mut cx);
                                    drop(cx);
                                    row_el = row_el.child(
                                        el().key(anchor)
                                            .on_press(move |st: &mut State| st.library_open_item(&press_id))
                                            .on_secondary_press(
                                                move |st: &mut State, press: PointerPress, _tx: &mut Tx| {
                                                    st.library_item_menu(
                                                        &menu_id,
                                                        &menu_anchor,
                                                        tokens,
                                                        Some((press.x, press.y)),
                                                    )
                                                },
                                            )
                                            .on_hover_change(move |st: &mut State, hovered: bool, _tx: &mut Tx| {
                                                if hovered {
                                                    st.library_hover_item(&hover_id);
                                                }
                                            })
                                            .child(poster),
                                    );
                                }
                                None => {
                                    row_el = row_el.child(card::placeholder_scaled(card_scale, &tokens));
                                }
                            }
                        }
                        row_el
                    },
                )
                .virtual_rows_version((columns, self.generation))
                .reveal_selected(reveal)
                .virtual_selected_row(selected_row.as_deref())
                .on_visible_rows(|s: &mut State, range: Range<usize>| {
                    s.library_note_visible(range);
                    false
                });
            let content = col()
                .key("library-scroll-content")
                .w_full()
                .gap(0.0)
                .child(el().h(top_room + if compact { 8. } else { 16. }))
                .child(header)
                .child(el().h(if compact { 16. } else { PILLS_GAP }))
                .child(grid)
                .child(el().h(if compact { layout::PHONE_DOCK_ROOM } else { 0. }));
            let scroll_live = self.scroll_live.clone();
            let scroll_max_live = self.scroll_max_live.clone();
            let scroll = el()
                .key("library-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .scroll(ScrollSpec { stick_bottom: false })
                .on_scroll_offset(move |at: rune::ScrollPos| {
                    scroll_live.set(at.offset[1]);
                    scroll_max_live.set(at.max[1]);
                })
                .child(content);
            page = page.child(scroll);
            if letters {
                let current = self.current_letter(card_height, pitch);
                page = page
                    .child(self.scrub_bubble(&tokens, scale, win_w, win_h))
                    .child(self.letter_bar(&tokens, current, win_w, win_h));
            }
            page
        } else {
            page = page
                .child(el().h(layout::bar_room(size) + if compact { 8. } else { 16. }))
                .child(header);
            match self.total {
                None => match &self.error {
                    Some(message) => {
                        let message = message.clone();
                        page.child(state::error(&message, &tokens, scale, animated, |st: &mut State| {
                            st.library_retry()
                        }))
                    }
                    None => page.child(state::spinner(&tokens, scale, animated)),
                },
                Some(0) => {
                    let message = if self.filtered() {
                        tr!("library-nothing-matches")
                    } else {
                        tr!("library-nothing-yet")
                    };
                    page.child(state::empty(&message, &tokens, scale, animated))
                }
                Some(_) => page,
            }
        };
        if let Ok(guard) = self.add_slot.lock()
            && let Some(dialog) = guard.as_ref()
        {
            dialog.mount(&self.add_slot, s, cx);
        }
        root
    }

    fn poll(&mut self, services: &mut Services, _nav: &mut Vec<NavRequest>, tx: &mut Tx) -> bool {
        let mut changed = false;
        // Deferred spawns, once a wake is stashed (see the module doc).
        if (self.pending_load || self.pending_values || self.pending_refresh || self.pending_jump.is_some())
            && let Some(wake) = self.wake_now()
        {
            self.note_wake(&wake);
            if std::mem::take(&mut self.pending_values) {
                self.load_filter_values(&wake);
                changed = true;
            }
            if let Some((letter, highlight)) = self.pending_jump.take() {
                self.jump_to(letter, highlight, Some(&wake));
            }
            if std::mem::take(&mut self.pending_refresh) {
                self.refresh(&wake);
                changed = true;
            }
            if std::mem::take(&mut self.pending_load) {
                if self.order.is_some() {
                    let mut pages: Vec<usize> = self.pages_requested.drain().collect();
                    if pages.is_empty() {
                        pages.push(0);
                    }
                    for page in pages {
                        self.request_page(page, &wake);
                    }
                } else if self.ordered() {
                    self.request_order(&wake);
                } else {
                    self.request_page(0, &wake);
                }
                changed = true;
            }
        }
        // A key moved the cursor: the grid's reveal rides the view's `reveal_selected`; up
        // into Spotlight's toolbar (the top of its scroll) scrolls there now.
        if self.cursor.take_reveal() {
            self.reveal_now.set(true);
            if !self.compact.get()
                && self
                    .cursor
                    .selected()
                    .is_some_and(|position| position.section == TOOLBAR)
            {
                tx.scroll_to_instant("library-scroll", 0., 0.);
            }
            changed = true;
        }
        changed |= self.poll_tasks(services);
        if self.loaded_at != Some(services.user_data) {
            self.loaded_at = Some(services.user_data);
            match self.wake_now() {
                Some(wake) => self.refresh(&wake),
                None => self.pending_refresh = true,
            }
            changed = true;
        }
        if std::mem::take(&mut self.scroll_top_pending) {
            tx.scroll_to_instant("library-scroll", 0., 0.);
        }
        if let Some(key) = self.pending_scroll.take() {
            tx.scroll_into_view_in("library-scroll", key);
            changed = true;
        }
        if self.total.is_none() && self.error.is_none() {
            // The loading mascot animates by the wall clock: keep frames coming for it.
            tx.wake_after(ANIM_STEP);
        }
        // The *Add to playlist* dialog's request.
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
        changed
    }

    fn on_key(&mut self, action: Action, services: &mut Services, nav: &mut Vec<NavRequest>, _tx: &mut Tx) -> bool {
        // While the genres/tags popover is up and its box doesn't own the keyboard (the
        // touch sheet), Up/Down walk its pills and Enter cycles the highlighted one. With
        // the box focused the capture stands aside and they belong to the box (the module
        // doc in value_filters.rs).
        if self.value_filters.is_open() {
            match action {
                Action::Move(Move::Up) => {
                    let len = self.value_filters.shown(&self.values).len();
                    self.value_filters.step_highlight(-1, len);
                    return true;
                }
                Action::Move(Move::Down) => {
                    let len = self.value_filters.shown(&self.values).len();
                    self.value_filters.step_highlight(1, len);
                    return true;
                }
                Action::Activate => {
                    if let Some(wake) = self.wake_now() {
                        self.cycle_highlighted_value(&wake);
                    }
                    return true;
                }
                _ => {}
            }
        }
        browse::on_key(self, action, services, nav)
    }

    /// A letter typed on the grid jumps like the letter bar, while sorted by name.
    fn on_text(&mut self, text: &str, _services: &mut Services, _nav: &mut Vec<NavRequest>, _tx: &mut Tx) -> bool {
        let mut chars = text.chars();
        let (Some(letter), None) = (chars.next(), chars.next()) else {
            return false;
        };
        if !letter.is_ascii_alphabetic() || !self.letters_shown() {
            return false;
        }
        // Plain letters only: the shell's typed-char path has already left chords (Ctrl/Cmd,
        // Alt) to their bindings.
        let wake = self.wake_now();
        self.jump_to(letter.to_ascii_uppercase(), true, wake.as_ref());
        true
    }

    /// The genres/tags popover's keys, while it is up and its search box does not own the
    /// keyboard (a focused box keeps Enter for its submit, above). Up/Down walk its pills,
    /// Enter cycles the highlighted one, Esc closes it.
    fn overlay_key(
        &mut self,
        press: &Press,
        services: &mut Services,
        _nav: &mut Vec<NavRequest>,
        _tx: &mut Tx,
    ) -> bool {
        // The *Add to playlist* dialog's keys, before the popover's and the page's bound scope.
        if let Ok(mut guard) = self.add_slot.lock()
            && let Some(dialog) = guard.as_mut()
        {
            let wake = self.wake_now().unwrap_or_else(crate::task::noop_wake);
            match press.key {
                // Esc is the kit dialog's dismissal (its on_close clears this slot):
                // capture must stand aside for it, or the shell's Back pops this page.
                rune::Key::Escape => return false,
                rune::Key::Enter => {
                    let index = dialog.highlighted();
                    let client = services.session.client.clone();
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
        if !self.value_filters.is_open() || self.value_filters.search_focused() {
            return false;
        }
        match press.key {
            rune::Key::Up => {
                let len = self.value_filters.shown(&self.values).len();
                self.value_filters.step_highlight(-1, len);
                true
            }
            rune::Key::Down => {
                let len = self.value_filters.shown(&self.values).len();
                self.value_filters.step_highlight(1, len);
                true
            }
            rune::Key::Enter => {
                if let Some(wake) = self.wake_now() {
                    self.cycle_highlighted_value(&wake);
                }
                true
            }
            rune::Key::Escape => {
                self.value_filters.close();
                true
            }
            _ => false,
        }
    }

    fn hide_cursor(&mut self) {
        self.cursor.hide();
    }

    fn text_focused(&self) -> bool {
        self.value_filters.search_focused()
    }
}

impl Browse for LibraryPage {
    fn cursor(&mut self) -> &mut Cursor {
        &mut self.cursor
    }

    fn sections(&self) -> Vec<Section> {
        vec![
            Section::row(self.tools().len()),
            Section::grid(self.total.unwrap_or(0), self.columns.get().max(1)),
        ]
    }

    /// Enter on a toolbar control steps or presses it; on a card it opens the item.
    fn activate(&mut self, position: Position, _services: &mut Services, nav: &mut Vec<NavRequest>) {
        if position.section == GRID {
            if let Some(Some(item)) = self.items.get(position.index) {
                nav.push(NavRequest::Push(Route::for_item(item)));
            }
            return;
        }
        let Some(tool) = self.tools().get(position.index).copied() else {
            return;
        };
        let wake = self.wake_now();
        self.step(tool, wake.as_ref());
    }
}

impl State {
    /// The top library page, for its handlers and the virtual grid's builder.
    pub(crate) fn library(&self) -> Option<&LibraryPage> {
        self.signed_in().shell.top().and_then(|page| page.as_library())
    }

    /// The top library page, mutably, for its handlers.
    pub(crate) fn library_mut(&mut self) -> Option<&mut LibraryPage> {
        let (page, _, _) = self.top_page_mut()?;
        page.as_library_mut()
    }

    fn library_item(&self, id: &str) -> Option<BaseItemDto> {
        self.library()?
            .items
            .iter()
            .filter_map(|slot| slot.as_ref())
            .find(|item| item.id == id)
            .cloned()
    }

    /// A card pressed: hide the cursor (a pointer press, as the shell's click does) and open
    /// the item's page.
    pub(crate) fn library_open_item(&mut self, id: &str) {
        let Some(item) = self.library_item(id) else {
            return;
        };
        if let Some(page) = self.library_mut() {
            page.cursor.hide();
        }
        self.nav.push(NavRequest::Push(Route::for_item(&item)));
    }

    /// A card hovered: load its page ahead of the click.
    pub(crate) fn library_hover_item(&mut self, id: &str) {
        let Some(item) = self.library_item(id) else {
            return;
        };
        let route = Route::for_item(&item);
        if let Some((_, services, _)) = self.top_page_mut() {
            services.prefetch.hover(route);
        }
    }

    /// A card right-clicked: its menu, hung from the card, carried out by the services.
    pub(crate) fn library_item_menu(&mut self, id: &str, anchor_key: &str, tokens: Tokens, point: Option<(f32, f32)>) {
        let Some(item) = self.library_item(id) else {
            return;
        };
        let queue = self.services().queueing();
        let Some((entries, actions)) = item_menu_entries(&item, &self.services().downloads, queue, &tokens) else {
            return;
        };
        let pick_id = id.to_owned();
        self.open_menu(
            anchor_key.to_owned(),
            entries,
            Opened::Pointer,
            MenuOptions {
                title: Some(item.name.clone()),
                ..Default::default()
            },
            point,
            move |s: &mut State, index: usize| {
                let Some(action) = actions.get(index).copied() else {
                    return;
                };
                let Some(item) = s.library_item(&pick_id) else {
                    return;
                };
                if matches!(action, MenuAction::AddToPlaylist) {
                    let client = s.services().session.client.clone();
                    let wake = s.wake();
                    let dialog = AddToPlaylist::new(&item, client, &wake);
                    if let Some(page) = s.library_mut()
                        && let Ok(mut slot) = page.add_slot.lock()
                    {
                        *slot = Some(dialog);
                    }
                } else if let Some((_, services, _)) = s.top_page_mut() {
                    let _ = services.carry_out(action, &item);
                }
            },
        );
    }

    /// A toolbar pill picked `index` from its menu.
    pub(crate) fn library_tool_pick(&mut self, tool: Tool, index: usize) {
        let wake = self.wake();
        if let Some(page) = self.library_mut() {
            page.note_wake(&wake);
            let action = match tool {
                Tool::Sort => ToolAction::Sort(index),
                Tool::Show => ToolAction::Show(index),
                Tool::Rating => ToolAction::Rating(index),
                Tool::Year => ToolAction::Year(index),
                Tool::Resolution => ToolAction::Resolution(index),
                Tool::Order => ToolAction::ToggleOrder,
                Tool::Values => ToolAction::OpenValues,
                Tool::Clear => ToolAction::Clear,
            };
            page.apply_tool(action, Some(&wake));
        }
    }

    pub(crate) fn library_toggle_order(&mut self) {
        let wake = self.wake();
        if let Some(page) = self.library_mut() {
            page.note_wake(&wake);
            page.apply_tool(ToolAction::ToggleOrder, Some(&wake));
        }
    }

    pub(crate) fn library_clear_filters(&mut self) {
        let wake = self.wake();
        if let Some(page) = self.library_mut() {
            page.note_wake(&wake);
            page.apply_tool(ToolAction::Clear, Some(&wake));
        }
    }

    pub(crate) fn library_toggle_values(&mut self) {
        if let Some(page) = self.library_mut() {
            let touch = page.touch.get();
            page.value_filters.toggle(touch);
        }
    }

    pub(crate) fn library_retry(&mut self) {
        let wake = self.wake();
        if let Some(page) = self.library_mut() {
            page.note_wake(&wake);
            page.retry(Some(&wake));
        }
    }

    /// The letter bar pressed `letter`: jump there, cursor hidden (a pointer press).
    pub(crate) fn library_jump_letter(&mut self, letter: char) {
        let wake = self.wake();
        if let Some(page) = self.library_mut() {
            page.note_wake(&wake);
            page.cursor.hide();
            page.jump_to(letter, false, Some(&wake));
        }
    }

    /// A drag along the letter bar reached `letter`.
    pub(crate) fn library_scrub(&mut self, letter: char) {
        let wake = self.wake();
        if let Some(page) = self.library_mut() {
            page.scrub_to(letter, &wake);
        }
    }

    pub(crate) fn library_scrub_end(&mut self) {
        if let Some(page) = self.library_mut() {
            page.scrubbing = None;
        }
    }

    /// The grid's visible rows changed: fetch their pages (see `note_visible_rows`).
    pub(crate) fn library_note_visible(&mut self, range: Range<usize>) {
        let wake = self.wake();
        if let Some(page) = self.library_mut() {
            page.note_wake(&wake);
            page.note_visible_rows(range, &wake);
        }
    }
}

/// A card's context menu entries and what each asks for, the rules `widgets/menu.rs`'s
/// `item_menu` had (until its entries builder is ported back): play or resume (a series or
/// season from its next episode), play next/add to queue while something plays, remove from
/// Continue Watching, watched/favorite toggles, add to playlist, and its download offer.
/// `None` for kinds with none of the entries (libraries, people).
fn item_menu_entries(
    item: &BaseItemDto,
    downloads: &Downloads,
    queue: bool,
    tokens: &Tokens,
) -> Option<(Vec<Entry>, Vec<MenuAction>)> {
    let mut actions = Vec::new();
    let mut entries = Vec::new();
    if item_menu::is_playable(item) {
        match item_menu::resume_point(item) {
            Some(position) => {
                actions.push(MenuAction::Play { start: Some(position) });
                entries.push(
                    Entry::new(tr!(
                        "item-resume-from",
                        time = crate::widgets::text::timestamp(position.into())
                    ))
                    .icon(GLYPH_PLAY, true),
                );
                actions.push(MenuAction::Play { start: None });
                entries.push(Entry::new(tr!("item-play-from-beginning")).icon(GLYPH_REPLAY, true));
            }
            None => {
                actions.push(MenuAction::Play { start: None });
                entries.push(Entry::new(tr!("item-play")).icon(GLYPH_PLAY, true));
            }
        }
    } else if matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season) {
        // Which episode, and whether it resumes, takes a request; the item page's button shows
        // it, and this asks the page to play it.
        actions.push(MenuAction::UpNext);
        entries.push(Entry::new(tr!("item-play")).icon(GLYPH_PLAY, true));
    }
    if queue && item_menu::can_queue(item) {
        actions.push(MenuAction::PlayNext);
        entries.push(Entry::new(tr!("item-play-next")).icon(GLYPH_QUEUE_NEXT, true));
        actions.push(MenuAction::AddToQueue);
        entries.push(Entry::new(tr!("item-add-to-queue")).icon(GLYPH_ADD_QUEUE, true));
    }
    if item_menu::resume_point(item).is_some() {
        actions.push(MenuAction::RemoveFromContinue);
        entries.push(
            Entry::new(tr!("item-remove-from-continue"))
                .icon(GLYPH_CLOSE, true)
                .separated(),
        );
    }
    if !item_menu::can_mark(item) {
        return (!entries.is_empty()).then_some((entries, actions));
    }
    // Named and drawn like the item page's toggles: the icon shows whether it's on.
    let played = item_menu::is_played(item);
    actions.push(MenuAction::Mark(item_menu::Mark::Played(!played)));
    let watched = if played {
        Entry::new(tr!("item-watched"))
            .icon(GLYPH_CHECK_CIRCLE, true)
            .tint(tokens.success)
    } else {
        Entry::new(tr!("item-watched")).icon(GLYPH_CHECK, false)
    };
    entries.push(watched.toggled(played).separated());
    let favorite = item_menu::is_favorite(item);
    actions.push(MenuAction::Mark(item_menu::Mark::Favorite(!favorite)));
    let heart = if favorite {
        Entry::new(tr!("item-favorite"))
            .icon(GLYPH_FAVORITE, true)
            .tint(tokens.red)
    } else {
        Entry::new(tr!("item-favorite")).icon(GLYPH_FAVORITE, false)
    };
    entries.push(heart.toggled(favorite));
    if item_menu::can_add_to_playlist(item) {
        actions.push(MenuAction::AddToPlaylist);
        entries.push(
            Entry::new(tr!("item-add-to-playlist"))
                .icon(GLYPH_PLAYLIST_ADD, true)
                .separated(),
        );
    }
    if let Some(offer) = downloads.offer(item) {
        let folder = matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season);
        let entry = match offer {
            Offer::Download if folder => Entry::new(tr!("item-download-all-episodes")).icon(GLYPH_DOWNLOAD, true),
            Offer::Download => Entry::new(tr!("item-download")).icon(GLYPH_DOWNLOAD, true),
            Offer::Cancel => Entry::new(tr!("item-cancel-download")).icon(GLYPH_CLOSE, true),
            Offer::Remove => Entry::new(tr!("item-remove-download")).icon(GLYPH_DELETE, false),
            Offer::Retry => Entry::new(tr!("item-retry-download")).icon(GLYPH_REFRESH, true),
        };
        actions.push(MenuAction::Download(offer));
        // Its own group after Add to playlist, or after Favorite where there's none.
        entries.push(if item_menu::can_add_to_playlist(item) {
            entry
        } else {
            entry.separated()
        });
    }
    Some((entries, actions))
}

/// A sort or filter pill that opens a menu of `labels`, `chosen` checked, and about how wide
/// it draws (its steady width). A sort says its choice; a filter says what it filters by
/// (`name`) until it's [`Pill::filtering`], then the choice, in `brand`.
struct Pill {
    key: &'static str,
    name: String,
    labels: Vec<String>,
    chosen: usize,
    /// A filter rather than a sort, and whether it's applied.
    filter: bool,
    on: bool,
}

impl Pill {
    fn new(key: &'static str, name: String, labels: Vec<String>, chosen: usize) -> Self {
        Self {
            key,
            name,
            labels,
            chosen,
            filter: false,
            on: false,
        }
    }

    fn filtering(mut self, on: bool) -> Self {
        self.filter = true;
        self.on = on;
        self
    }

    /// The width the pill keeps whatever it shows: its widest text (the name, or any choice it
    /// can show), up to [`PILL_STEADY_MAX`], so the pills after it hardly move as the choice
    /// changes. A filter's first line ("any") is never on it: it shows its name instead.
    fn steady_width(&self, scale: f32) -> f32 {
        let shown: &[String] = if self.filter {
            self.labels.get(1..).unwrap_or(&[])
        } else {
            &self.labels
        };
        std::iter::once(&self.name)
            .chain(shown)
            .map(|text| pill::control_width(text, true, scale))
            .fold(0., f32::max)
            .min(PILL_STEADY_MAX)
    }

    /// The pill and its steady width; a pick runs `on_pick` with the line's index.
    fn show(
        &self,
        selected: bool,
        tokens: &Tokens,
        scale: f32,
        on_pick: impl Fn(&mut State, usize) + Send + Sync + 'static,
    ) -> (El, f32) {
        let value = if self.filter && !self.on {
            self.name.clone()
        } else {
            self.labels.get(self.chosen).cloned().unwrap_or_default()
        };
        let lines: Vec<&str> = self.labels.iter().map(String::as_str).collect();
        let width = self.steady_width(scale);
        let el = select::pill_with(
            self.key,
            &self.name,
            &value,
            &lines,
            self.chosen,
            self.on,
            selected,
            pill::Options {
                min_width: Some(width),
                ..Default::default()
            },
            tokens,
            scale,
            on_pick,
        );
        (el, width)
    }
}

/// The ids of what `query` lists, in order, less the items with any of the excluded `genres`
/// or `tags`, and only those that also have every one of the `required` genres and tags, each
/// given as the genres and tags to ask the server for (`query` already asks for one of each
/// kind). The server can't do either itself, so it lists the items of each of those values
/// too, with the same filters bar the included ones, and they're taken off or kept.
async fn order(
    client: &Client,
    query: ItemsQuery,
    required: Vec<(Vec<String>, Vec<String>)>,
    genres: Vec<String>,
    tags: Vec<String>,
) -> jellyfin::Result<Vec<String>> {
    let ids = |query: ItemsQuery| async move {
        client
            .items(&query)
            .await
            .map(|result| result.items.into_iter().map(|item| item.id).collect::<Vec<_>>())
    };
    let apart = |genres: Vec<String>, tags: Vec<String>| ItemsQuery {
        genres,
        tags,
        sort_by: Vec::new(),
        sort_order: None,
        ..query.clone()
    };
    let (all, with_genres, with_tags) = tokio::try_join!(
        ids(query.clone()),
        async {
            if genres.is_empty() {
                Ok(Vec::new())
            } else {
                ids(apart(genres.clone(), Vec::new())).await
            }
        },
        async {
            if tags.is_empty() {
                Ok(Vec::new())
            } else {
                ids(apart(Vec::new(), tags.clone())).await
            }
        },
    )?;
    let having =
        futures_util::future::try_join_all(required.into_iter().map(|(genres, tags)| ids(apart(genres, tags)))).await?;
    let having: Vec<HashSet<String>> = having.into_iter().map(|ids| ids.into_iter().collect()).collect();
    let excluded: HashSet<String> = with_genres.into_iter().chain(with_tags).collect();
    Ok(all
        .into_iter()
        .filter(|id| !excluded.contains(id) && having.iter().all(|set| set.contains(id)))
        .collect())
}

/// The jump bar's letter for `name`: its first letter once a leading article is dropped (as
/// Jellyfin's sort names drop "The", "A" and "An"), in capitals, or `#` when that isn't a
/// letter from A to Z.
pub fn letter_of(name: &str) -> char {
    let trimmed = name.trim_start();
    let lower = trimmed.to_lowercase();
    let rest = ["the ", "an ", "a "]
        .iter()
        .find(|article| lower.starts_with(*article) && trimmed.len() > article.len())
        .map_or(trimmed, |article| trimmed[article.len()..].trim_start());
    match rest.chars().next() {
        Some(first) if first.is_ascii_alphabetic() => first.to_ascii_uppercase(),
        _ => '#',
    }
}

/// With touch: the cards per row that fit `width` at `narrowest` or wider, with `padding` on
/// both sides, and how much bigger than a poster card they are to fill the row.
fn touch_columns(width: f32, padding: f32, narrowest: f32, gap: f32) -> (usize, f32) {
    let inner = (width - 2. * padding).max(0.);
    let columns = (((inner + gap) / (narrowest + gap)).floor() as usize).max(1);
    let card = (inner - gap * (columns - 1) as f32) / columns as f32;
    (columns, (card / POSTER_W).max(0.1))
}

/// Spotlight's cards per row across `inner` points, and how much bigger than a 150-point poster
/// card they are to fill the row: as many as sit nearest the poster width the window asks for,
/// [`SPOTLIGHT_CARD_W`] at a 1000-point window and up to half again as much at a wider one, so a
/// big window shows bigger posters and no strip of it is left empty.
fn spotlight_columns(inner: f32, window: f32) -> (usize, f32) {
    let inner = inner.max(0.);
    let target = SPOTLIGHT_CARD_W * layout::wide_scale(window);
    let columns = (((inner + SPOTLIGHT_GAP) / (target + SPOTLIGHT_GAP)).round() as usize).max(1);
    let card = (inner - SPOTLIGHT_GAP * (columns - 1) as f32) / columns as f32;
    (columns, (card / POSTER_W).max(0.1))
}

/// A virtual row's key: its index, so a jump or the cursor names the row holding an item.
fn row_key(row: usize) -> String {
    format!("library-row-{row}")
}

/// A fixed point size that doesn't follow the text-size setting (the jump bar's letters).
fn fixed_size(size: f32) -> rune::TextStyle {
    let mut style = rune::tok::type_::BODY;
    style.size = size;
    style
}

fn item_count(total: usize) -> String {
    tr!("library-item-count", count = total)
}

#[cfg(test)]
mod tests {
    use super::{
        Jump, chosen, item_count, jump_target, letter_of, spotlight_columns, touch_columns, year_choices, years_of,
    };

    #[test]
    fn a_phone_fills_its_rows_with_three_cards() {
        // A 369-point phone less the letter bar's 36.
        let (columns, scale) = touch_columns(333., 16., 84., 12.);
        assert_eq!(columns, 3);
        // (301 - 2 × 12) / 3 across, of a 150-point card.
        assert!((scale - (277. / 3.) / 150.).abs() < 1e-4);
    }

    #[test]
    fn a_name_is_under_its_first_letter_past_an_article() {
        assert_eq!(letter_of("Amber Tide"), 'A');
        assert_eq!(letter_of("the Matrix"), 'M');
        assert_eq!(letter_of("An Unexpected Turn"), 'U');
        assert_eq!(letter_of("A"), 'A');
        assert_eq!(letter_of("Annie"), 'A');
        assert_eq!(letter_of("2001: A Space Odyssey"), '#');
        assert_eq!(letter_of("\u{c9}t\u{e9}"), '#');
    }

    #[test]
    fn letters_jump_past_the_names_before_them() {
        assert_eq!(jump_target('#', false), Jump::Top);
        assert_eq!(jump_target('M', false), Jump::After('M'));
        assert_eq!(jump_target('#', true), Jump::Bottom);
        assert_eq!(jump_target('M', true), Jump::After('N'));
        assert_eq!(jump_target('Z', true), Jump::Top);
    }

    #[test]
    fn years_are_grouped_under_decades_with_more_than_one() {
        assert_eq!(
            year_choices(&[2024, 1999, 2025, 2024]),
            ["2020s", "2025", "2024", "1999"]
        );
        assert_eq!(year_choices(&[]), Vec::<String>::new());
        assert_eq!(years_of("2020s"), (2020..2030).collect::<Vec<_>>());
        assert_eq!(years_of("1999"), [1999]);
        assert_eq!(years_of("nonsense"), Vec::<i32>::new());
    }

    #[test]
    fn the_first_choice_is_any() {
        let values = ["Comedy".to_owned(), "Drama".to_owned()];
        assert_eq!(chosen(&values, 0), None);
        assert_eq!(chosen(&values, 2).as_deref(), Some("Drama"));
        assert_eq!(chosen(&values, 3), None);
    }

    #[test]
    fn spotlight_fits_seven_posters_across_a_thousand_points_and_more_across_a_wider_window() {
        // 1000 wide: 40 on the left, the letters' 40 and the scroll bar's 12 on the right.
        let (columns, scale) = spotlight_columns(1000. - 40. - 40. - 12., 1000.);
        assert_eq!(columns, 7);
        assert!(
            (scale * 150. - 112.).abs() < 2.,
            "posters near 112 wide: {}",
            scale * 150.
        );
        // 1920 wide fills the row with bigger posters rather than a strip of nothing.
        let (columns, scale) = spotlight_columns(1920. - 40. - 40. - 12., 1920.);
        assert!(columns >= 9, "{columns}");
        assert!(scale * 150. > 150. && scale * 150. < 190., "{}", scale * 150.);
        let used = columns as f32 * scale * 150. + (columns - 1) as f32 * 21.;
        assert!((used - (1920. - 92.)).abs() < 0.5, "the row is full: {used}");
        // No room at all is still one column.
        assert_eq!(spotlight_columns(0., 100.).0, 1);
    }

    #[test]
    fn the_count_reads_naturally() {
        assert_eq!(item_count(0), "0 items");
        assert_eq!(item_count(1), "1 item");
        assert_eq!(item_count(2), "2 items");
    }
}
