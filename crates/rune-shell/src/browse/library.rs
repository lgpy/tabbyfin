//! A library or folder as a grid of posters, a page of items at a time as its rows come into
//! view, with the sort and progress filter it was left with (`Config::library_views`, which the
//! egui app shares).

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashSet;

use jellyfin::models::{BaseItemDto, CollectionType, QueryResult};
use jellyfin::{Error, ItemsQuery};
use rune::{Align, Cursor, El, Side, col, el, icon, row, text};
use tabbyfin_core::CoreError;
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::config::{Config, LibraryView};
use tabbyfin_core::layout::{SPOTLIGHT_BAR_H, wide_scale};
use tabbyfin_core::library_query::{self as query, FilterScope, PAGE_SIZE, PROGRESS, SORTS};
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use super::{Page, Requests, count_text, failed, failure};
use crate::screens::State;
use crate::theme::{self, Look};
use crate::widgets::{
    ASCENDING, CHECK, DESCENDING, DOWN, POSTER_H, POSTER_W, SIDE, Scene, Shape, card_height, item_card, message,
    picture,
};

const CARD_W: f32 = 112.;
const GAP: f32 = 21.;

pub struct LibraryPage {
    id: String,
    name: String,
    collection_type: Option<CollectionType>,
    view: LibraryView,
    query: ItemsQuery,
    scope: Option<FilterScope>,
    /// Every item of the library in order, `None` until the page holding it arrives.
    items: Vec<Option<BaseItemDto>>,
    /// Whether the first page has arrived, which says how many items there are.
    counted: bool,
    error: Option<CoreError>,
    loads: Vec<(usize, Task<jellyfin::Result<QueryResult<BaseItemDto>>>)>,
    /// Pages asked for since the view last changed, so none is asked for twice.
    asked: HashSet<usize>,
    /// Pages the grid's rows on screen are missing, noted as they're built.
    wanted: RefCell<HashSet<usize>>,
    menu: Option<Menu>,
    /// The columns of the last layout, for the cursor.
    columns: std::cell::Cell<usize>,
}

/// The open menu of the two over the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    Sort,
    Progress,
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
        let mut page = Self {
            id: library.id.clone(),
            name: library.name.clone(),
            collection_type: library.collection_type,
            view,
            query,
            scope,
            items: Vec::new(),
            counted: false,
            error: None,
            loads: Vec::new(),
            asked: HashSet::new(),
            wanted: RefCell::default(),
            menu: None,
            columns: std::cell::Cell::new(1),
        };
        page.reload(requests);
        page
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn loading(&self) -> bool {
        !self.loads.is_empty()
    }

    /// Asks for everything again, in the view as it is now.
    pub fn reload(&mut self, requests: &Requests) {
        // The genre, tag, rating, year and resolution filters the egui app may have saved have no
        // controls here, so the grid doesn't apply what it couldn't show; they stay saved.
        let shown = LibraryView {
            sort: self.view.sort.clone(),
            descending: self.view.descending,
            filter: self.view.filter.clone(),
            ..query::default_view()
        };
        query::apply_view(&mut self.query, &shown, &[], self.scope.as_ref());
        // Dropping the running loads cancels them.
        self.loads.clear();
        self.asked.clear();
        self.wanted.borrow_mut().clear();
        self.items.clear();
        self.counted = false;
        self.error = None;
        self.ask(0, requests);
    }

    fn ask(&mut self, page: usize, requests: &Requests) {
        if !self.asked.insert(page) {
            return;
        }
        let client = requests.client.clone();
        let query = ItemsQuery {
            start_index: Some((page * PAGE_SIZE) as u32),
            ..self.query.clone()
        };
        let load = requests.spawn(async move { client.items(&query).await });
        self.loads.push((page, load));
    }

    pub fn poll(&mut self, requests: &Requests, expired: &mut Option<Error>) -> bool {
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
                    self.counted = true;
                    let start = page * PAGE_SIZE;
                    self.items.resize(
                        (result.total_record_count as usize).max(start + result.items.len()),
                        None,
                    );
                    for (slot, item) in self.items[start..].iter_mut().zip(result.items) {
                        *slot = Some(item);
                    }
                }
                Err(error) => self.error = Some(failed(error, expired)),
            }
        }
        // A page that fails stays asked for: Retry asks for everything again.
        let wanted = std::mem::take(&mut *self.wanted.borrow_mut());
        for page in wanted {
            self.ask(page, requests);
        }
        changed
    }

    pub fn sections(&self) -> Vec<Section> {
        vec![Section::grid(self.items.len(), self.columns.get())]
    }

    /// Closes the open menu. Returns whether one was open.
    pub fn close_menu(&mut self) -> bool {
        self.menu.take().is_some()
    }

    /// Changes the view, remembers it for both shells, and asks for the library again.
    fn change(&mut self, requests: &Requests, change: impl FnOnce(&mut LibraryView)) {
        self.menu = None;
        change(&mut self.view);
        let (id, view) = (self.id.clone(), self.view.clone());
        Config::update_store(|config| {
            config.library_views.insert(id, view);
        });
        self.reload(requests);
    }

    pub fn view(&self, scene: Scene) -> El {
        let look = scene.look;
        let page = col()
            .w_full()
            .shrink_by(0.)
            .pt(SPOTLIGHT_BAR_H + 16.)
            .pb(32.)
            .px(SIDE)
            .gap(24.);
        if let Some(error) = &self.error {
            return failure(look, scene.height, error);
        }
        let page = page.child(self.header(look));
        let (columns, scale) = columns(scene.width - 2. * SIDE, scene.width);
        self.columns.set(columns);
        if !self.counted {
            let card = |_| {
                el().size(POSTER_W * scale, POSTER_H * scale)
                    .radius(theme::RADIUS)
                    .fill(look.inset_hover)
            };
            return page.child(
                row()
                    .key("page-loading")
                    .flex_wrap()
                    .gap(GAP)
                    .children((0..columns * 2).map(card)),
            );
        }
        if self.items.is_empty() {
            let words = if self.view.filter == PROGRESS[0].0 {
                tr!("library-nothing-yet")
            } else {
                tr!("library-nothing-matches")
            };
            return page.child(el().w_full().h(240.).child(message(look, "page-empty", words, false)));
        }
        let size = (POSTER_W * scale, card_height(look, POSTER_H * scale));
        page.child(
            col()
                .key("grid")
                .w_full()
                .gap(GAP)
                .virtual_grid_cols(columns)
                .virtual_grid(
                    self.items.len(),
                    size,
                    |_: &State, index| Cow::Owned(crate::widgets::place_key(Position { section: 0, index })),
                    move |state: &State, index| {
                        let cell = |browser: &super::Browser| {
                            let Some((Page::Library(page), _)) = browser.pages.last() else {
                                return None;
                            };
                            let scene = Scene {
                                look,
                                pictures: &browser.pictures,
                                hide_spoilers: browser.hide_spoilers,
                                width: 0.,
                                height: 0.,
                            };
                            Some(page.cell(scene, index, scale, &browser.requests))
                        };
                        state.browser().and_then(cell).unwrap_or_else(el)
                    },
                ),
        )
    }

    /// An item's card, or a grey one that asks for the page it's on.
    fn cell(&self, scene: Scene, index: usize, scale: f32, requests: &Requests) -> El {
        match self.items.get(index) {
            Some(Some(item)) => item_card(scene, item, Shape::Poster, scale, Position { section: 0, index }),
            _ => {
                let page = index / PAGE_SIZE;
                if !self.asked.contains(&page) && self.wanted.borrow_mut().insert(page) {
                    // Asked for in the poll the waker brings: the view only reads.
                    (requests.wake)();
                }
                el().key(crate::widgets::place_key(Position { section: 0, index }))
                    .w(POSTER_W * scale)
                    .h(card_height(scene.look, POSTER_H * scale))
                    .child(picture(scene, None, POSTER_W * scale, POSTER_H * scale, theme::RADIUS))
            }
        }
    }

    fn header(&self, look: Look) -> El {
        let mut title = row().items_baseline().gap(12.).child(
            text(self.name.clone())
                .key("library-title")
                .font(look.text(theme::XXL))
                .color(look.ink),
        );
        if self.counted {
            title = title.child(
                text(count_text(self.collection_type, self.items.len()))
                    .key("library-count")
                    .font(look.text(theme::SM))
                    .color(look.ink_muted),
            );
        }
        let sort = sort_name(&self.view.sort);
        let descending = self.view.descending;
        let (glyph, turn) = if descending {
            (&DESCENDING, tr!("library-sort-ascending"))
        } else {
            (&ASCENDING, tr!("library-sort-descending"))
        };
        let direction = el()
            .key("sort-direction")
            .size(36., 36.)
            .center()
            .radius(18.)
            .fill(look.surface)
            .border(1., look.surface_border)
            .hover_fill(look.inset_hover)
            .focusable(true)
            .press_on_return()
            .focus_ring(2., 2., look.brand)
            .cursor(Cursor::Pointer)
            .label(turn.clone())
            .help(turn)
            .on_press(|state: &mut State| change(state, |view| view.descending = !view.descending))
            .child(icon(glyph, 18.).color(look.ink));
        let sorts = SORTS.iter().map(|sort| {
            let on = sort.key == self.view.sort;
            choice(
                look,
                format!("sort-{}", sort.key),
                sort_name(sort.key),
                on,
                move |view| {
                    view.sort = sort.key.into();
                    view.descending = sort.descending;
                },
            )
        });
        let progress = PROGRESS.iter().map(|(key, _)| {
            let on = *key == self.view.filter;
            choice(look, format!("progress-{key}"), progress_name(key), on, move |view| {
                view.filter = (*key).into();
            })
        });
        let mut header = row().w_full().items_center().justify_between().child(title).child(
            row()
                .gap(8.)
                .items_center()
                .child(pill(
                    look,
                    "progress",
                    progress_name(&self.view.filter),
                    Menu::Progress,
                    self.menu,
                ))
                .child(pill(
                    look,
                    "sort",
                    tr!("library-sort-pill", name = sort),
                    Menu::Sort,
                    self.menu,
                ))
                .child(direction),
        );
        match self.menu {
            Some(Menu::Sort) => header = header.child(panel(look, "sort", sorts)),
            Some(Menu::Progress) => header = header.child(panel(look, "progress", progress)),
            None => {}
        }
        header
    }
}

fn change(state: &mut State, change: impl FnOnce(&mut LibraryView)) {
    if let Some((page, requests)) = state.browser_mut().and_then(super::Browser::open_library_page) {
        page.change(requests, change);
    }
}

/// A pill over the grid that opens a menu.
fn pill(look: Look, key: &'static str, label: String, menu: Menu, open: Option<Menu>) -> El {
    let on = open == Some(menu);
    row()
        .key(key)
        .h(36.)
        .px(14.)
        .gap(6.)
        .items_center()
        .radius(18.)
        .fill(if on { look.inset_hover } else { look.surface })
        .border(1., look.surface_border)
        .hover_fill(look.inset_hover)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 2., look.brand)
        .cursor(Cursor::Pointer)
        .on_press(move |state: &mut State| {
            if let Some((page, _)) = state.browser_mut().and_then(super::Browser::open_library_page) {
                page.menu = if page.menu == Some(menu) { None } else { Some(menu) };
            }
        })
        .child(text(label).font(look.text(theme::SM)).color(look.ink).nowrap())
        .child(icon(&DOWN, 16.).color(look.ink_muted))
}

/// The menu under `anchor`: a click outside or Escape closes it, and focus goes back to the pill.
fn panel(look: Look, anchor: &'static str, choices: impl Iterator<Item = El>) -> El {
    col()
        .key(format!("{anchor}-menu"))
        .anchored(anchor, Side::Bottom, Align::End, 6.)
        .w(220.)
        .padding(6.)
        .gap(2.)
        .radius(theme::RADIUS)
        .fill(look.surface)
        .border(1., look.surface_border)
        .shadow(6., 20., rune::Color::BLACK.alpha(0.35))
        .role("menu")
        .focus_group()
        .focus_return(anchor)
        .modal(true, |state: &mut State| {
            if let Some((page, _)) = state.browser_mut().and_then(super::Browser::open_library_page) {
                page.close_menu();
            }
        })
        .children(choices)
}

fn choice(look: Look, key: String, label: String, on: bool, set: impl Fn(&mut LibraryView) + 'static) -> El {
    let mut item = row()
        .key(key)
        .h(36.)
        .px(10.)
        .gap(8.)
        .items_center()
        .justify_between()
        .radius(8.)
        .role("menuitemradio")
        .label(label.clone())
        .focusable(true)
        .press_on_return()
        .focus_fill(look.inset_hover)
        .hover(look.inset_hover)
        .cursor(Cursor::Pointer)
        .on_press(move |state: &mut State| change(state, &set))
        .child(text(label).font(look.text(theme::SM)).color(look.ink));
    if on {
        item = item.child(icon(&CHECK, 16.).color(look.brand));
    }
    item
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
mod tests {
    use super::*;

    #[test]
    fn posters_fill_the_row_and_grow_with_the_window() {
        for window in [700., 1000., 1920.] {
            let inner = window - 2. * SIDE;
            let (columns, scale) = columns(inner, window);
            let taken = columns as f32 * POSTER_W * scale + (columns - 1) as f32 * GAP;
            assert!((taken - inner).abs() < 0.5, "{columns} posters take {taken} of {inner}");
        }
        assert_eq!(columns(920., 1000.).0, 7);
        assert!(columns(1840., 1920.).1 > columns(920., 1000.).1);
    }

    #[test]
    fn every_choice_has_its_own_name() {
        let sorts: HashSet<_> = SORTS.iter().map(|sort| sort_name(sort.key)).collect();
        assert_eq!(sorts.len(), SORTS.len());
        let progress: HashSet<_> = PROGRESS.iter().map(|(key, _)| progress_name(key)).collect();
        assert_eq!(progress.len(), PROGRESS.len());
    }
}
