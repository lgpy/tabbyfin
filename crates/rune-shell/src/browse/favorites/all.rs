//! One kind's favorites as a grid, opened by the Favorites page's *See all*.
//!
//! It is the library page over the favorites of one kind: the same sort and progress filter,
//! remembered under `favorites-<kind>`, and no genres or years to offer.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use jellyfin::ItemsQuery;
use jellyfin::models::{BaseItemDto, BaseItemKind, ItemFilter, QueryResult};
use rune::{El, Tx, col, el, row, text};
use tabbyfin_core::CoreError;
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::config::{Config, LibraryView};
use tabbyfin_core::layout::{SPOTLIGHT_BAR_H, wide_scale};
use tabbyfin_core::library_query::{self, PAGE_SIZE, PROGRESS, SORTS};
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use super::{failure, kind_title};
use crate::browse::{Browser, Page, Requests, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{
    Entry, Item, POSTER_H, POSTER_W, Round, SIDE, Shape, card_height, empty, icons, item_card, picture, pill, place_key,
};

const CARD_W: f32 = 112.;
const GAP: f32 = 21.;

/// One kind's favorites as a grid, a page of items at a time.
pub(super) struct FavoritesOfPage {
    kind: BaseItemKind,
    /// Key for the remembered sort and filter.
    view_key: String,
    view: LibraryView,
    query: ItemsQuery,
    items: Vec<Option<BaseItemDto>>,
    counted: bool,
    error: Option<CoreError>,
    loads: Vec<(usize, Task<jellyfin::Result<QueryResult<BaseItemDto>>>)>,
    asked: HashSet<usize>,
    wanted: RefCell<HashSet<usize>>,
    columns: Cell<usize>,
}

impl FavoritesOfPage {
    /// Opens the grid of `kind`'s favorites.
    pub(super) fn new(kind: BaseItemKind, requests: &Requests) -> Self {
        let view_key = format!("favorites-{}", kind.as_str().unwrap_or_default());
        let mut view = Config::load()
            .library_views
            .get(&view_key)
            .cloned()
            .unwrap_or_else(library_query::default_view);
        view.upgrade();
        let mut page = Self {
            kind,
            view_key,
            view,
            query: library_query::favorites(kind),
            items: Vec::new(),
            counted: false,
            error: None,
            loads: Vec::new(),
            asked: HashSet::new(),
            wanted: RefCell::default(),
            columns: Cell::new(1),
        };
        page.reload(requests);
        page
    }

    fn apply(&mut self) {
        library_query::apply_view(&mut self.query, &self.view, &[ItemFilter::IsFavorite], None);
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
        self.loads
            .push((page, requests.spawn(async move { client.items(&query).await })));
    }

    /// Changes the view, remembers it for both shells, and asks for the grid again.
    fn change(&mut self, requests: &Requests, change: impl FnOnce(&mut LibraryView)) {
        change(&mut self.view);
        let (key, view) = (self.view_key.clone(), self.view.clone());
        Config::update_store(|config| {
            config.library_views.insert(key, view);
        });
        self.reload(requests);
    }

    fn cell(&self, scene: Scene, index: usize, scale: f32, requests: &Requests) -> El {
        match self.items.get(index) {
            Some(Some(item)) => item_card(scene, item, Shape::Poster, scale, Position { section: 0, index }),
            _ => {
                let page = index / PAGE_SIZE;
                if !self.asked.contains(&page) && self.wanted.borrow_mut().insert(page) {
                    (requests.wake)();
                }
                el().key(place_key(Position { section: 0, index }))
                    .w(POSTER_W * scale)
                    .h(card_height(scene.look, POSTER_H * scale))
                    .child(picture(scene, None, POSTER_W * scale, POSTER_H * scale, theme::RADIUS))
            }
        }
    }

    fn header(&self, state: &State, look: Look) -> El {
        let mut title = row().items_baseline().gap(12.).child(
            text(kind_title(self.kind))
                .key("favorites-all-title")
                .font(look.text(theme::XXL))
                .color(look.ink),
        );
        if self.counted {
            title = title.child(
                text(tr!("library-item-count", count = self.items.len()))
                    .key("favorites-all-count")
                    .font(look.text(theme::SM))
                    .color(look.ink_muted),
            );
        }
        let sort = sort_name(&self.view.sort);
        let descending = self.view.descending;
        let (glyph, turn) = if descending {
            (&icons::ARROW_DOWNWARD, tr!("library-sort-ascending"))
        } else {
            (&icons::ARROW_UPWARD, tr!("library-sort-descending"))
        };
        let menu = |key: &'static str, label: String, entries: fn(&FavoritesOfPage) -> Vec<Entry>| {
            pill(look, key, label, state.popup_open(key)).on_press(move |state: &mut State| {
                state.toggle_menu(key, move |state| {
                    state.page::<FavoritesOfPage>().map(entries).unwrap_or_default()
                });
            })
        };
        let controls = row()
            .gap(8.)
            .items_center()
            .child(menu(
                "progress",
                progress_name(&self.view.filter),
                Self::progress_choices,
            ))
            .child(menu("sort", tr!("library-sort-pill", name = sort), Self::sort_choices))
            .child(
                Round::new("sort-direction", glyph, turn)
                    .size(36., 18.)
                    .frosted()
                    .build(look)
                    .on_press(|state: &mut State| change(state, |view| view.descending = !view.descending)),
            );
        row()
            .w_full()
            .items_center()
            .justify_between()
            .child(title)
            .child(controls)
    }

    fn sort_choices(&self) -> Vec<Entry> {
        let choice = |sort: &'static library_query::Sort| {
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
}

impl Page for FavoritesOfPage {
    fn loading(&self) -> bool {
        !self.loads.is_empty()
    }

    fn reload(&mut self, requests: &Requests) {
        self.apply();
        self.loads.clear();
        self.asked.clear();
        self.wanted.borrow_mut().clear();
        self.items.clear();
        self.counted = false;
        self.error = None;
        self.ask(0, requests);
    }

    fn refresh(&mut self, requests: &Requests) {
        let mut pages: Vec<usize> = self.asked.iter().copied().collect();
        pages.sort_unstable();
        if pages.is_empty() {
            pages.push(0);
        }
        self.loads.clear();
        self.asked.clear();
        self.wanted.borrow_mut().clear();
        self.error = None;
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
                Err(error) => self.error = Some(work.failed(error)),
            }
        }
        let wanted = std::mem::take(&mut *self.wanted.borrow_mut());
        for page in wanted {
            self.ask(page, work.requests);
        }
        changed
    }

    fn sections(&self) -> Vec<Section> {
        vec![Section::grid(self.items.len(), self.columns.get())]
    }

    fn view(&self, state: &State, scene: Scene) -> El {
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
        let page = page.child(self.header(state, look));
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
            return page.child(
                el().w_full()
                    .h(240.)
                    .child(empty(look, "page-empty", &icons::MOVIE, words)),
            );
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
                    |_: &State, index| Cow::Owned(place_key(Position { section: 0, index })),
                    move |state: &State, index| {
                        let cell = |browser: &Browser| {
                            let page = browser.page::<FavoritesOfPage>()?;
                            Some(page.cell(browser.scene(look), index, scale, browser.requests()))
                        };
                        state.browser().and_then(cell).unwrap_or_else(el)
                    },
                ),
        )
    }
}

fn change(state: &mut State, change: impl FnOnce(&mut LibraryView)) {
    if let Some((page, requests, _)) = state.page_mut::<FavoritesOfPage>() {
        page.change(requests, change);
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
