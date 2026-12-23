//! One kind's favorites as a grid, opened by the Favorites page's *See all*.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashSet;

use jellyfin::ItemsQuery;
use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType, ItemSortBy, QueryResult};
use rune::{El, col, el, row, text};
use tabbyfin_core::CoreError;
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::layout::{SPOTLIGHT_BAR_H, wide_scale};
use tabbyfin_core::library_query::{self, PAGE_SIZE};
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use super::{failure, kind_title};
use crate::browse::{Browser, Page, Requests, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{POSTER_H, POSTER_W, SIDE, Shape, card_height, empty, icons, item_card, picture, place_key};

const CARD_W: f32 = 112.;
const GAP: f32 = 21.;

/// One kind's favorites as a grid, a page of items at a time.
pub(super) struct FavoritesOfPage {
    kind: BaseItemKind,
    query: ItemsQuery,
    items: Vec<Option<BaseItemDto>>,
    counted: bool,
    error: Option<CoreError>,
    loads: Vec<(usize, Task<jellyfin::Result<QueryResult<BaseItemDto>>>)>,
    asked: HashSet<usize>,
    wanted: RefCell<HashSet<usize>>,
    columns: std::cell::Cell<usize>,
}

impl FavoritesOfPage {
    /// Opens the grid of `kind`'s favorites.
    pub(super) fn new(kind: BaseItemKind, requests: &Requests) -> Self {
        let mut query = library_query::favorites(kind);
        query.sort_by = vec![ItemSortBy::SortName];
        let mut page = Self {
            kind,
            query,
            items: Vec::new(),
            counted: false,
            error: None,
            loads: Vec::new(),
            asked: HashSet::new(),
            wanted: RefCell::default(),
            columns: std::cell::Cell::new(1),
        };
        page.reload(requests);
        page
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

    fn header(&self, look: Look) -> El {
        let mut title = row().items_baseline().gap(12.).child(
            text(kind_title(self.kind))
                .key("favorites-all-title")
                .font(look.text(theme::XXL))
                .color(look.ink),
        );
        if self.counted {
            let collection = match self.kind {
                BaseItemKind::Movie => Some(CollectionType::Movies),
                BaseItemKind::Series => Some(CollectionType::TvShows),
                _ => None,
            };
            title = title.child(
                text(super::super::count_text(collection, self.items.len()))
                    .key("favorites-all-count")
                    .font(look.text(theme::SM))
                    .color(look.ink_muted),
            );
        }
        title
    }
}

impl Page for FavoritesOfPage {
    fn loading(&self) -> bool {
        !self.loads.is_empty()
    }

    fn reload(&mut self, requests: &Requests) {
        self.loads.clear();
        self.asked.clear();
        self.wanted.borrow_mut().clear();
        self.items.clear();
        self.counted = false;
        self.error = None;
        self.ask(0, requests);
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

    fn view(&self, _state: &State, scene: Scene) -> El {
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
            return page.child(el().w_full().h(240.).child(empty(
                look,
                "page-empty",
                &icons::FAVORITE_OUTLINE,
                tr!("favorites-empty"),
            )));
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

/// How many posters go across `inner` points in a window `window` wide, and their scale.
fn columns(inner: f32, window: f32) -> (usize, f32) {
    let inner = inner.max(0.);
    let target = CARD_W * wide_scale(window);
    let columns = (((inner + GAP) / (target + GAP)).round() as usize).max(1);
    let card = (inner - GAP * (columns - 1) as f32) / columns as f32;
    (columns, (card / POSTER_W).max(0.1))
}
