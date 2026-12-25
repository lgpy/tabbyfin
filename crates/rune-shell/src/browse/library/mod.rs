//! A library or folder as a grid of posters, a page of items at a time as its rows come into
//! view, with its sort and filters (progress, rating, genres and tags, year, resolution), the
//! jump bar and remembered view (`Config::library_views`, which the egui app shares).

mod filters;
mod order;

use jellyfin::ItemsQuery;
use jellyfin::models::{BaseItemDto, CollectionType, ItemFilterValues, QueryResult};
use rune::{El, Key, KeyEvent, Phase, TextEdit, Tx, col, el, row, text};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use tabbyfin_core::CoreError;
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::config::{Config, LibraryView};
use tabbyfin_core::layout::{SPOTLIGHT_BAR_H, wide_scale};
use tabbyfin_core::library::FilterValues;
use tabbyfin_core::library_menu::{Jump, jump_target, letter_of, year_choices};
use tabbyfin_core::library_query::{self as query, FilterScope, PAGE_SIZE, PROGRESS, RESOLUTIONS, SORTS};
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use tabbyfin_engine::session::describe_core_error;

use super::{Browser, Page, Requests, Work, count_text, failure};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{
    Button, Entry, Item, POSTER_H, POSTER_W, Round, SIDE, Shape, card_height, empty, icons, item_card, picture, pill,
    pill_on, place_key, place_of, spinner,
};

const CARD_W: f32 = 118.;
const GAP: f32 = 18.;
/// The room the letter bar takes at the grid's right: the bar and the gap before it.
const LETTER_ROOM: f32 = 36.;
const LETTER_BAR_W: f32 = 28.;
/// How far the letter bar is from the window's right edge.
const LETTERS_RIGHT: f32 = 30.;
/// The jump bar's letters; `#` is the top (names starting with digits or symbols).
const LETTERS: &str = "#ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// The least and most room each letter takes down the jump bar, which goes down the window: its
/// line and the gap between letters.
const LETTER_PITCH: (f32, f32) = (17.2, 34.);
/// Where the jump bar starts below the top of the window: under the bar and the toolbar.
const LETTERS_TOP: f32 = SPOTLIGHT_BAR_H + 16. + 66.;
/// The grid is the page's first section, so its cards are keyed `at-0-…`.
const GRID: usize = 0;

/// A letter jump's counted answer.
struct JumpResult {
    letter: char,
    highlight: bool,
    total: usize,
    descending: bool,
    result: jellyfin::Result<usize>,
}

/// A library's grid, with its toolbar's filters and its jump bar.
pub struct LibraryPage {
    id: String,
    name: String,
    collection_type: Option<CollectionType>,
    view: LibraryView,
    query: ItemsQuery,
    scope: Option<FilterScope>,
    /// Every item of the library in order, `None` until the page holding it arrives.
    items: Vec<Option<BaseItemDto>>,
    /// How many items the grid has, once the first answer says.
    total: Option<usize>,
    error: Option<CoreError>,
    loads: Vec<(usize, Task<jellyfin::Result<QueryResult<BaseItemDto>>>)>,
    /// Pages asked for since the view last changed, so none is asked for twice.
    asked: HashSet<usize>,
    /// Pages after the first that failed, waiting for their rows to leave the screen and return.
    failed_pages: HashSet<usize>,
    /// The pages whose rows were on screen last, for retrying failed pages.
    visible_pages: RefCell<HashSet<usize>>,
    /// The grid's rows on screen last, for the jump bar's current letter.
    visible_rows: Cell<(usize, usize)>,
    /// Pages the grid's rows on screen are missing, noted as they're built.
    wanted: RefCell<HashSet<usize>>,
    /// The columns of the last layout, for the cursor.
    columns: Cell<usize>,
    /// The ids of the grid's items in order while genres or tags are excluded or several
    /// required; pages are fetched by id from it.
    order: Option<Vec<String>>,
    order_task: Option<Task<jellyfin::Result<Vec<String>>>>,
    /// The library's genres, tags, ratings and years, while they load.
    values: FilterValues,
    years: Vec<String>,
    values_task: Option<Task<jellyfin::Result<ItemFilterValues>>>,
    /// The genres-and-tags popover's search and keyboard highlight.
    value_search: TextEdit,
    value_highlight: Option<usize>,
    jump: Option<Task<JumpResult>>,
    /// The letter the jump bar shows as current.
    letter_current: Option<char>,
    /// The letter a drag along the jump bar is on, and where the pointer is.
    scrub: Option<(char, f32)>,
}

impl LibraryPage {
    pub fn new(library: &BaseItemDto, newest_first: bool, requests: &Requests) -> Self {
        let (query, scope) = query::folder(&library.id, library.collection_type);
        let mut view = Config::load()
            .library_views
            .get(&library.id)
            .cloned()
            .unwrap_or_else(query::default_view);
        view.upgrade();
        if newest_first {
            query::newest_first(&mut view);
        }
        let values = FilterValues {
            genres: view.genres.iter().chain(&view.exclude_genres).cloned().collect(),
            tags: view.tags.iter().chain(&view.exclude_tags).cloned().collect(),
            ratings: view.rating.iter().cloned().collect(),
        };
        let years: Vec<String> = view.year.iter().cloned().collect();
        let mut page = Self {
            id: library.id.clone(),
            name: library.name.clone(),
            collection_type: library.collection_type,
            view,
            query,
            scope,
            items: Vec::new(),
            total: None,
            error: None,
            loads: Vec::new(),
            asked: HashSet::new(),
            failed_pages: HashSet::new(),
            visible_pages: RefCell::default(),
            visible_rows: Cell::new((0, 0)),
            wanted: RefCell::default(),
            columns: Cell::new(1),
            order: None,
            order_task: None,
            values,
            years,
            values_task: None,
            value_search: TextEdit::default(),
            value_highlight: None,
            jump: None,
            letter_current: None,
            scrub: None,
        };
        page.load_filter_values(requests);
        page.reload(requests);
        page
    }

    /// Asks the server for the library's genres, tags, ratings and years.
    fn load_filter_values(&mut self, requests: &Requests) {
        let Some(scope) = &self.scope else {
            return;
        };
        let (client, parent_id, item_types) = (
            requests.client.clone(),
            scope.parent_id.clone(),
            scope.item_types.clone(),
        );
        self.values_task =
            Some(requests.spawn(async move { client.item_filter_values(&parent_id, &item_types).await }));
    }

    /// Fills the value menus from what the library has; remembered choices it no longer has
    /// stay listed, so what's applied is still shown.
    fn apply_filter_values(&mut self, values: ItemFilterValues) {
        let with_chosen = |mut found: Vec<String>, chosen: &[String]| {
            let missing: Vec<String> = chosen.iter().filter(|value| !found.contains(value)).cloned().collect();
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
        let mut years = year_choices(&values.years);
        if let Some(year) = &self.view.year
            && !years.contains(year)
        {
            years.push(year.clone());
        }
        self.years = years;
    }

    /// Whether the grid has to be ordered by id: the server matches any of the genres and tags
    /// given, while the view needs all included and none excluded.
    fn ordered(&self) -> bool {
        self.scope.is_some()
            && (self.view.genres.len() > 1
                || self.view.tags.len() > 1
                || !(self.view.exclude_genres.is_empty() && self.view.exclude_tags.is_empty()))
    }

    fn ask(&mut self, page: usize, requests: &Requests) {
        if self.asked.contains(&page) {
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
                    ..self.query.clone()
                }
            }
            None if self.ordered() => return,
            None => ItemsQuery {
                start_index: Some((page * PAGE_SIZE) as u32),
                ..self.query.clone()
            },
        };
        self.asked.insert(page);
        let client = requests.client.clone();
        let load = requests.spawn(async move { client.items(&query).await });
        self.loads.push((page, load));
    }

    /// Lists the ids of the grid's items while genres or tags are excluded or several required.
    fn request_order(&mut self, requests: &Requests) {
        let client = requests.client.clone();
        let query = ItemsQuery {
            fields: Vec::new(),
            start_index: None,
            limit: None,
            lean: true,
            ..self.query.clone()
        };
        let (genres, tags) = (self.view.exclude_genres.clone(), self.view.exclude_tags.clone());
        let required: Vec<(Vec<String>, Vec<String>)> = (self.view.genres.iter().skip(1))
            .map(|genre| (vec![genre.clone()], Vec::new()))
            .chain(self.view.tags.iter().skip(1).map(|tag| (Vec::new(), vec![tag.clone()])))
            .collect();
        self.order_task =
            Some(requests.spawn(async move { order::order(&client, query, required, genres, tags).await }));
    }

    /// The order arrived: the grid is that long, and the pages already shown are fetched again
    /// from it (all of them after a watch-data refresh, else the first).
    fn apply_order(&mut self, order: Vec<String>, requests: &Requests) {
        self.total = Some(order.len());
        self.items.resize(order.len(), None);
        self.order = Some(order);
        let mut pages: Vec<usize> = self.asked.drain().collect();
        if pages.is_empty() {
            pages.push(0);
        }
        self.loads.clear();
        self.wanted.borrow_mut().clear();
        self.failed_pages.clear();
        self.visible_pages.borrow_mut().clear();
        self.error = None;
        for page in pages {
            self.ask(page, requests);
        }
    }

    /// Changes the view, remembers it for both shells, and asks for the library again.
    fn change(&mut self, requests: &Requests, change: impl FnOnce(&mut LibraryView)) {
        change(&mut self.view);
        let (id, view) = (self.id.clone(), self.view.clone());
        Config::update_store(|config| {
            config.library_views.insert(id, view);
        });
        self.reload(requests);
    }

    /// Applies the view to the query and loads the grid from the top.
    fn reload(&mut self, requests: &Requests) {
        query::apply_view(&mut self.query, &self.view, &[], self.scope.as_ref());
        // Dropping the running loads cancels them.
        self.loads.clear();
        self.order_task = None;
        self.jump = None;
        self.asked.clear();
        self.failed_pages.clear();
        self.visible_pages.borrow_mut().clear();
        self.visible_rows.set((0, 0));
        self.scrub = None;
        self.wanted.borrow_mut().clear();
        self.items.clear();
        self.order = None;
        self.total = None;
        self.error = None;
        self.letter_current = None;
        if self.ordered() {
            self.request_order(requests);
        } else {
            self.ask(0, requests);
        }
    }

    /// Whether the letter bar shows: sorted by name, where names starting with a letter are
    /// together, with something in the grid.
    fn letters_shown(&self) -> bool {
        self.view.sort == SORTS[0].key && self.total.is_some_and(|total| total > 0)
    }

    /// The toolbar's controls, in the order the cursor walks them.
    fn tool_keys(&self) -> Vec<&'static str> {
        let mut keys = vec!["progress"];
        if !self.values.ratings.is_empty() {
            keys.push("rating");
        }
        if !(self.values.genres.is_empty() && self.values.tags.is_empty()) {
            keys.push("values");
        }
        if !self.years.is_empty() {
            keys.push("year");
        }
        if self.scope.as_ref().is_some_and(|scope| scope.resolution) {
            keys.push("resolution");
        }
        if query::filtered(&self.view) {
            keys.push("clear-filters");
        }
        keys.push("sort");
        keys.push("sort-direction");
        keys
    }

    /// Follows the grid's visible rows: notes which pages are on screen, retries a failed page
    /// when its rows come back, and updates the jump bar's current letter.
    fn report_visible(&mut self, items: Range<usize>, requests: &Requests) -> bool {
        self.visible_rows.set((items.start, items.end));
        let current: HashSet<usize> = if items.start < items.end {
            (items.start / PAGE_SIZE..=(items.end - 1) / PAGE_SIZE).collect()
        } else {
            HashSet::new()
        };
        let previous = std::mem::replace(&mut *self.visible_pages.borrow_mut(), current.clone());
        let mut changed = false;
        for page in current {
            if !previous.contains(&page) && self.failed_pages.remove(&page) {
                self.ask(page, requests);
                changed = true;
            }
        }
        changed |= self.update_letter();
        changed
    }

    /// Sets the jump bar's current letter from the first card on screen.
    fn update_letter(&mut self) -> bool {
        let letter = if self.letters_shown() {
            let (start, _) = self.visible_rows.get();
            self.items
                .get(start)
                .and_then(Option::as_ref)
                .map(|item| letter_of(&item.name))
        } else {
            None
        };
        if self.letter_current != letter {
            self.letter_current = letter;
            true
        } else {
            false
        }
    }

    fn sort_choices(&self) -> Vec<Entry> {
        let choice = |sort: &'static query::Sort| {
            let pick = move |state: &mut State, _: &mut Tx| {
                change(state, |view| {
                    view.sort = sort.key.into();
                    view.descending = sort.descending;
                });
            };
            Entry::Item(
                Item::new(format!("sort-{}", sort.key), sort_name(sort.key), pick).checked(sort.key == self.view.sort),
            )
        };
        SORTS.iter().map(choice).collect()
    }

    fn progress_choices(&self) -> Vec<Entry> {
        let choice = |&(key, _): &'static (&'static str, _)| {
            let pick = move |state: &mut State, _: &mut Tx| change(state, |view| view.filter = key.into());
            Entry::Item(Item::new(format!("progress-{key}"), progress_name(key), pick).checked(key == self.view.filter))
        };
        PROGRESS.iter().map(choice).collect()
    }

    fn rating_choices(&self) -> Vec<Entry> {
        let any = change_back(|view| view.rating = None);
        let mut entries = vec![Entry::Item(
            Item::new("rating-0", tr!("library-any-rating"), any).checked(self.view.rating.is_none()),
        )];
        for (index, rating) in self.values.ratings.iter().enumerate() {
            let value = rating.clone();
            let pick = move |state: &mut State, _: &mut Tx| {
                let value = value.clone();
                change(state, move |view| view.rating = Some(value));
            };
            entries.push(Entry::Item(
                Item::new(format!("rating-{}", index + 1), rating.clone(), pick)
                    .checked(self.view.rating.as_deref() == Some(rating.as_str())),
            ));
        }
        entries
    }

    fn year_choices(&self) -> Vec<Entry> {
        let any = change_back(|view| view.year = None);
        let mut entries = vec![Entry::Item(
            Item::new("year-0", tr!("library-any-year"), any).checked(self.view.year.is_none()),
        )];
        for (index, year) in self.years.iter().enumerate() {
            let value = year.clone();
            let pick = move |state: &mut State, _: &mut Tx| {
                let value = value.clone();
                change(state, move |view| view.year = Some(value));
            };
            entries.push(Entry::Item(
                Item::new(format!("year-{}", index + 1), year.clone(), pick)
                    .checked(self.view.year.as_deref() == Some(year.as_str())),
            ));
        }
        entries
    }

    fn resolution_choices(&self) -> Vec<Entry> {
        RESOLUTIONS
            .iter()
            .enumerate()
            .map(|(index, &(key, ..))| {
                let pick = move |state: &mut State, _: &mut Tx| {
                    let chosen = (index > 0).then(|| key.to_owned());
                    change(state, move |view| view.resolution = chosen);
                };
                let current = resolution_key(&self.view.resolution);
                Entry::Item(
                    Item::new(format!("resolution-{key}"), resolution_name(key), pick)
                        .checked(current == ((index > 0).then_some(key))),
                )
            })
            .collect()
    }

    /// An item's card, or a grey one that asks for the page it's on.
    fn cell(&self, scene: Scene, index: usize, scale: f32, requests: &Requests) -> El {
        match self.items.get(index) {
            Some(Some(item)) => item_card(scene, item, Shape::Poster, scale, Position { section: GRID, index }),
            _ => {
                let page = index / PAGE_SIZE;
                if !self.asked.contains(&page)
                    && !self.ordered()
                    && !self.failed_pages.contains(&page)
                    && self.wanted.borrow_mut().insert(page)
                {
                    // Asked for in the poll the waker brings: the view only reads.
                    (requests.wake)();
                }
                el().key(place_key(Position { section: GRID, index }))
                    .w(POSTER_W * scale)
                    .h(card_height(scene.look, POSTER_H * scale))
                    .child(picture(scene, None, POSTER_W * scale, POSTER_H * scale, theme::RADIUS))
            }
        }
    }

    fn header(&self, state: &State, look: Look) -> El {
        let mut title = row().items_baseline().gap(18.).shrink_by(0.).mr(24.).child(
            text(self.name.clone())
                .key("library-title")
                .font(look.medium(30.))
                .color(look.ink)
                .nowrap(),
        );
        if let Some(total) = self.total {
            title = title.child(
                text(count_text(self.collection_type, total))
                    .key("library-count")
                    .font(look.text(theme::SM))
                    .color(look.ink_muted),
            );
        }
        let menu = |key: &'static str, label: String, entries: fn(&LibraryPage) -> Vec<Entry>, on: bool| {
            pill_on(look, key, label, on, state.popup_open(key)).on_press(move |state: &mut State| {
                state.toggle_menu(key, move |state| {
                    state.page::<LibraryPage>().map(entries).unwrap_or_default()
                });
            })
        };
        let progress_on = self.view.filter != PROGRESS[0].0;
        let progress_label = if progress_on {
            progress_name(&self.view.filter)
        } else {
            tr!("library-filter-progress")
        };
        let rating_on = self.view.rating.is_some();
        let rating_label = self.view.rating.clone().unwrap_or_else(|| tr!("library-filter-rating"));
        let year_on = self.view.year.is_some();
        let year_label = self.view.year.clone().unwrap_or_else(|| tr!("library-filter-year"));
        let resolution_on = resolution_key(&self.view.resolution).is_some();
        let resolution_label = resolution_key(&self.view.resolution)
            .map(resolution_name)
            .unwrap_or_else(|| tr!("library-filter-resolution"));
        let values_on = filters::chosen_count(&self.view) > 0;
        let values_label = filters::summary(&self.view);
        let mut filter_pills = row().flex_wrap().gap(10.).items_center().child(title).child(on_enter(
            menu("progress", progress_label, Self::progress_choices, progress_on),
            step_progress,
        ));
        if !self.values.ratings.is_empty() {
            filter_pills = filter_pills.child(on_enter(
                menu("rating", rating_label, Self::rating_choices, rating_on),
                step_rating,
            ));
        }
        if !(self.values.genres.is_empty() && self.values.tags.is_empty()) {
            filter_pills = filter_pills.child(
                pill_on(look, "values", values_label, values_on, state.popup_open("values"))
                    .on_press(|state: &mut State| toggle_values(state))
                    .on_key(|state: &mut State, event: &KeyEvent, _: &mut Tx| {
                        if is_enter(event) {
                            toggle_values(state);
                            true
                        } else {
                            false
                        }
                    }),
            );
        }
        if !self.years.is_empty() {
            filter_pills = filter_pills.child(on_enter(
                menu("year", year_label, Self::year_choices, year_on),
                step_year,
            ));
        }
        if self.scope.as_ref().is_some_and(|scope| scope.resolution) {
            filter_pills = filter_pills.child(on_enter(
                menu("resolution", resolution_label, Self::resolution_choices, resolution_on),
                step_resolution,
            ));
        }
        if query::filtered(&self.view) {
            filter_pills = filter_pills.child(
                Button::text("clear-filters", tr!("library-filter-clear"))
                    .build(look)
                    .on_press(|state: &mut State, _: &mut Tx| change(state, clear_view)),
            );
        }
        let sort = sort_name(&self.view.sort);
        let descending = self.view.descending;
        let glyph = if descending {
            &icons::ARROW_DOWNWARD
        } else {
            &icons::ARROW_UPWARD
        };
        let hint = if self.view.sort == "random" {
            tr!("library-shuffle-again")
        } else if descending {
            tr!("library-sort-ascending")
        } else {
            tr!("library-sort-descending")
        };
        let sort_controls = row()
            .gap(8.)
            .items_center()
            .child(
                on_enter(
                    pill(look, "sort", sort.clone(), state.popup_open("sort"))
                        .label(tr!("library-sort-pill", name = sort)),
                    step_sort,
                )
                .on_press(|state: &mut State| {
                    state.toggle_menu("sort", |state| {
                        state.page::<LibraryPage>().map(Self::sort_choices).unwrap_or_default()
                    });
                }),
            )
            .child(
                Round::new("sort-direction", glyph, hint)
                    .size(38., 18.)
                    .frosted()
                    .build(look)
                    .on_press(|state: &mut State| change(state, |view| view.descending = !view.descending)),
            );
        row()
            .w_full()
            .pr(LETTER_ROOM)
            .gap(24.)
            .items_start()
            .justify_between()
            .child(filter_pills.shrink())
            .child(sort_controls.min_h(look.line(30.)).shrink_by(0.))
    }

    /// How far apart the jump bar's letters are in a window `height` tall.
    fn letter_pitch(height: f32) -> f32 {
        ((height - LETTERS_TOP - 24.) / LETTERS.len() as f32).clamp(LETTER_PITCH.0, LETTER_PITCH.1)
    }

    fn letters(&self, look: Look, pitch: f32) -> El {
        let letters = LETTERS.chars().enumerate().map(|(position, letter)| {
            let on = self.letter_current == Some(letter);
            let name = tr!("library-jump-to", letter = letter.to_string());
            el().key(format!("letter-{letter}"))
                .size(LETTER_BAR_W, 16.)
                .center()
                .radius(8.)
                .hover(look.inset_hover)
                .role("button")
                .label(name)
                .a11y_selected(on)
                .focusable(true)
                .press_on_return()
                .focus_ring(2., 1., look.brand)
                .cursor(rune::Cursor::Pointer)
                .on_press(move |state: &mut State, tx: &mut Tx| {
                    if let Some((page, requests, _)) = state.page_mut::<LibraryPage>() {
                        page.jump_to(letter, false, requests, tx);
                    }
                })
                .on_drag(move |state: &mut State, drag: &mut rune::Drag, tx: &mut Tx| {
                    let Some((page, requests, _)) = state.page_mut::<LibraryPage>() else {
                        return;
                    };
                    if drag.phase == Phase::Up || drag.cancelled() {
                        page.scrub = None;
                        return;
                    }
                    let y = position as f32 * pitch + drag.y;
                    let index = (y / pitch).floor().clamp(0., (LETTERS.len() - 1) as f32) as usize;
                    let letter = LETTERS.chars().nth(index).unwrap_or('#');
                    let y = LETTERS_TOP + y.clamp(0., pitch * LETTERS.len() as f32);
                    let changed = page.scrub.is_none_or(|(scrubbed, _)| scrubbed != letter);
                    page.scrub = Some((letter, y));
                    if changed {
                        page.jump_to(letter, false, requests, tx);
                    }
                })
                .child(
                    text(letter.to_string())
                        .font(look.fixed(if on { 13. } else { theme::XS }))
                        .color(if on { look.brand } else { look.ink_muted }),
                )
        });
        col()
            .key("letters")
            .w(LETTER_BAR_W)
            .shrink_by(0.)
            .gap(pitch - 16.)
            .items_center()
            .children(letters)
    }

    /// Scrolls to the first name starting with `letter`. Its index is the number of names before
    /// it (after it, descending), which the server counts with the grid's filters.
    fn jump_to(&mut self, letter: char, highlight: bool, requests: &Requests, tx: &mut Tx) {
        let Some(total) = self.total else {
            return;
        };
        if total == 0 {
            return;
        }
        self.letter_current = Some(letter);
        let descending = self.view.descending;
        let bound = match jump_target(letter, descending) {
            Jump::Top => return self.land(0, highlight, tx),
            Jump::Bottom => return self.land(total.saturating_sub(1), highlight, tx),
            Jump::After(bound) => bound,
        };
        // Excluding, the server's count would include the excluded items: the names before the
        // letter are listed and those in the grid counted.
        let kept: Option<HashSet<String>> = self.order.as_ref().map(|order| order.iter().cloned().collect());
        let query = ItemsQuery {
            name_less_than: Some(bound.to_string()),
            start_index: None,
            limit: if kept.is_some() { None } else { Some(0) },
            fields: Vec::new(),
            lean: true,
            ..self.query.clone()
        };
        let client = requests.client.clone();
        self.jump = Some(requests.spawn(async move {
            let result = client.items(&query).await.map(|result| match &kept {
                Some(kept) => result.items.iter().filter(|item| kept.contains(&item.id)).count(),
                None => result.total_record_count as usize,
            });
            JumpResult {
                letter,
                highlight,
                total,
                descending,
                result,
            }
        }));
    }

    fn land(&mut self, index: usize, highlight: bool, tx: &mut Tx) {
        let Some(total) = self.total else {
            return;
        };
        if total == 0 {
            return;
        }
        let index = index.min(total.saturating_sub(1));
        let key = place_key(Position { section: GRID, index });
        tx.scroll_into_view(key.clone());
        if highlight {
            tx.focus_when_shown(key, true);
        }
    }
}

/// Changes the view from a toolbar control.
fn change(state: &mut State, change: impl FnOnce(&mut LibraryView)) {
    if let Some((page, requests, _)) = state.page_mut::<LibraryPage>() {
        page.change(requests, change);
    }
}

fn change_back(apply: impl FnOnce(&mut LibraryView) + Copy + 'static) -> impl Fn(&mut State, &mut Tx) + 'static {
    move |state: &mut State, _: &mut Tx| change(state, apply)
}

/// Whether a key event is a plain Enter.
fn is_enter(event: &KeyEvent) -> bool {
    event.key == Key::Enter
        && !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo || event.mods.shift)
}

/// Runs `act` when the control is focused and Enter is pressed, stepping a picker instead of
/// opening its menu as the egui toolbar does.
fn on_enter(el: El, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    el.on_key(move |state: &mut State, event: &KeyEvent, tx: &mut Tx| {
        if is_enter(event) {
            act(state, tx);
            true
        } else {
            false
        }
    })
}

fn step_sort(state: &mut State, _: &mut Tx) {
    let Some((key, descending)) = state.page::<LibraryPage>().map(|page| {
        let index = SORTS.iter().position(|sort| sort.key == page.view.sort).unwrap_or(0);
        let next = &SORTS[(index + 1) % SORTS.len()];
        (next.key, next.descending)
    }) else {
        return;
    };
    change(state, move |view| {
        view.sort = key.into();
        view.descending = descending;
    });
}

fn step_progress(state: &mut State, _: &mut Tx) {
    let Some(key) = state.page::<LibraryPage>().map(|page| {
        let index = PROGRESS
            .iter()
            .position(|(key, _)| *key == page.view.filter)
            .unwrap_or(0);
        PROGRESS[(index + 1) % PROGRESS.len()].0
    }) else {
        return;
    };
    change(state, move |view| view.filter = key.into());
}

fn step_rating(state: &mut State, _: &mut Tx) {
    let Some(next) = state.page::<LibraryPage>().map(|page| {
        let len = page.values.ratings.len() + 1;
        let current = page
            .view
            .rating
            .as_ref()
            .and_then(|rating| page.values.ratings.iter().position(|value| value == rating))
            .map_or(0, |index| index + 1);
        let next = (current + 1) % len;
        if next == 0 {
            None
        } else {
            page.values.ratings.get(next - 1).cloned()
        }
    }) else {
        return;
    };
    change(state, move |view| view.rating = next);
}

fn step_year(state: &mut State, _: &mut Tx) {
    let Some(next) = state.page::<LibraryPage>().map(|page| {
        let len = page.years.len() + 1;
        let current = page
            .view
            .year
            .as_ref()
            .and_then(|year| page.years.iter().position(|value| value == year))
            .map_or(0, |index| index + 1);
        let next = (current + 1) % len;
        if next == 0 {
            None
        } else {
            page.years.get(next - 1).cloned()
        }
    }) else {
        return;
    };
    change(state, move |view| view.year = next);
}

fn step_resolution(state: &mut State, _: &mut Tx) {
    let Some(next) = state.page::<LibraryPage>().map(|page| {
        let current = resolution_key(&page.view.resolution)
            .and_then(|key| RESOLUTIONS.iter().position(|(name, ..)| *name == key))
            .unwrap_or(0);
        let next = (current + 1) % RESOLUTIONS.len();
        (next > 0).then(|| RESOLUTIONS[next].0.to_owned())
    }) else {
        return;
    };
    change(state, move |view| view.resolution = next);
}

/// Opens or closes the genres-and-tags popover, clearing its search each time it opens.
fn toggle_values(state: &mut State) {
    if !state.popup_open("values")
        && let Some((page, _, _)) = state.page_mut::<LibraryPage>()
    {
        page.value_search = TextEdit::default();
        page.value_highlight = None;
    }
    state.toggle_panel("values", filters::panel);
}

/// Clears every filter but keeps the sort.
fn clear_view(view: &mut LibraryView) {
    view.filter = PROGRESS[0].0.into();
    (view.year, view.rating, view.resolution) = (None, None, None);
    view.genres.clear();
    view.tags.clear();
    view.exclude_genres.clear();
    view.exclude_tags.clear();
}

/// The known resolution key a view saves, if it's one this version offers.
fn resolution_key(resolution: &Option<String>) -> Option<&'static str> {
    let saved = resolution.as_deref()?;
    RESOLUTIONS
        .iter()
        .skip(1)
        .map(|&(key, ..)| key)
        .find(|&key| key == saved)
}

fn resolution_name(key: &str) -> String {
    match key {
        "4k" => "4K".to_owned(),
        "hd" => "HD".to_owned(),
        "sd" => "SD".to_owned(),
        _ => tr!("library-resolution-any"),
    }
}

impl Page for LibraryPage {
    fn tab(&self) -> Option<&str> {
        Some(&self.id)
    }

    fn loading(&self) -> bool {
        !self.loads.is_empty() || self.order_task.is_some() || self.values_task.is_some()
    }

    fn reload(&mut self, requests: &Requests) {
        self.reload(requests);
    }

    fn refresh(&mut self, requests: &Requests) {
        if self.order.is_some() {
            self.loads.clear();
            self.request_order(requests);
            return;
        }
        let pages: Vec<usize> = self.asked.drain().collect();
        self.loads.clear();
        self.failed_pages.clear();
        self.wanted.borrow_mut().clear();
        for page in pages {
            self.ask(page, requests);
        }
    }

    fn poll(&mut self, work: &mut Work) -> bool {
        let mut changed = false;
        let mut finished = Vec::new();
        self.loads.retain_mut(|(page, load)| match load.poll() {
            Some(result) => {
                finished.push((*page, result));
                false
            }
            None => true,
        });
        for (page, result) in finished {
            changed = true;
            match result {
                Ok(result) => {
                    if self.order.is_some() {
                        let start = page * PAGE_SIZE;
                        let end = (start + PAGE_SIZE).min(self.order.as_ref().map_or(0, Vec::len));
                        let at: HashMap<&str, usize> = self
                            .order
                            .as_ref()
                            .map(|order| {
                                order[start.min(end)..end]
                                    .iter()
                                    .enumerate()
                                    .map(|(offset, id)| (id.as_str(), start + offset))
                                    .collect()
                            })
                            .unwrap_or_default();
                        for item in result.items {
                            if let Some(&index) = at.get(item.id.as_str())
                                && let Some(slot) = self.items.get_mut(index)
                            {
                                *slot = Some(item);
                            }
                        }
                    } else {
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
                }
                Err(error) => {
                    let shown = work.failed(error);
                    if self.total.is_none() {
                        self.error = Some(shown);
                    } else {
                        tracing::warn!("couldn't load a page of the library: {}", describe_core_error(&shown));
                        self.asked.remove(&page);
                        self.failed_pages.insert(page);
                    }
                }
            }
        }
        changed |= self.update_letter();
        if let Some(result) = self.order_task.as_mut().and_then(Task::poll) {
            self.order_task = None;
            changed = true;
            match result {
                Ok(order) => self.apply_order(order, work.requests),
                Err(error) => self.error = Some(work.failed(error)),
            }
        }
        if let Some(result) = self.values_task.as_mut().and_then(Task::poll) {
            self.values_task = None;
            match result {
                Ok(values) => {
                    changed = true;
                    self.apply_filter_values(values);
                }
                Err(error) => tracing::warn!("couldn't load the library's genres and years: {error}"),
            }
        }
        if let Some(result) = self.jump.as_mut().and_then(Task::poll) {
            self.jump = None;
            changed = true;
            match result.result {
                Ok(before) => {
                    let index = if result.descending {
                        result.total.saturating_sub(before)
                    } else {
                        before
                    };
                    self.letter_current = Some(result.letter);
                    self.land(index, result.highlight, work.tx);
                }
                Err(error) => tracing::warn!("couldn't find where {} starts: {error}", result.letter),
            }
        }
        let wanted = std::mem::take(&mut *self.wanted.borrow_mut());
        for page in wanted {
            self.ask(page, work.requests);
        }
        changed
    }

    fn sections(&self) -> Vec<Section> {
        vec![Section::grid(self.total.unwrap_or(0), self.columns.get())]
    }

    fn on_key(&mut self, event: &KeyEvent, work: &mut Work) -> bool {
        if work.menu_open {
            return false;
        }
        let mods = event.mods;
        if mods.cmd || mods.ctrl || mods.alt || mods.logo || mods.shift {
            return false;
        }
        match &event.key {
            Key::Text(typed) => {
                let mut chars = typed.chars();
                let (Some(letter), None) = (chars.next(), chars.next()) else {
                    return false;
                };
                if !letter.is_ascii_alphabetic() || !self.letters_shown() {
                    return false;
                }
                self.jump_to(letter.to_ascii_uppercase(), true, work.requests, work.tx);
                true
            }
            Key::Up => {
                let Some(at) = work.tx.focused().and_then(place_of) else {
                    return false;
                };
                let columns = self.columns.get().max(1);
                if at.section != GRID || at.index >= columns {
                    return false;
                }
                let keys = self.tool_keys();
                if let Some(key) = keys.get(at.index.min(keys.len().saturating_sub(1))) {
                    work.tx.focus(*key, true);
                    true
                } else {
                    false
                }
            }
            Key::Home => {
                if self.total.is_some_and(|total| total > 0) {
                    self.land(0, true, work.tx);
                    true
                } else {
                    false
                }
            }
            Key::End => {
                if let Some(total) = self.total.filter(|total| *total > 0) {
                    self.land(total - 1, true, work.tx);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn view(&self, state: &State, scene: Scene) -> El {
        let look = scene.look;
        let page = col()
            .w_full()
            .shrink_by(0.)
            .pt(SPOTLIGHT_BAR_H + 16.)
            .pb(32.)
            .px(SIDE)
            .gap(28.);
        let page = page.child(self.header(state, look));
        if let Some(error) = &self.error {
            return page.child(failure(look, scene.height, error));
        }
        let (columns, scale) = self.grid_columns(scene);
        self.columns.set(columns);
        let total = match self.total {
            None => {
                return page.child(
                    el().key("page-loading")
                        .w_full()
                        .h(260.)
                        .center()
                        .child(spinner(look.brand, 32.)),
                );
            }
            Some(0) => {
                let words = if query::filtered(&self.view) {
                    tr!("library-nothing-matches")
                } else {
                    tr!("library-nothing-yet")
                };
                let mut empty_state = col()
                    .w_full()
                    .gap(16.)
                    .items_center()
                    .child(el().w_full().h(240.).child(empty(look, "page-empty", words)));
                if query::filtered(&self.view) {
                    empty_state = empty_state.child(
                        Button::quiet("empty-clear-filters", tr!("library-filter-clear"))
                            .build(look)
                            .on_press(|state: &mut State, _: &mut Tx| change(state, clear_view)),
                    );
                }
                return page.child(empty_state);
            }
            Some(total) => total,
        };
        let size = (POSTER_W * scale, card_height(look, POSTER_H * scale));
        let grid = col()
            .key("grid")
            .w_full()
            .gap(GAP)
            .virtual_grid_cols(columns)
            .on_visible_rows(|state: &mut State, rows: Range<usize>| {
                let Some((page, requests, _)) = state.page_mut::<LibraryPage>() else {
                    return false;
                };
                page.report_visible(rows, requests)
            })
            .virtual_grid(
                total,
                size,
                |_: &State, index| Cow::Owned(place_key(Position { section: GRID, index })),
                move |state: &State, index| {
                    let cell = |browser: &Browser| {
                        let page = browser.page::<LibraryPage>()?;
                        Some(page.cell(browser.scene(look), index, scale, browser.requests()))
                    };
                    state.browser().and_then(cell).unwrap_or_else(el)
                },
            );
        page.child(grid)
    }

    fn overlay(&self, _state: &State, scene: Scene) -> Vec<El> {
        if !self.letters_shown() {
            return Vec::new();
        }
        let look = scene.look;
        let pitch = Self::letter_pitch(scene.height);
        let mut overlay = vec![
            self.letters(look, pitch)
                .pin(None, Some(LETTERS_TOP), Some(LETTERS_RIGHT), None),
        ];
        if let Some((letter, y)) = self.scrub {
            let top = (y - 28.).clamp(LETTERS_TOP, LETTERS_TOP + pitch * LETTERS.len() as f32 - 56.);
            overlay.push(
                el().key("letter-bubble")
                    .size(56., 56.)
                    .center()
                    .radius(28.)
                    .fill(look.brand)
                    .pin(None, Some(top), Some(LETTERS_RIGHT + LETTER_BAR_W + 24.), None)
                    .child(
                        text(letter.to_string())
                            .font(look.text(theme::XXL))
                            .color(look.brand_foreground),
                    ),
            );
        }
        overlay
    }
}

impl LibraryPage {
    fn grid_columns(&self, scene: Scene) -> (usize, f32) {
        columns(scene.width - 2. * SIDE - LETTER_ROOM, scene.width)
    }
}

/// A sort's name; one this version doesn't know sorts by name.
fn sort_name(key: &str) -> String {
    match key {
        "added" => tr!("library-sort-added"),
        "released" => tr!("library-sort-released"),
        "rating" => tr!("library-sort-rating"),
        "runtime" => tr!("library-sort-runtime"),
        "random" => tr!("library-sort-random"),
        _ => tr!("library-sort-name"),
    }
}

fn progress_name(key: &str) -> String {
    match key {
        "unwatched" => tr!("library-progress-unwatched"),
        "watched" => tr!("library-progress-watched"),
        "in-progress" => tr!("library-progress-in-progress"),
        _ => tr!("library-progress-any"),
    }
}

/// How many posters go across `inner` points in a window `window` wide, and their scale.
fn columns(inner: f32, window: f32) -> (usize, f32) {
    let inner = inner.max(0.);
    let target = CARD_W * wide_scale(window);
    let columns = (((inner + GAP) / (target + GAP)).round() as usize).max(1);
    let card = (inner - GAP * (columns - 1) as f32) / columns as f32;
    (columns, (card / POSTER_W).max(0.1))
}

#[cfg(test)]
mod behavior;

#[cfg(test)]
mod tests {
    use tabbyfin_core::library_menu::letter_of;

    use super::*;

    #[test]
    fn posters_fill_the_row_and_grow_with_the_window() {
        for window in [700., 1000., 1920.] {
            let inner = window - 2. * SIDE - LETTER_ROOM;
            let (columns, scale) = columns(inner, window);
            let taken = columns as f32 * POSTER_W * scale + (columns - 1) as f32 * GAP;
            assert!((taken - inner).abs() < 0.5, "{columns} posters take {taken} of {inner}");
        }
        assert_eq!(columns(1000. - 2. * SIDE - LETTER_ROOM, 1000.).0, 6);
        assert_eq!(columns(1920. - 2. * SIDE - LETTER_ROOM, 1920.).0, 9);
        let narrow = columns(1000. - 2. * SIDE - LETTER_ROOM, 1000.).1;
        let wide = columns(1920. - 2. * SIDE - LETTER_ROOM, 1920.).1;
        assert!(wide > narrow);
    }

    #[test]
    fn every_choice_has_its_own_name() {
        let sorts: HashSet<_> = SORTS.iter().map(|sort| sort_name(sort.key)).collect();
        assert_eq!(sorts.len(), SORTS.len());
        let progress: HashSet<_> = PROGRESS.iter().map(|(key, _)| progress_name(key)).collect();
        assert_eq!(progress.len(), PROGRESS.len());
        assert_eq!(resolution_name("4k"), "4K");
        assert_eq!(resolution_name("hd"), "HD");
        assert_eq!(resolution_name("sd"), "SD");
        assert_eq!(resolution_key(&Some("unknown".into())), None);
    }

    #[test]
    fn the_values_button_says_whats_chosen() {
        let mut view = LibraryView::default();
        assert_eq!(filters::summary(&view), "Genres and tags");
        view.genres.push("Comedy".to_owned());
        view.exclude_tags.push("4K".to_owned());
        assert_eq!(filters::summary(&view), "Comedy, Not 4K");
        view.tags.push("Kids".to_owned());
        assert_eq!(filters::summary(&view), "3 filters");
    }

    #[test]
    fn clearing_keeps_the_sort() {
        let mut view = LibraryView {
            sort: "rating".into(),
            descending: true,
            filter: "watched".into(),
            genres: vec!["Drama".into()],
            year: Some("2020s".into()),
            rating: Some("PG".into()),
            resolution: Some("hd".into()),
            ..LibraryView::default()
        };
        clear_view(&mut view);
        assert_eq!(view.sort, "rating");
        assert!(view.descending);
        assert!(!query::filtered(&view));
    }

    #[test]
    fn a_letter_is_under_its_first_letter() {
        assert_eq!(letter_of("The Matrix"), 'M');
        assert_eq!(letter_of("2001"), '#');
    }
}
