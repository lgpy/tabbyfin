//! A library's or person's items as a poster grid, with sort and filter: the sort and the filters
//! (progress, rating, genres and tags, year, resolution) as a row of pills under the library's
//! name, the values the filters offer, and where the jump bar's letters scroll to. Rows are
//! virtualised (`ScrollArea::show_viewport`) and pages of [`PAGE_SIZE`] are fetched as their rows
//! scroll into view, with placeholders until they arrive.
//!
//! - The view is remembered per library in the config ([`LibraryView`], upgraded once), and
//!   the library's own genres, tags, ratings and years come from `/Items/Filters`; a remembered
//!   value the library no longer has stays listed, so what's applied is still shown. Opened
//!   from Home's *Latest* shelf title, the library starts sorted by date added, newest first.
//! - Changing the sort or filter bumps a generation: pages fetched before it are dropped.
//! - Excluded genres and tags, and requiring several of either at once, have no server parameter.
//!   While any are set, the page first lists
//!   the ids of every item the other filters leave and drops those with an excluded value
//!   ([`order`]); the grid's pages are then fetched by id from that list.
//! - On a desktop (Spotlight) the library's name is 34 under the bar, the pills (inset, 36 tall, a
//!   caret on those that open a menu, `brand` while the filter is on) and the item count follow it,
//!   and the grid fills the width: as many posters across as sit near 112 wide (more on a wider
//!   window), the jump bar at the window's right edge.
//! - On a phone the name, the count and the controls are the top of the grid's scroll: a sort
//!   pill naming its choice, the order button and a Filters pill that opens the filter sheet;
//!   three posters across with titles on two lines, the jump bar in the page's right margin, and
//!   the grid ending above the dock's reserved strip with a fade into the backdrop.
//! - The keyboard: the toolbar row, then the grid. Enter on a picker steps it to its next
//!   choice; on the order button it flips the order, on the genres and tags button it opens
//!   the popover, and on *Clear filters* it clears them. Typing a letter while sorted by name
//!   jumps like the letter bar (`Page::on_text`), highlighting the first item from that letter.
//! - Watch data changing elsewhere reloads the pages already loaded, keeping the items on
//!   screen until the new ones arrive.
//! - A page that fails is retried when its rows leave the screen and come back, rather than
//!   every frame while they stay there.
//!
//! The popover is `views/value_filters.rs`; the cards and the item menu are `widgets/`.

use std::collections::{HashMap, HashSet};

use egui::accesskit::Role;
use egui::containers::scroll_area::ScrollBarVisibility;
use egui::{Align, Align2, CornerRadius, FontId, Layout, Response, Sense, Ui, UiBuilder, WidgetInfo, vec2};
use egui_material_icons::icons::{ICON_ARROW_DOWNWARD, ICON_ARROW_UPWARD};
use jellyfin::models::{
    BaseItemDto, BaseItemKind, CollectionType, ItemField, ItemFilter, ItemFilterValues, ItemSortBy, QueryResult,
};
use jellyfin::{Client, ItemsQuery, SortOrder};

use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::config::{Config, LibraryView};
use crate::i18n::tr;
use crate::keys::{Action, Scope};
use crate::layout;
use crate::nav::{NavRequest, Route};
use crate::task::Task;
use crate::views::dialogs::AddToPlaylist;
use crate::views::value_filters::{self, ValueFilters};
use crate::views::{Page, PageCx};
use crate::widgets::focus;
use crate::widgets::menu::{self, MenuAction};
use crate::widgets::popup::{Entry, Opened, PopupMenu};
use crate::widgets::round_button::RoundButton;
use crate::widgets::text::{POSTER_H, POSTER_W};
use crate::widgets::{backdrop, button, card, label, pill, select, state};

/// Items per request: rows show placeholders until the page holding them arrives.
const PAGE_SIZE: usize = 100;
/// Spotlight's grid: the page's left padding, the posters' width at a 1000-point window (they grow
/// with a wider one, up to half again) and the room between them, and the room between the letter
/// bar and the scroll bar, which runs down the window's right edge.
const SPOTLIGHT_PADDING: f32 = 40.;
const SPOTLIGHT_CARD_W: f32 = 112.;
const SPOTLIGHT_GAP: f32 = 21.;
const SPOTLIGHT_LETTERS_EDGE: f32 = 4.;
/// What the grid keeps clear of its scroll bar, at its right.
const SPOTLIGHT_RIGHT: f32 = 12.;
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
/// The least widths of a phone's sort and Filters pills, and the gap between controls.
const COMPACT_SORT_MIN_W: f32 = 126.;
const COMPACT_FILTERS_MIN_W: f32 = 104.;
/// The room under a phone grid's last row, and the height of its fade into the dock's strip.
const COMPACT_GRID_BOTTOM: f32 = 24.;
const COMPACT_GRID_FADE: f32 = 32.;
/// The jump bar's letters; `#` is the top (names starting with digits or symbols).
const LETTERS: &str = "#ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const LETTER_BAR_W: f32 = 28.;
/// The bubble showing the letter a drag along the bar is on, and its room from the bar.
const SCRUB_BUBBLE: f32 = 56.;
const SCRUB_BUBBLE_GAP: f32 = 24.;

/// The cursor's sections: the toolbar's controls, then the grid.
const TOOLBAR: usize = 0;
const GRID: usize = 1;
const GRID_START: Position = Position {
    section: GRID,
    index: 0,
};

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

/// Resolution choices: config key, its name, and video width bounds (4K from 3800 wide, HD from
/// 1200, which 720p's 1280 clears). 12.2 goes by an item's widest version, 10.11 by its first.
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
    /// What the user marked favorite of one kind (Favorites' *See all*): the same grid, sorted and
    /// filtered by progress, with no genres or years to offer.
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
enum Tool {
    Show,
    Rating,
    /// Opens the genres and tags popover.
    Values,
    Year,
    Resolution,
    Clear,
    Sort,
    Order,
    /// A phone's Filters pill: opens the sheet of every filter this library offers.
    Filters,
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

/// A filter's name in the phone's Filters sheet.
fn filter_tool_name(tool: Tool) -> String {
    match tool {
        Tool::Show => tr!("library-filter-progress"),
        Tool::Rating => tr!("library-filter-rating"),
        Tool::Year => tr!("library-filter-year"),
        Tool::Resolution => tr!("library-filter-resolution"),
        Tool::Values => tr!("library-filter-values"),
        _ => String::new(),
    }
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
    /// The pages on screen in the last frame, for the retry above.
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
    /// The item a letter jump scrolls to, when the grid draws next.
    scroll_to: Option<usize>,
    /// The letter a drag along the jump bar is on, while it lasts.
    scrubbing: Option<char>,
    /// Laid out for a phone last frame: the sort and filters are one row of pills.
    compact: bool,
    /// The `services.user_data` the loaded pages were fetched at.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// Cards per row, from the last frame: the keys use the layout the page last showed.
    columns: usize,
    /// Where the scroll area is, from the last frame. `show_rows` draws only what's on screen,
    /// so a card that isn't can't scroll itself into view; the page moves the offset itself for
    /// the cursor and the letter jumps.
    offset: f32,
    /// Spotlight's title and pills are the top of the scrolled content, under the floating bar's
    /// room; this is how tall they were last frame, for the rows' place.
    header_h: f32,
    /// How far the grid scrolls, as the scroll area itself clamped it last frame: the keys and
    /// the letter jumps keep within it, rather than a figure of their own that could disagree
    /// with egui's and pull the page back up at its end.
    scroll_max: f32,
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
    add_to_playlist: Option<AddToPlaylist>,
    /// The filter whose choices a phone's Filters pill is showing, while its sheet is open.
    phone_filter: Option<Tool>,
    /// The keyboard asked for the phone's Filters sheet to open on the next draw.
    want_filters_open: bool,
}

impl LibraryPage {
    pub fn new(cx: &mut PageCx, source: Source, title: String) -> Self {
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
            client: cx.services.session.client.clone(),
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
            scroll_to: None,
            scrubbing: None,
            compact: layout::compact(cx.ctx),
            loaded_at: Some(cx.services.user_data),
            cursor: Cursor::starting_at(GRID_START),
            columns: 1,
            offset: 0.,
            header_h: 0.,
            scroll_max: 0.,
            sort_index,
            filter_index,
            rating_index,
            year_index,
            resolution_index,
            values,
            years,
            value_filters: ValueFilters::default(),
            add_to_playlist: None,
            phone_filter: None,
            want_filters_open: false,
        };
        this.apply_view();
        this.load(cx);
        this.load_filter_values(cx);
        this
    }

    /// The results of the page's requests, as of this frame.
    fn poll(&mut self, cx: &mut PageCx) {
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
                        self.items.resize(total, None);
                        let start = page * PAGE_SIZE;
                        for (offset, item) in result.items.into_iter().enumerate() {
                            if let Some(slot) = self.items.get_mut(start + offset) {
                                *slot = Some(item);
                            }
                        }
                    }
                },
                Err(err) => {
                    // Asked for again when the rows scroll back into view (`grid`), rather
                    // than every frame while they stay on screen.
                    self.pages_requested.remove(&page);
                    self.failed_pages.insert(page);
                    let message = cx.services.handle_error(&err);
                    tracing::warn!(page, "{message}");
                    self.error = Some(message);
                }
            }
        }
        if let Some((generation, result)) = self.order_task.as_mut().and_then(Task::poll) {
            self.order_task = None;
            if generation == self.generation {
                match result {
                    Ok(order) => self.apply_order(order, cx),
                    Err(err) => {
                        let message = cx.services.handle_error(&err);
                        tracing::warn!("couldn't list the library's items: {message}");
                        self.error = Some(message);
                    }
                }
            }
        }
        if let Some(result) = self.values_task.as_mut().and_then(Task::poll) {
            self.values_task = None;
            match result {
                Ok(values) => self.apply_filter_values(values),
                Err(err) => tracing::warn!("couldn't load the library's genres and years: {err}"),
            }
        }
        if let Some(jump) = self.jump.as_mut().and_then(Task::poll) {
            self.jump = None;
            self.land_from_jump(jump);
        }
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

    fn load_filter_values(&mut self, cx: &mut PageCx) {
        let Some(scope) = &self.filter_scope else {
            return;
        };
        let (client, parent_id, item_types) = (self.client.clone(), scope.parent_id.clone(), scope.item_types.clone());
        self.values_task = Some(Task::spawn(cx.ctx, async move {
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

    /// Whether genres or tags are excluded, or several genres or tags required (the server matches any
    /// of them, we need all), so the grid goes by [`Self::order`].
    fn ordered(&self) -> bool {
        self.filter_scope.is_some()
            && (self.view.genres.len() > 1
                || self.view.tags.len() > 1
                || !(self.view.exclude_genres.is_empty() && self.view.exclude_tags.is_empty()))
    }

    /// Loads the grid from the top: its first page, or first the order it's fetched by.
    fn load(&mut self, cx: &mut PageCx) {
        if self.ordered() {
            self.request_order(cx);
        } else {
            self.request_page(0, cx);
        }
    }

    /// Lists the ids of the grid's items while genres or tags are excluded: every item the
    /// other filters leave, in the grid's order, less those with an excluded value.
    fn request_order(&mut self, cx: &mut PageCx) {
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
        self.order_task = Some(Task::spawn(cx.ctx, async move {
            (generation, order(&client, query, required, genres, tags).await)
        }));
    }

    /// The order arrived: the grid is that long, and the pages already shown are fetched again
    /// from it (all of them after a watch-data refresh, else the first).
    fn apply_order(&mut self, order: Vec<String>, cx: &mut PageCx) {
        self.total = Some(order.len());
        self.items.resize(order.len(), None);
        self.order = Some(order);
        let mut pages: Vec<usize> = self.pages_requested.drain().collect();
        if pages.is_empty() {
            pages.push(0);
        }
        self.failed_pages.clear();
        self.requests.clear();
        for page in pages {
            self.request_page(page, cx);
        }
    }

    /// The sort or filter changed: remember it and load the grid again from the top. A fresh
    /// load-and-store (`Config::update_store`) keeps a settings change saved since this page
    /// read its copy, writing off the thread and coalescing (latest wins) so a burst of changes
    /// costs one write and never blocks the view.
    fn change_view(&mut self, cx: &mut PageCx) {
        Config::update_store(|config| {
            config.library_views.insert(self.view_key.clone(), self.view.clone());
        });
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
        self.scroll_to = None;
        self.error = None;
        // Changed from the toolbar, the cursor stays there; otherwise it starts on the grid.
        if self
            .cursor
            .selected()
            .is_none_or(|position| position.section != TOOLBAR)
        {
            self.cursor = Cursor::starting_at(GRID_START);
        }
        self.offset = 0.;
        self.load(cx);
    }

    /// The letter bar shows while sorted by name, where names starting with a letter are
    /// together.
    fn letters_shown(&self) -> bool {
        self.view.sort == SORTS[0].0 && self.total.is_some_and(|total| total > 0)
    }

    /// Scrolls to the first name starting with `letter`. Its index is the number of names
    /// before it (after it, descending), which the server counts with the grid's filters.
    /// From the keyboard, the highlight moves there too.
    fn jump_to(&mut self, letter: char, highlight: bool, cx: &mut PageCx) {
        let Some(total) = self.total else {
            return;
        };
        let descending = self.view.descending;
        let bound = match jump_target(letter, descending) {
            Jump::Top => return self.land(0, highlight),
            Jump::Bottom => return self.land(total.saturating_sub(1), highlight),
            Jump::After(bound) => bound,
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
        self.jump = Some(Task::spawn(cx.ctx, async move {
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
        self.scroll_to = Some(index);
        if highlight {
            self.cursor.show_at(Position { section: GRID, index });
        }
    }

    /// A control's action, after the toolbar row is drawn: the view's change, or what the
    /// buttons do.
    fn apply_tool(&mut self, action: ToolAction, cx: &mut PageCx) {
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
                self.change_view(cx);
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
                self.change_view(cx);
            }
            ToolAction::Rating(index) => {
                let rating = chosen(&self.values.ratings, index as i32);
                if self.view.rating == rating {
                    return;
                }
                self.view.rating = rating;
                self.rating_index = index;
                self.change_view(cx);
            }
            ToolAction::Year(index) => {
                let year = chosen(&self.years, index as i32);
                if self.view.year == year {
                    return;
                }
                self.view.year = year;
                self.year_index = index;
                self.change_view(cx);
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
                self.change_view(cx);
            }
            ToolAction::ToggleOrder => {
                self.view.descending = !self.view.descending;
                self.change_view(cx);
            }
            // A phone's and Spotlight's genres and tags open the popover (a sheet with touch).
            ToolAction::OpenValues => self.value_filters.toggle(cx.ctx),
            ToolAction::Clear => self.clear_filters(cx),
        }
    }

    /// Enter on a toolbar control: a picker steps to its next choice, wrapping round.
    fn step(&mut self, tool: Tool, cx: &mut PageCx) {
        let action = match tool {
            Tool::Sort => ToolAction::Sort((self.sort_index + 1) % SORTS.len()),
            Tool::Show => ToolAction::Show((self.filter_index + 1) % FILTERS.len()),
            Tool::Rating => ToolAction::Rating((self.rating_index + 1) % (self.values.ratings.len() + 1)),
            Tool::Year => ToolAction::Year((self.year_index + 1) % (self.years.len() + 1)),
            Tool::Resolution => ToolAction::Resolution((self.resolution_index + 1) % RESOLUTIONS.len()),
            Tool::Order => ToolAction::ToggleOrder,
            Tool::Values => {
                self.value_filters.open(cx.ctx);
                return;
            }
            Tool::Clear if !self.filtered() => return,
            Tool::Clear => ToolAction::Clear,
            Tool::Filters => {
                self.want_filters_open = true;
                return;
            }
        };
        self.apply_tool(action, cx);
    }

    fn clear_filters(&mut self, cx: &mut PageCx) {
        self.view.filter = FILTERS[0].0.into();
        self.filter_index = 0;
        (self.view.year, self.year_index) = (None, 0);
        (self.view.rating, self.rating_index) = (None, 0);
        (self.view.resolution, self.resolution_index) = (None, 0);
        self.view.genres.clear();
        self.view.tags.clear();
        self.view.exclude_genres.clear();
        self.view.exclude_tags.clear();
        self.change_view(cx);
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
    fn refresh(&mut self, cx: &mut PageCx) {
        // Ordered, the order may have changed too (a watched filter): it comes first, and
        // brings the pages with it (`apply_order`).
        if self.order.is_some() {
            self.requests.clear();
            self.request_order(cx);
            return;
        }
        let pages: Vec<usize> = self.pages_requested.drain().collect();
        self.failed_pages.clear();
        // Requests still running were fetched with the old watch data: let the new ones
        // replace them rather than race them.
        self.requests.clear();
        for page in pages {
            self.request_page(page, cx);
        }
    }

    fn retry(&mut self, cx: &mut PageCx) {
        self.error = None;
        self.pages_requested.clear();
        self.failed_pages.clear();
        self.requests.clear();
        if self.order.is_some() {
            self.request_page(0, cx);
        } else {
            self.load(cx);
        }
    }

    fn request_page(&mut self, page: usize, cx: &mut PageCx) {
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
        self.requests.push(Task::spawn(cx.ctx, async move {
            (generation, page, client.items(&query).await)
        }));
    }

    /// The toolbar's controls shown now, in the cursor's left-to-right order. Spotlight has the
    /// filters from the left and the sort and its order at the row's right end; a phone has the
    /// sort first (the one used most), then its order, then the filters, all in one row that
    /// scrolls sideways.
    fn tools(&self) -> Vec<Tool> {
        let mut filters: Vec<Tool> = self
            .filter_tools()
            .into_iter()
            .filter(|tool| *tool != Tool::Clear || self.filtered())
            .collect();
        if self.compact {
            return vec![Tool::Sort, Tool::Order, Tool::Filters];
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

    /// The title, sorts and filters: Spotlight's pills on a desktop, a phone's sideways row.
    fn toolbar(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        self.compact = layout::compact(ui.ctx());
        if self.compact {
            self.phone_toolbar(ui, cx);
        } else {
            self.pills(ui, cx);
        }
    }

    /// A phone's controls: the library's name at 34 with the item count on its baseline, then one
    /// row that fits the width: the sort pill naming its choice, its order button, and a Filters
    /// pill at the right that opens the sheet of every filter this library offers. The genres and
    /// tags open their sheet from Filters too, as every menu does on a phone.
    fn phone_toolbar(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let side = layout::side(ui.ctx());
        let mut action = None;
        let mut anchor = None;
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.;
        ui.horizontal_top(|ui| {
            ui.add_space(side);
            ui.label(label::page_title(ui, &self.title));
            if let Some(total) = self.total {
                ui.add_space(12.);
                let drop = label::baseline(ui, label::page_title_font())
                    - label::baseline(ui, crate::theme::text::font(ui, "sm"));
                ui.vertical(|ui| {
                    ui.add_space(drop.max(0.));
                    ui.label(label::muted(ui, item_count(total)));
                });
            }
        });
        ui.add_space(16.);
        let width = ui.available_width();
        let sort_label = tr!("library-sort-pill", name = SORTS[self.sort_index].1());
        let filters_label = tr!("library-filters");
        let filters_w = pill::control_width(ui, &filters_label, true).max(COMPACT_FILTERS_MIN_W);
        let max_sort = (width - 2. * side - filters_w - ORDER_BUTTON - 3. * 8.).max(80.);
        let sort_w = pill::control_width(ui, &sort_label, true)
            .max(COMPACT_SORT_MIN_W)
            .min(max_sort);
        let sort_selected = self.cursor.is_selected(TOOLBAR, 0);
        let order_selected = self.cursor.is_selected(TOOLBAR, 1);
        let filters_selected = self.cursor.is_selected(TOOLBAR, 2);
        let filters_on = self.filtered();
        ui.allocate_ui_with_layout(
            vec2(width, pill::CONTROL_H),
            Layout::left_to_right(Align::Center),
            |ui| {
                let origin = ui.max_rect().min;
                let sort_rect =
                    egui::Rect::from_min_size(egui::pos2(origin.x + side, origin.y), vec2(sort_w, pill::CONTROL_H));
                ui.scope_builder(UiBuilder::new().max_rect(sort_rect).id_salt("phone_sort"), |ui| {
                    let sort_name = SORTS[self.sort_index].1();
                    let labels: Vec<String> = SORTS.iter().map(|(_, label, ..)| label()).collect();
                    let lines: Vec<&str> = labels.iter().map(String::as_str).collect();
                    let id = ui.make_persistent_id("library_sort");
                    let options = pill::Options {
                        min_width: Some(sort_w),
                        max_width: Some(sort_w),
                        ..Default::default()
                    };
                    let (_, index) = select::pill_with_label(
                        ui,
                        id,
                        &sort_label,
                        &tr!("library-filter-sort"),
                        &sort_name,
                        &lines,
                        self.sort_index,
                        false,
                        sort_selected,
                        options,
                    );
                    action = action.or(index.map(ToolAction::Sort));
                });
                let order_x = origin.x + side + sort_w + 8.;
                let order_rect =
                    egui::Rect::from_min_size(egui::pos2(order_x, origin.y), vec2(ORDER_BUTTON, pill::CONTROL_H));
                ui.scope_builder(UiBuilder::new().max_rect(order_rect).id_salt("phone_order"), |ui| {
                    let (_, control) = self.order_tool(ui, order_selected);
                    action = action.or(control);
                });
                let filters_x = origin.x + width - side - filters_w;
                let filters_rect =
                    egui::Rect::from_min_size(egui::pos2(filters_x, origin.y), vec2(filters_w, pill::CONTROL_H));
                ui.scope_builder(UiBuilder::new().max_rect(filters_rect).id_salt("phone_filters"), |ui| {
                    let options = pill::Options {
                        min_width: Some(filters_w),
                        max_width: Some(filters_w),
                        ..Default::default()
                    };
                    let response = pill::control_with(
                        ui,
                        &filters_label,
                        &filters_label,
                        None,
                        filters_on,
                        true,
                        filters_selected,
                        options,
                    );
                    anchor = Some(response);
                });
            },
        );
        ui.add_space(8.);
        ui.spacing_mut().item_spacing.y = spacing;
        if let Some(response) = anchor {
            self.phone_filters_sheet(ui, &response, &mut action);
            if self.value_filters.show(&response, &self.values, &mut self.view) {
                self.change_view(cx);
            }
        }
        if let Some(action) = action {
            self.apply_tool(action, cx);
        }
    }

    /// The phone's Filters sheet: one row per filter this library offers, showing its current
    /// choice, with *Clear filters* when anything is applied. Picking a filter opens its choices
    /// as a second sheet; picking *Genres and tags* opens that popup.
    fn phone_filters_sheet(&mut self, ui: &Ui, anchor: &Response, action: &mut Option<ToolAction>) {
        let ctx = ui.ctx().clone();
        let filters_id = ui.make_persistent_id("library_phone_filters");
        let pick_id = ui.make_persistent_id("library_phone_filter_pick");
        if std::mem::take(&mut self.want_filters_open) {
            PopupMenu::open(&ctx, filters_id, Opened::Keyboard);
        }
        if anchor.clicked() {
            if PopupMenu::is_open(&ctx, pick_id) {
                PopupMenu::close(&ctx, pick_id);
                self.phone_filter = None;
            }
            PopupMenu::toggle(&ctx, filters_id, Opened::Pointer);
        }
        if !PopupMenu::is_open(&ctx, pick_id) {
            self.phone_filter = None;
        }
        let categories: Vec<Tool> = self
            .filter_tools()
            .into_iter()
            .filter(|tool| *tool != Tool::Clear)
            .collect();
        let cleared = self.filtered();
        let mut entries: Vec<Entry> = categories
            .iter()
            .map(|&tool| {
                let checked = match tool {
                    Tool::Show => self.filter_index > 0,
                    Tool::Rating => self.view.rating.is_some(),
                    Tool::Year => self.view.year.is_some(),
                    Tool::Resolution => self.resolution_index > 0,
                    Tool::Values => value_filters::chosen_count(&self.view) > 0,
                    _ => false,
                };
                let mut entry = Entry::new(filter_tool_name(tool))
                    .keyed(format!("{tool:?}"))
                    .checked(checked);
                let detail = self.filter_tool_detail(tool);
                if !detail.is_empty() {
                    entry = entry.detail(detail);
                }
                entry
            })
            .collect();
        // The Clear row stays in the sheet, so its height doesn't change as filters come and go
        // (a sheet's area remembers its size on the same id across openings).
        entries.push(Entry::new(tr!("library-filter-clear")).keyed("clear").separated());
        let title = tr!("library-filters");
        let width = anchor.rect.width().max(240.);
        let chosen = PopupMenu::new(filters_id)
            .title(&title)
            .width(width)
            .show(anchor, &entries)
            .chosen;
        if let Some(index) = chosen {
            if let Some(&tool) = categories.get(index) {
                if tool == Tool::Values {
                    *action = Some(ToolAction::OpenValues);
                } else {
                    self.phone_filter = Some(tool);
                    PopupMenu::open(&ctx, pick_id, Opened::Keyboard);
                }
            } else if cleared {
                *action = Some(ToolAction::Clear);
            }
        }
        if let Some(tool) = self.phone_filter
            && PopupMenu::is_open(&ctx, pick_id)
        {
            let (labels, selected) = self.filter_choices(tool);
            let entries: Vec<Entry> = labels
                .iter()
                .enumerate()
                .map(|(index, label)| Entry::new(label.as_str()).checked(index == selected).check_at_end())
                .collect();
            let name = filter_tool_name(tool);
            let chosen = PopupMenu::new(pick_id)
                .title(&name)
                .width(width)
                .show(anchor, &entries)
                .chosen;
            if let Some(index) = chosen {
                *action = Some(match tool {
                    Tool::Show => ToolAction::Show(index),
                    Tool::Rating => ToolAction::Rating(index),
                    Tool::Year => ToolAction::Year(index),
                    Tool::Resolution => ToolAction::Resolution(index),
                    _ => return,
                });
                self.phone_filter = None;
            }
        }
    }

    /// A filter's choices and the chosen one, for its phone sheet.
    fn filter_choices(&self, tool: Tool) -> (Vec<String>, usize) {
        match tool {
            Tool::Show => (
                FILTERS.iter().map(|(_, label, ..)| label()).collect(),
                self.filter_index,
            ),
            Tool::Rating => {
                let mut labels = vec![tr!("library-any-rating")];
                labels.extend(self.values.ratings.iter().cloned());
                (labels, self.rating_index)
            }
            Tool::Year => {
                let mut labels = vec![tr!("library-any-year")];
                labels.extend(self.years.iter().cloned());
                (labels, self.year_index)
            }
            Tool::Resolution => (
                RESOLUTIONS.iter().map(|(_, label, ..)| label()).collect(),
                self.resolution_index,
            ),
            _ => (Vec::new(), 0),
        }
    }

    /// What a filter is called in the phone's Filters sheet.
    fn filter_tool_detail(&self, tool: Tool) -> String {
        match tool {
            Tool::Show => FILTERS[self.filter_index].1(),
            Tool::Rating => self.view.rating.clone().unwrap_or_else(|| tr!("library-any-rating")),
            Tool::Year => self.view.year.clone().unwrap_or_else(|| tr!("library-any-year")),
            Tool::Resolution => RESOLUTIONS[self.resolution_index].1(),
            Tool::Values if value_filters::chosen_count(&self.view) > 0 => value_filters::summary(&self.view),
            _ => String::new(),
        }
    }

    /// Spotlight's controls: the library's name at 34 with the item count after it, then one row
    /// of pills: the filters (and *Clear filters* while something is filtered) from the left, the
    /// sort and its order at the right. The popover of genres and tags hangs from its pill.
    fn pills(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let tools = self.tools();
        let mut action = None;
        let mut values_button = None;
        // The header's gaps are its own: it's drawn in the grid's scroll (spaced by the grid's
        // gap) when there are items, and above an empty or loading page (spaced by nothing)
        // otherwise, and it mustn't move as a filter switches between the two.
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.;
        ui.horizontal_top(|ui| {
            ui.add_space(SPOTLIGHT_PADDING);
            ui.label(label::page_title(ui, &self.title));
            if let Some(total) = self.total {
                ui.add_space(12.);
                // On the title's baseline, as a line of type would set it, not at its middle.
                let drop = label::baseline(ui, label::page_title_font())
                    - label::baseline(ui, crate::theme::text::font(ui, "sm"));
                ui.vertical(|ui| {
                    ui.add_space(drop.max(0.));
                    ui.label(label::muted(ui, item_count(total)));
                });
            }
        });
        ui.add_space(TITLE_GAP);
        let split = tools.iter().position(|tool| *tool == Tool::Sort).unwrap_or(tools.len());
        let mut pill = |ui: &mut Ui, index: usize| {
            let tool = tools[index];
            let selected = self.cursor.is_selected(TOOLBAR, index);
            let (response, control) = self.pill_tool(ui, tool, selected);
            action = action.or(control);
            if selected && tool == Tool::Clear {
                focus::ring_widget(ui, &response);
            }
            if tool == Tool::Values {
                values_button = Some(response);
            }
        };
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(SPOTLIGHT_PADDING as i8, 0))
            .show(ui, |ui| {
                // The sort at the right end, drawn first so the filters wrap in what's left of
                // the row in a window too narrow for all of them.
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                    for index in (split..tools.len()).rev() {
                        pill(ui, index);
                    }
                    ui.add_space(16.);
                    ui.with_layout(Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
                        ui.spacing_mut().item_spacing = vec2(8., 8.);
                        for index in 0..split {
                            pill(ui, index);
                        }
                    });
                });
            });
        ui.spacing_mut().item_spacing.y = spacing;
        if let Some(anchor) = values_button
            && self.value_filters.show(&anchor, &self.values, &mut self.view)
        {
            self.change_view(cx);
        }
        if let Some(action) = action {
            self.apply_tool(action, cx);
        }
    }

    /// One of [`Self::pills`]: its response and what it asked for when clicked. A pill that
    /// filters is `brand` while its filter is on; the sort never is. `selected` is the page's
    /// cursor on it.
    fn pill_tool(&self, ui: &mut Ui, tool: Tool, selected: bool) -> (Response, Option<ToolAction>) {
        let view = &self.view;
        match tool {
            Tool::Sort => {
                let labels: Vec<String> = SORTS.iter().map(|(_, label, ..)| label()).collect();
                let pill = Pill::new("library_sort", tr!("library-filter-sort"), &labels, self.sort_index);
                let (response, index) = pill.show(ui, selected);
                (response, index.map(ToolAction::Sort))
            }
            Tool::Show => {
                let labels: Vec<String> = FILTERS.iter().map(|(_, label, ..)| label()).collect();
                let pill = Pill::new(
                    "library_show",
                    tr!("library-filter-progress"),
                    &labels,
                    self.filter_index,
                )
                .filtering(self.filter_index > 0);
                let (response, index) = pill.show(ui, selected);
                (response, index.map(ToolAction::Show))
            }
            Tool::Rating => {
                let mut labels = vec![tr!("library-any-rating")];
                labels.extend(self.values.ratings.iter().cloned());
                let pill = Pill::new(
                    "library_rating",
                    tr!("library-filter-rating"),
                    &labels,
                    self.rating_index,
                )
                .filtering(view.rating.is_some());
                let (response, index) = pill.show(ui, selected);
                (response, index.map(ToolAction::Rating))
            }
            Tool::Year => {
                let mut labels = vec![tr!("library-any-year")];
                labels.extend(self.years.iter().cloned());
                let pill = Pill::new("library_year", tr!("library-filter-year"), &labels, self.year_index)
                    .filtering(view.year.is_some());
                let (response, index) = pill.show(ui, selected);
                (response, index.map(ToolAction::Year))
            }
            Tool::Resolution => {
                let labels: Vec<String> = RESOLUTIONS.iter().map(|(_, label, ..)| label()).collect();
                let pill = Pill::new(
                    "library_resolution",
                    tr!("library-filter-resolution"),
                    &labels,
                    self.resolution_index,
                )
                .filtering(self.resolution_index > 0);
                let (response, index) = pill.show(ui, selected);
                (response, index.map(ToolAction::Resolution))
            }
            Tool::Values => {
                let label = value_filters::summary(view);
                let name = tr!("library-filter-values");
                let on = value_filters::chosen_count(view) > 0;
                // At least as wide as its name, so a short value doesn't pull the pills after
                // it in.
                let options = pill::Options {
                    min_width: Some(pill::control_width(ui, &name, true)),
                    ..Default::default()
                };
                let response = pill::control_with(ui, &label, &name, Some(&label), on, true, selected, options);
                let action = response.clicked().then_some(ToolAction::OpenValues);
                (response, action)
            }
            // *Clear filters* at a pill's height, so its text sits on their line.
            Tool::Clear => {
                let text = ui.painter().layout_no_wrap(
                    tr!("library-filter-clear"),
                    crate::theme::text::font(ui, "sm"),
                    egui::Color32::WHITE,
                );
                let size = vec2(text.size().x + 2. * ui.spacing().button_padding.x, pill::CONTROL_H);
                ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_height(pill::CONTROL_H);
                    self.clear_tool(ui)
                })
                .inner
            }
            Tool::Order => self.order_tool(ui, selected),
            // The phone toolbar draws its Filters pill and sheet itself.
            Tool::Filters => unreachable!("Tool::Filters is drawn by the phone toolbar"),
        }
    }

    /// The order round button: an arrow down while descending, up while ascending, and the
    /// shuffle again's tooltip while sorted by Random.
    fn order_tool(&self, ui: &mut Ui, selected: bool) -> (Response, Option<ToolAction>) {
        let icon = if self.view.descending {
            ICON_ARROW_DOWNWARD
        } else {
            ICON_ARROW_UPWARD
        };
        let tooltip = if self.view.sort == "random" {
            tr!("library-shuffle-again")
        } else if self.view.descending {
            tr!("library-sort-ascending")
        } else {
            tr!("library-sort-descending")
        };
        let response = RoundButton::icon(icon, &tooltip)
            .size(ORDER_BUTTON, 20.)
            .ringed(selected)
            .focus(button::Focus::Skip)
            .show(ui);
        let action = response.clicked().then_some(ToolAction::ToggleOrder);
        (response, action)
    }

    /// *Clear filters*, muted while nothing is filtered.
    fn clear_tool(&self, ui: &mut Ui) -> (Response, Option<ToolAction>) {
        let response = button::text(ui, &tr!("library-filter-clear"), self.filtered());
        let action = response.clicked().then_some(ToolAction::Clear);
        (response, action)
    }

    /// The jump bar: the letters in `ink_muted`, `current` (the first row's) in `brand`, and an
    /// `inset_hover` pill in `ink` under the pointer.
    ///
    /// A click on a letter jumps there; a drag along the bar scrubs through them, jumping to
    /// each letter it passes, with the letter under the finger in a `brand` bubble beside the
    /// bar, since the finger covers the bar's own.
    fn letters(&mut self, ui: &mut Ui, current: Option<char>, width: f32, cx: &mut PageCx) {
        // The letters spread down the whole grid, at 12 px each. Spotlight's bar floats over the
        // window's top, over the grid which starts under its room: they fill the bar's height. A
        // phone's bar sits beside the grid, which has already cleared the top row.
        let room = if layout::compact(ui.ctx()) {
            0.
        } else {
            layout::bar_room(ui.ctx())
        };
        let height = ui.available_height();
        let (allocated, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let bar = egui::Rect::from_min_size(allocated.min + vec2(0., room), vec2(width, (height - room).max(0.)));
        let scrub = ui.interact(bar, ui.make_persistent_id("jump_bar"), Sense::DRAG);
        let count = LETTERS.chars().count();
        let line = 12.;
        let gap = ((bar.height() - line * count as f32) / (count as f32 - 1.)).clamp(0., 16.);
        let letter_rect = |index: usize| {
            egui::Rect::from_min_size(
                egui::pos2(bar.left(), bar.top() + index as f32 * (line + gap)),
                vec2(width, line),
            )
        };
        // The scrub: the letter nearest the finger, down the bar's length, jumped to once as
        // the finger reaches it.
        if scrub.dragged()
            && let Some(pointer) = scrub.interact_pointer_pos()
        {
            let pitch = line + gap;
            let index = ((pointer.y - bar.top() - line / 2.) / pitch)
                .round()
                .clamp(0., (count - 1) as f32) as usize;
            let letter = LETTERS.chars().nth(index).unwrap_or('#');
            if self.scrubbing != Some(letter) {
                self.scrubbing = Some(letter);
                self.jump_to(letter, false, cx);
            }
        } else {
            self.scrubbing = None;
        }
        let tokens = crate::theme::tokens_of(ui);
        for (index, letter) in LETTERS.chars().enumerate() {
            let rect = letter_rect(index);
            let response = ui.interact(rect, ui.make_persistent_id(("jump_letter", letter)), Sense::CLICK);
            let is_current = self
                .scrubbing
                .map_or(current == Some(letter), |scrubbed| scrubbed == letter);
            response.widget_info(|| {
                WidgetInfo::selected(
                    Role::Button,
                    true,
                    is_current,
                    tr!("library-jump-to", letter = letter.to_string()),
                )
            });
            let hovered = response.hovered() && self.scrubbing.is_none();
            if hovered {
                let pill = rect.expand2(vec2(-4., 2.));
                ui.painter()
                    .rect_filled(pill, CornerRadius::same((pill.height() / 2.) as u8), tokens.inset_hover);
            }
            let (color, size) = match (hovered, is_current) {
                (_, true) => (tokens.brand, if layout::compact(ui.ctx()) { 11. } else { 13. }),
                (true, false) => (tokens.ink, if layout::compact(ui.ctx()) { 10. } else { 11. }),
                (false, false) => (tokens.ink_muted, if layout::compact(ui.ctx()) { 10. } else { 11. }),
            };
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                letter,
                FontId::new(size, egui::FontFamily::Proportional),
                color,
            );
            if response.clicked() {
                self.jump_to(letter, false, cx);
            }
        }
        if let Some(letter) = self.scrubbing
            && let Some(pointer) = scrub.interact_pointer_pos()
        {
            // Over the grid, clear of the finger, at the finger's height (kept on screen).
            let radius = SCRUB_BUBBLE / 2.;
            let y = pointer.y.clamp(bar.top() + radius, bar.bottom() - radius);
            let center = egui::pos2(bar.left() - SCRUB_BUBBLE_GAP - radius, y);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                ui.make_persistent_id("scrub_bubble"),
            ));
            painter.circle_filled(center, radius, tokens.brand);
            painter.text(
                center,
                Align2::CENTER_CENTER,
                letter,
                crate::theme::text::font(ui, "2xl"),
                tokens.brand_foreground,
            );
        }
    }

    /// The letter of the first row in view (the first whose cards are at least half on
    /// screen), by its first card's name; `None` until that card has arrived.
    fn current_letter(&self, card_height: f32, pitch: f32) -> Option<char> {
        let row = ((self.offset - self.header_h - card_height / 2.) / pitch)
            .ceil()
            .max(0.) as usize;
        let item = self.items.get(row * self.columns)?.as_ref()?;
        Some(letter_of(&item.name))
    }

    fn grid(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let total = self.total.unwrap_or(0);
        let letters = self.letters_shown();
        let compact = layout::compact(ui.ctx());
        let wrap_title = compact;
        let dock_room = layout::page_end(ui.ctx());
        let window = ui.available_width();
        let padding = if compact {
            layout::side(ui.ctx())
        } else {
            SPOTLIGHT_PADDING
        };
        // The cards grow to fill the row: on a phone three across with the letter bar in its
        // right margin, in Spotlight as many as sit near the poster width its window asks for.
        let gap = if compact { COMPACT_CARD_GAP } else { SPOTLIGHT_GAP };
        // Spotlight's scroll bar runs down the window's right edge, the letter bar just left of
        // it; it keeps the letters' room whether they show or not, so the columns don't change as
        // the sort does. A phone's letters sit in the grid's right margin, over the page, which
        // keeps their room only while they show.
        let scroll_room = {
            let scroll = &ui.spacing().scroll;
            scroll.bar_width + scroll.bar_inner_margin + scroll.bar_outer_margin
        };
        let (columns, scale) = if compact {
            // Give the space back to the grid when the sort has no letters.
            let letters_room = if letters { COMPACT_LETTERS_ROOM } else { 0. };
            touch_columns(window - letters_room, padding, COMPACT_CARD_MIN_W, gap)
        } else {
            // Spotlight keeps the letter bar and the scroll bar's room out of the grid, so the
            // columns don't change as the sort hides the letters.
            let bar = LETTER_BAR_W + ui.spacing().item_spacing.x + SPOTLIGHT_LETTERS_EDGE + scroll_room;
            spotlight_columns(window - bar - padding - SPOTLIGHT_RIGHT, window)
        };
        let top_gap = if compact { 16. } else { PILLS_GAP };
        self.columns = columns;
        let rows = total.div_ceil(columns);
        let text_h = if wrap_title {
            card::text_height_wrapped(ui)
        } else {
            card::text_height(ui)
        };
        let card_height = POSTER_H * scale + text_h;
        let pitch = card_height + gap;
        let viewport = (ui.available_height() - dock_room).max(0.);
        // Spotlight's bar floats over the page's top: a row or a jump scrolled up to it keeps
        // the bar's room above, which comes back with any scroll up and would cover the row and
        // its focus ring. A phone's page starts under its top row, so its scroll needs no room.
        let room = layout::bar_room(ui.ctx());
        let max_offset = self.scroll_max;
        // The header's height, from the last frame: it's drawn below, at the top of the same
        // scroll, so a jump or the cursor lands where the rows actually are.
        let header = self.header_h;
        if let Some(index) = self.scroll_to.take() {
            let top = header + (index / columns) as f32 * pitch;
            // A jump down leaves the bar away; one up brings it back over the row.
            self.offset = if top < self.offset {
                (top - if compact { 0. } else { room }).max(0.)
            } else {
                top
            };
        }
        if self.cursor.take_reveal()
            && let Some(position) = self.cursor.selected()
        {
            match position.section {
                GRID => scroll_to_row(
                    position.index,
                    &mut self.offset,
                    columns,
                    viewport,
                    card_height,
                    pitch,
                    header,
                    max_offset,
                    if compact { 0. } else { room },
                ),
                // Spotlight's title and pills are the top of the grid's scroll: the cursor going
                // up to them brings the page back to its start, where they are.
                TOOLBAR if !compact => self.offset = 0.,
                _ => {}
            }
        }
        self.offset = self.offset.clamp(0., max_offset);
        let previous_pages = std::mem::take(&mut self.visible_pages);
        let mut visible_pages = HashSet::new();
        let mut missing = Vec::new();
        let mut opened = None;
        let mut chosen = None;
        // A phone's letters run down the grid's right margin, over the page, from the rows' top:
        // the title and pills scroll above them. Spotlight's just left of the scroll bar, which
        // runs down the window's edge.
        let area = egui::Rect::from_min_size(ui.cursor().min, vec2(window, viewport));
        let rows_top = (area.top() + self.header_h - self.offset).clamp(area.top(), area.bottom());
        let mut letters_at = Some(if compact {
            let right = area.right() - COMPACT_LETTERS_ROOM;
            egui::Rect::from_min_max(egui::pos2(right, rows_top), egui::pos2(area.right(), area.bottom()))
        } else {
            let right = area.right() - scroll_room - SPOTLIGHT_LETTERS_EDGE;
            egui::Rect::from_min_max(
                egui::pos2(right - LETTER_BAR_W, area.top()),
                egui::pos2(right, area.bottom()),
            )
        });
        let mut out = egui::ScrollArea::vertical()
            .id_salt("library_grid")
            .auto_shrink([false, false])
            .max_height(viewport)
            .vertical_scroll_offset(self.offset);
        if compact {
            // A phone's pages don't show a scroll bar; the bar's room would cover the letters.
            out = out.scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
        } else {
            let bar_top = (area.top() + room).min(area.bottom());
            out = out.scroll_bar_rect(egui::Rect::from_min_max(egui::pos2(area.left(), bar_top), area.max));
            letters_at = letters_at.filter(|_| letters);
        }
        let out = out.show_viewport(ui, |ui, viewport| {
            let start = ui.cursor().min.y;
            // The bar's room, the title and the pills are the content's top, drawn here so they
            // scroll away with the page: 8 under the top row on a phone, 16 under Spotlight's bar.
            ui.add_space(if compact { room + 8. } else { room + 16. });
            self.toolbar(ui, cx);
            ui.add_space(top_gap);
            let rows_top = ui.cursor().min.y - start;
            self.header_h = rows_top;
            ui.spacing_mut().item_spacing.y = gap;
            ui.set_min_height(rows_top + rows as f32 * pitch + if compact { COMPACT_GRID_BOTTOM } else { 0. });
            let first = ((viewport.min.y - rows_top) / pitch).floor().max(0.) as usize;
            let last = ((((viewport.max.y - rows_top) / pitch).ceil()).max(0.) as usize + 1).min(rows);
            if first > 0 {
                ui.add_space(first as f32 * pitch);
            }
            self.grid_rows(
                ui,
                cx,
                first..last,
                columns,
                gap,
                padding,
                scale,
                wrap_title,
                &mut missing,
                &mut visible_pages,
                &mut opened,
                &mut chosen,
            );
        });
        self.offset = out.state.clamped_offset().y;
        self.scroll_max = (out.content_size.y - out.inner_rect.height()).max(0.);
        backdrop::scroll_edge(ui, &out);
        if letters && let Some(rect) = letters_at {
            let current = self.current_letter(card_height, pitch);
            let mut over = ui.new_child(UiBuilder::new().max_rect(rect));
            let width = if compact { COMPACT_LETTERS_ROOM } else { LETTER_BAR_W };
            self.letters(&mut over, current, width, cx);
        }
        if compact && dock_room > 0. {
            let fade = egui::Rect::from_min_max(
                egui::pos2(area.left(), area.bottom() - COMPACT_GRID_FADE),
                egui::pos2(area.right(), area.bottom()),
            );
            ui.painter().add(backdrop::fade_into(
                fade,
                ui.ctx().viewport_rect(),
                0.,
                crate::theme::tokens_of(ui),
            ));
        }
        self.visible_pages = visible_pages;
        for page in missing {
            if self.failed_pages.contains(&page) && previous_pages.contains(&page) {
                continue;
            }
            self.failed_pages.remove(&page);
            self.request_page(page, cx);
        }
        if let Some(route) = opened {
            cx.nav.push(NavRequest::Push(route));
        }
        if let Some((action, item)) = chosen {
            self.carry_out(action, &item, cx);
        }
    }

    /// The cards of rows `rows` of the grid, in the scroll area that's drawing: what's on screen
    /// is asked for, and what isn't there yet is put down as a placeholder (its page fetched when
    /// the row first shows). A card's click opens it or its menu.
    #[allow(clippy::too_many_arguments)]
    fn grid_rows(
        &mut self,
        ui: &mut Ui,
        cx: &mut PageCx,
        rows: std::ops::Range<usize>,
        columns: usize,
        gap: f32,
        padding: f32,
        scale: f32,
        wrap_title: bool,
        missing: &mut Vec<usize>,
        visible_pages: &mut HashSet<usize>,
        opened: &mut Option<Route>,
        chosen: &mut Option<(MenuAction, BaseItemDto)>,
    ) {
        let total = self.items.len();
        for row in rows {
            let start = row * columns;
            let end = (start + columns).min(total);
            if start >= end {
                continue;
            }
            visible_pages.insert(start / PAGE_SIZE);
            visible_pages.insert((end - 1) / PAGE_SIZE);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.add_space(padding);
                for (column, slot) in self.items[start..end].iter().enumerate() {
                    let index = start + column;
                    let selected = self.cursor.is_selected(GRID, index);
                    match slot {
                        Some(item) => {
                            let response = if wrap_title {
                                card::poster_scaled_wrapped(ui, &mut cx.services.images, item, scale, selected)
                            } else {
                                card::poster_scaled(ui, &mut cx.services.images, item, scale, selected)
                            };
                            if response.hovered() {
                                cx.services.prefetch.hover(Route::for_item(item));
                            }
                            if response.clicked() {
                                *opened = Some(Route::for_item(item));
                            }
                            if let Some(action) = menu::item_menu(&response, item, &cx.services.downloads) {
                                *chosen = Some((action, item.clone()));
                            }
                        }
                        None => {
                            let page = index / PAGE_SIZE;
                            if !missing.contains(&page) {
                                missing.push(page);
                            }
                            if wrap_title {
                                card::placeholder_scaled_wrapped(ui, scale);
                            } else {
                                card::placeholder_scaled(ui, scale);
                            }
                        }
                    }
                }
            });
        }
    }

    /// What a card's menu asked for: the services play it or mark it, and *Add to playlist…*
    /// opens the dialog, which this page then keeps until it's done.
    fn carry_out(&mut self, action: MenuAction, item: &BaseItemDto, cx: &mut PageCx) {
        if let Some(MenuAction::AddToPlaylist) = cx.services.carry_out(action, item) {
            self.add_to_playlist = Some(AddToPlaylist::new(cx, item));
        }
    }

    fn dialogs(&mut self, cx: &mut PageCx) {
        if let Some(dialog) = &mut self.add_to_playlist
            && !dialog.show(cx)
        {
            self.add_to_playlist = None;
        }
    }
}

impl Page for LibraryPage {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn on_key(&mut self, action: Action, cx: &mut PageCx) -> bool {
        browse::on_key(self, action, cx)
    }

    /// A letter typed on the grid jumps like the letter bar, while sorted by name.
    fn on_text(&mut self, text: &str, cx: &mut PageCx) -> bool {
        let mut chars = text.chars();
        let (Some(letter), None) = (chars.next(), chars.next()) else {
            return false;
        };
        if !letter.is_ascii_alphabetic() || !self.letters_shown() {
            return false;
        }
        // Plain letters only: Ctrl, Alt or Shift with a letter is something else (the zoom and
        // the shortcuts take theirs first).
        if !cx
            .ctx
            .input(|input| input.modifiers.matches_exact(egui::Modifiers::NONE))
        {
            return false;
        }
        self.jump_to(letter.to_ascii_uppercase(), true, cx);
        true
    }

    fn hide_cursor(&mut self) {
        self.cursor.hide();
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        self.poll(cx);
        if self.loaded_at != Some(cx.services.user_data) {
            self.loaded_at = Some(cx.services.user_data);
            self.refresh(cx);
        }
        browse::hide_on_click(&mut self.cursor, ui);
        let compact = layout::compact(ui.ctx());
        // Spotlight's title and pills are the top of the grid's scroll, below the floating bar's
        // room: they go away with the page, so no band is left under a bar that slid away. A
        // phone's too, so its frame rides the page. A page with nothing to scroll keeps them at
        // the top.
        let scrolls_header = self.total.is_some_and(|total| total > 0);
        if !scrolls_header {
            // 8 under the phone's top row, 16 over Spotlight's bar room.
            ui.add_space(layout::bar_room(ui.ctx()) + if compact { 8. } else { 16. });
        }
        if !compact {
            ui.spacing_mut().item_spacing.y = 0.;
        }
        if !scrolls_header {
            self.toolbar(ui, cx);
        }

        if self.total.is_none() {
            match &self.error {
                Some(message) => {
                    let message = message.clone();
                    if state::error(ui, message) {
                        self.retry(cx);
                    }
                }
                None => state::spinner(ui),
            }
        } else if self.total == Some(0) {
            let message = if self.filtered() {
                tr!("library-nothing-matches")
            } else {
                tr!("library-nothing-yet")
            };
            state::empty(ui, message);
        } else {
            self.grid(ui, cx);
        }

        self.dialogs(cx);
    }
}

impl Browse for LibraryPage {
    fn cursor(&mut self) -> &mut Cursor {
        &mut self.cursor
    }

    fn sections(&self) -> Vec<Section> {
        vec![
            Section::row(self.tools().len()),
            Section::grid(self.total.unwrap_or(0), self.columns),
        ]
    }

    /// Enter on a toolbar control steps or presses it; on a card it opens the item.
    fn activate(&mut self, position: Position, cx: &mut PageCx) {
        if position.section == GRID {
            if let Some(Some(item)) = self.items.get(position.index) {
                cx.nav.push(NavRequest::Push(Route::for_item(item)));
            }
            return;
        }
        let Some(tool) = self.tools().get(position.index).copied() else {
            return;
        };
        self.step(tool, cx);
    }
}

/// A sort or filter pill that opens a menu of `labels`, `chosen` checked. A sort says its choice;
/// a filter says what it filters by (`name`) until it's [`Pill::filtering`], then the choice, in
/// `brand`.
struct Pill<'a> {
    id: &'static str,
    name: String,
    labels: &'a [String],
    chosen: usize,
    /// A filter rather than a sort, and whether it's applied.
    filter: bool,
    on: bool,
}

impl<'a> Pill<'a> {
    fn new(id: &'static str, name: String, labels: &'a [String], chosen: usize) -> Self {
        Self {
            id,
            name,
            labels,
            chosen,
            filter: false,
            on: false,
        }
    }

    fn filtering(self, on: bool) -> Self {
        Self {
            filter: true,
            on,
            ..self
        }
    }

    /// The pill and the index of the line picked in its menu.
    fn show(self, ui: &mut Ui, selected: bool) -> (Response, Option<usize>) {
        let value = if self.filter && !self.on {
            self.name.clone()
        } else {
            self.labels.get(self.chosen).cloned().unwrap_or_default()
        };
        let lines: Vec<&str> = self.labels.iter().map(String::as_str).collect();
        let id = ui.make_persistent_id(self.id);
        let options = pill::Options {
            min_width: Some(self.steady_width(ui)),
            ..Default::default()
        };
        select::pill_with(
            ui,
            id,
            &self.name,
            &value,
            &lines,
            self.chosen,
            self.on,
            selected,
            options,
        )
    }

    /// The width the pill keeps whatever it shows: its widest text (the name, or any choice it
    /// can show), up to [`PILL_STEADY_MAX`], so the pills after it hardly move as the choice
    /// changes. A filter's first line ("any") is never on it: it shows its name instead.
    fn steady_width(&self, ui: &Ui) -> f32 {
        let shown = if self.filter {
            self.labels.get(1..).unwrap_or_default()
        } else {
            self.labels
        };
        std::iter::once(&self.name)
            .chain(shown)
            .map(|text| pill::control_width(ui, text, true))
            .fold(0., f32::max)
            .min(PILL_STEADY_MAX)
    }
}

/// The ids of what `query` lists, in order, less the items with any of the excluded `genres` or
/// `tags`, and only those that also have every one of the `required` genres and tags, each given
/// as the genres and tags to ask the server for (`query` already asks for one of each kind). The server can't do either itself, so it lists the items of each of those
/// values too, with the same filters bar the included ones, and they're taken off or kept.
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

/// Scrolls the cursor's row into view when a key moved it, keeping the scroll where the mouse
/// left it otherwise. A row above the viewport keeps `room` points above it, for the bar a scroll
/// up brings back.
#[allow(clippy::too_many_arguments)]
fn scroll_to_row(
    index: usize,
    offset: &mut f32,
    columns: usize,
    viewport: f32,
    card_height: f32,
    pitch: f32,
    header: f32,
    max_offset: f32,
    room: f32,
) {
    let row = index / columns;
    let top = header + row as f32 * pitch;
    if top < *offset {
        *offset = (top - room).max(0.);
    } else if top + card_height > *offset + viewport {
        *offset = top + card_height - viewport;
    }
    *offset = offset.clamp(0., max_offset);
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
