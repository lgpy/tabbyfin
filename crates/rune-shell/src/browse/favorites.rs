//! Favorites: a shelf per kind of what the user marked, each leading to the whole kind's grid.

mod all;

use jellyfin::Client;
use jellyfin::models::{BaseItemKind, ItemSortBy};
use rune::{El, Tx, col, el, text};
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::layout::{SPOTLIGHT_BAR_H, wide_scale};
use tabbyfin_core::library_query;
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use self::all::FavoritesOfPage;
use super::{Load, Page, Requests, Work, failure};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{
    Button, LANDSCAPE_W, POSTER_W, SIDE, Shape, Shelf, ShelfScroll, empty, icons, item_card, loading, place_key,
    shelf_with_action,
};

/// How many of each kind a shelf asks for.
const LIMIT: u32 = 24;
/// Posters are 112 wide, 21 apart; the backdrops and stills 214 x 120, 18 apart (at 1000 points).
const POSTER_SHELF_W: f32 = 112.;
const POSTER_GAP: f32 = 21.;
const LANDSCAPE_SHELF_W: f32 = 214.;
const LANDSCAPE_GAP: f32 = 18.;

/// The kinds the page has a shelf for, in order.
const KINDS: [BaseItemKind; 3] = [BaseItemKind::Movie, BaseItemKind::Series, BaseItemKind::Episode];

/// A shelf's title, and the title of its *See all* grid.
fn kind_title(kind: BaseItemKind) -> String {
    match kind {
        BaseItemKind::Movie => tr!("favorites-films"),
        BaseItemKind::Series => tr!("favorites-shows"),
        _ => tr!("favorites-episodes"),
    }
}

/// What *See all* is called to assistive technology: which kind it lists.
fn see_all_name(kind: BaseItemKind) -> String {
    match kind {
        BaseItemKind::Movie => tr!("favorites-see-all-films"),
        BaseItemKind::Series => tr!("favorites-see-all-shows"),
        _ => tr!("favorites-see-all-episodes"),
    }
}

/// The shelf's key and scroll state for a kind.
fn shelf_of(kind: BaseItemKind) -> (&'static str, usize) {
    match kind {
        BaseItemKind::Movie => ("favorites-films", 0),
        BaseItemKind::Series => ("favorites-shows", 1),
        _ => ("favorites-episodes", 2),
    }
}

/// What one kind's favorites are: the first few for its shelf, and how many there are in all.
#[derive(Default)]
struct OfKind {
    items: Vec<jellyfin::models::BaseItemDto>,
    total: u32,
}

/// What the page loads.
struct Favorites {
    /// In [`KINDS`]' order.
    kinds: [OfKind; 3],
}

impl Favorites {
    /// The shelves to draw: the kinds that have favorites.
    fn shelves(&self) -> Vec<(BaseItemKind, &OfKind)> {
        KINDS
            .into_iter()
            .zip(&self.kinds)
            .filter(|(_, of_kind)| !of_kind.items.is_empty())
            .collect()
    }

    /// "6 films · 4 shows": the count of each kind there is.
    fn summary(&self) -> String {
        let counts = [
            tr!("item-film-count", count = self.kinds[0].total),
            tr!("favorites-count-shows", count = self.kinds[1].total),
            tr!("item-episode-count", count = self.kinds[2].total),
        ];
        counts
            .into_iter()
            .zip(&self.kinds)
            .filter(|(_, of_kind)| of_kind.total > 0)
            .map(|(text, _)| text)
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

async fn load(client: Client) -> jellyfin::Result<Favorites> {
    let ask = |kind: BaseItemKind| {
        let client = client.clone();
        async move {
            let mut query = library_query::favorites(kind);
            query.sort_by = vec![ItemSortBy::SortName];
            query.limit = Some(LIMIT);
            client.items(&query).await.map(|result| OfKind {
                items: result.items,
                total: result.total_record_count,
            })
        }
    };
    let (films, shows, episodes) = tokio::try_join!(ask(KINDS[0]), ask(KINDS[1]), ask(KINDS[2]))?;
    Ok(Favorites {
        kinds: [films, shows, episodes],
    })
}

/// Favorites: a shelf per kind of what the user marked.
pub struct FavoritesPage {
    data: Load<Favorites>,
    loading: Option<Task<jellyfin::Result<Favorites>>>,
    scrolls: [ShelfScroll; 3],
}

impl FavoritesPage {
    /// Opens the tab and asks for each kind's favorites.
    pub fn new(requests: &Requests) -> Self {
        let mut page = Self {
            data: Load::Loading,
            loading: None,
            scrolls: std::array::from_fn(|_| ShelfScroll::default()),
        };
        page.reload(requests);
        page
    }
}

impl Page for FavoritesPage {
    fn tab(&self) -> Option<&str> {
        Some(super::bar::FAVORITES)
    }

    fn loading(&self) -> bool {
        self.loading.is_some()
    }

    fn reload(&mut self, requests: &Requests) {
        self.data = Load::Loading;
        self.loading = Some(requests.spawn(load(requests.client.clone())));
    }

    fn refresh(&mut self, requests: &Requests) {
        self.loading = Some(requests.spawn(load(requests.client.clone())));
    }

    fn poll(&mut self, work: &mut Work) -> bool {
        let Some(result) = self.loading.as_mut().and_then(Task::poll) else {
            return false;
        };
        self.loading = None;
        self.data = match result {
            Ok(favorites) => Load::Loaded(favorites),
            Err(error) => Load::Failed(work.failed(error)),
        };
        true
    }

    fn sections(&self) -> Vec<Section> {
        match &self.data {
            Load::Loaded(favorites) => favorites
                .shelves()
                .iter()
                .map(|(_, of_kind)| Section::row(of_kind.items.len() + 1))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn view(&self, _state: &State, scene: Scene) -> El {
        let look = scene.look;
        match &self.data {
            Load::Loading => el().w_full().h(scene.height).child(loading(look)),
            Load::Failed(error) => failure(look, scene.height, error),
            Load::Loaded(favorites) if favorites.shelves().is_empty() => el().w_full().h(scene.height).child(empty(
                look,
                "page-empty",
                &icons::FAVORITE_OUTLINE,
                tr!("favorites-empty"),
            )),
            Load::Loaded(favorites) => page(scene, favorites, &self.scrolls),
        }
    }
}

/// The page's title, its count and its shelves.
fn page(scene: Scene, favorites: &Favorites, scrolls: &[ShelfScroll; 3]) -> El {
    let look = scene.look;
    let mut body = col()
        .w_full()
        .shrink_by(0.)
        .pt(SPOTLIGHT_BAR_H + 16.)
        .pb(32.)
        .gap(0.)
        .child(
            col()
                .w_full()
                .px(SIDE)
                .gap(3.)
                .child(
                    text(tr!("home-favorites"))
                        .key("favorites-title")
                        .font(look.text(theme::XXL))
                        .color(look.ink),
                )
                .child(
                    text(favorites.summary())
                        .key("favorites-summary")
                        .font(look.text(theme::SM))
                        .color(look.ink_muted),
                ),
        )
        .child(el().h(20.));
    for (section, (kind, of_kind)) in favorites.shelves().into_iter().enumerate() {
        if section > 0 {
            body = body.child(el().h(14.));
        }
        body = body.child(shelf(scene, section, kind, of_kind, scrolls));
    }
    body
}

fn shelf(scene: Scene, section: usize, kind: BaseItemKind, of_kind: &OfKind, scrolls: &[ShelfScroll; 3]) -> El {
    let look = scene.look;
    let poster = kind == BaseItemKind::Movie;
    let window_scale = wide_scale(scene.width);
    let (card_w, base_gap) = if poster {
        (POSTER_SHELF_W, POSTER_GAP)
    } else {
        (LANDSCAPE_SHELF_W, LANDSCAPE_GAP)
    };
    let gap = base_gap * window_scale;
    let scale = window_scale * card_w / if poster { POSTER_W } else { LANDSCAPE_W };
    let shape = if poster { Shape::Poster } else { Shape::Landscape };
    let cards = of_kind.items.iter().enumerate().map(|(index, item)| {
        let at = Position {
            section,
            index: index + 1,
        };
        item_card(scene, item, shape, scale, at)
    });
    let name = see_all_name(kind);
    let action = Button::text(place_key(Position { section, index: 0 }), tr!("favorites-see-all"))
        .build(look)
        .label(name)
        .role("link")
        .on_press(move |state: &mut State, tx: &mut Tx| open_all(state, kind, tx));
    let (key, slot) = shelf_of(kind);
    shelf_with_action(
        scene,
        Shelf {
            key,
            title: kind_title(kind),
            link: None,
            scroll: &scrolls[slot],
            width: scene.width,
            gap,
        },
        Some(action),
        cards,
    )
}

/// Opens the grid of all favorites of `kind`.
fn open_all(state: &mut State, kind: BaseItemKind, tx: &mut Tx) {
    let Some(browser) = state.browser_mut() else {
        return;
    };
    let requests = browser.requests().clone();
    let page = FavoritesOfPage::new(kind, &requests);
    browser.push(page, tx);
}

#[cfg(test)]
mod tests;
