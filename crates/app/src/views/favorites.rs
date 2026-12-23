//! Favorites: what the user marked as theirs, the desktop bar's last tab.
//!
//! The title at 34 and "6 films · 4 shows" under it, then a shelf per kind (*Films* as posters,
//! *Shows* as backdrop cards, *Episodes* as stills), each with *See all*, which opens that kind's
//! favorites as a grid (`Route::FavoritesOf`, the library page with a favorites source). A kind
//! with nothing marked has no shelf; with nothing at all the page says so. On a phone the shelves
//! are the same, one column of sideways rows at the page's 16-point sides: posters 112 wide,
//! shows and episodes 220 × 124, 12 apart.
//!
//! It's built like Home (`views/home.rs`): a [`Task`] polled in `show`, the loader's palette for
//! what it waits for and what it shows when there's nothing, and the browse cursor over its
//! shelves, one section each. The cards grow with the window (`layout::wide_scale`), so a wide
//! window isn't a few cards and a lot of nothing.

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, ItemFilter, ItemSortBy};
use jellyfin::{Client, ItemsQuery};

use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::i18n::tr;
use crate::keys::{Action, Scope};
use crate::layout;
use crate::nav::{NavRequest, Route};
use crate::task::Task;
use crate::views::dialogs::AddToPlaylist;
use crate::views::{Page, PageCx};
use crate::widgets::menu::{self, MenuAction};
use crate::widgets::shelf::{self, SeeAll};
use crate::widgets::text::{LANDSCAPE_W, Load, POSTER_W};
use crate::widgets::{backdrop, card, label, state};

/// How many of each kind a shelf asks for.
const LIMIT: u32 = 24;
const FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];
/// The page's words and shelves start at x 40, and a shelf's cards sit 4 under its title.
const PADDING: f32 = 40.;
const TITLE_GAP: f32 = 4.;
/// Between a shelf and the next one's title.
const SHELF_GAP: f32 = 14.;
/// Posters are 112 wide, 21 apart; the backdrops and stills 214 × 120, 18 apart (at 1000 points).
const POSTER_SHELF_W: f32 = 112.;
const POSTER_GAP: f32 = 21.;
const LANDSCAPE_SHELF_W: f32 = 214.;
const LANDSCAPE_GAP: f32 = 18.;
/// A phone's shelves: posters 112 wide, shows and episodes 220 × 124, 12 apart, 12 under a title.
const PHONE_POSTER_GAP: f32 = 12.;
const PHONE_LANDSCAPE_W: f32 = 220.;
const PHONE_LANDSCAPE_GAP: f32 = 12.;
const PHONE_TITLE_GAP: f32 = 12.;

/// The kinds the page has a shelf for, in order.
const KINDS: [BaseItemKind; 3] = [BaseItemKind::Movie, BaseItemKind::Series, BaseItemKind::Episode];

/// A shelf's title, and the title of its *See all* grid.
pub fn kind_title(kind: BaseItemKind) -> String {
    match kind {
        BaseItemKind::Movie => tr!("favorites-films"),
        BaseItemKind::Series => tr!("favorites-shows"),
        _ => tr!("favorites-episodes"),
    }
}

/// What one kind's favorites are: the first few for its shelf, and how many there are in all.
#[derive(Default)]
struct OfKind {
    items: Vec<BaseItemDto>,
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
            let query = ItemsQuery {
                include_item_types: vec![kind],
                recursive: true,
                filters: vec![ItemFilter::IsFavorite],
                sort_by: vec![ItemSortBy::SortName],
                fields: FIELDS.to_vec(),
                limit: Some(LIMIT),
                ..Default::default()
            };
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

pub struct FavoritesPage {
    data: Load<Favorites>,
    loading: Option<Task<jellyfin::Result<Favorites>>>,
    /// The `services.user_data` the data was loaded at.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// *Add to playlist…* from a card's menu, while it's open.
    add_to_playlist: Option<AddToPlaylist>,
}

impl Default for FavoritesPage {
    fn default() -> Self {
        Self {
            data: Load::Loading,
            loading: None,
            loaded_at: None,
            cursor: Cursor::default(),
            add_to_playlist: None,
        }
    }
}

impl Page for FavoritesPage {
    fn title(&self) -> String {
        tr!("home-favorites")
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn on_key(&mut self, action: Action, cx: &mut PageCx) -> bool {
        browse::on_key(self, action, cx)
    }

    fn hide_cursor(&mut self) {
        self.cursor.hide();
    }

    fn show(&mut self, ui: &mut egui::Ui, cx: &mut PageCx) {
        if self.loaded_at != Some(cx.services.user_data) {
            self.loaded_at = Some(cx.services.user_data);
            let client = cx.services.session.client.clone();
            self.loading = Some(Task::spawn(cx.ctx, load(client)));
        }
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            self.data = match result {
                Ok(favorites) => Load::Loaded(favorites),
                Err(err) => Load::Failed(cx.services.handle_error(&err)),
            };
        }
        browse::hide_on_click(&mut self.cursor, ui);

        match &self.data {
            Load::Loading => state::spinner(ui),
            Load::Failed(message) => {
                let retry = state::error(ui, message.clone());
                if retry {
                    self.data = Load::Loading;
                    self.loaded_at = None;
                }
            }
            Load::Loaded(favorites) if favorites.shelves().is_empty() => {
                state::empty(ui, tr!("favorites-empty"));
            }
            Load::Loaded(favorites) => show_shelves(ui, favorites, &mut self.cursor, &mut self.add_to_playlist, cx),
        }

        if let Some(dialog) = &mut self.add_to_playlist
            && !dialog.show(cx)
        {
            self.add_to_playlist = None;
        }
    }
}

/// What the cards asked for this frame, carried out once the page is drawn.
#[derive(Default)]
struct Asked {
    open: Option<Route>,
    menu: Option<(MenuAction, BaseItemDto)>,
}

/// The page's title, its count and its shelves.
fn show_shelves(
    ui: &mut egui::Ui,
    favorites: &Favorites,
    cursor: &mut Cursor,
    dialog: &mut Option<AddToPlaylist>,
    cx: &mut PageCx,
) {
    let moved = cursor.take_reveal();
    let selected = cursor.selected();
    let mut target = None;
    let mut asked = Asked::default();
    let scale = layout::wide_scale(ui.available_width());
    let compact = layout::compact(ui.ctx());
    let side = if compact { layout::side(ui.ctx()) } else { PADDING };
    let area = crate::smooth_scroll::page(ui, egui::ScrollArea::vertical(), |ui| {
        // Spotlight's bar floats over the page: its room is the top of the content, so it goes
        // with the page's scroll. A phone's top row floats over it too, 8 above its title.
        ui.add_space(layout::bar_room(ui.ctx()));
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: if compact { 8 } else { 16 },
                bottom: (crate::theme::SPACE.xl + layout::page_end(ui.ctx())) as i8,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.;
                        ui.label(label::page_title(ui, tr!("home-favorites")));
                        ui.label(label::muted(ui, favorites.summary()));
                    });
                });
                ui.add_space(20.);
                let downloads = &cx.services.engine.downloads;
                for (section, (kind, of_kind)) in favorites.shelves().into_iter().enumerate() {
                    if section > 0 {
                        ui.add_space(SHELF_GAP);
                    }
                    let poster = kind == BaseItemKind::Movie;
                    let (card_w, gap, title_gap) = match (compact, poster) {
                        (true, true) => (POSTER_SHELF_W, PHONE_POSTER_GAP, PHONE_TITLE_GAP),
                        (true, false) => (PHONE_LANDSCAPE_W, PHONE_LANDSCAPE_GAP, PHONE_TITLE_GAP),
                        (false, true) => (POSTER_SHELF_W, POSTER_GAP, TITLE_GAP),
                        (false, false) => (LANDSCAPE_SHELF_W, LANDSCAPE_GAP, TITLE_GAP),
                    };
                    let card_scale = scale * card_w / if poster { POSTER_W } else { LANDSCAPE_W };
                    let mut see_all = false;
                    let selected_here = cursor.selected().filter(|position| position.section == section);
                    let (label_text, name) = (tr!("favorites-see-all"), see_all_name(kind));
                    let rect = shelf::shelf_see_all(
                        ui,
                        kind.as_str(),
                        &kind_title(kind),
                        SeeAll {
                            label: &label_text,
                            name: &name,
                            opened: &mut see_all,
                            selected: selected_here == Some(Position { section, index: 0 }),
                        },
                        gap * scale,
                        title_gap,
                        side,
                        |ui| {
                            for (index, item) in of_kind.items.iter().enumerate() {
                                let on = cursor.is_selected(section, index + 1);
                                let response = if poster {
                                    card::poster_scaled(ui, &mut cx.services.images, item, card_scale, on)
                                } else {
                                    card::landscape_scaled(ui, &mut cx.services.images, item, card_scale, on)
                                };
                                if on && moved {
                                    response.scroll_to_me(None);
                                }
                                if response.hovered() {
                                    cx.services.prefetch.hover(Route::for_item(item));
                                }
                                if response.clicked() {
                                    asked.open = Some(Route::for_item(item));
                                }
                                if let Some(action) = menu::item_menu(&response, item, downloads) {
                                    asked.menu = Some((action, item.clone()));
                                }
                            }
                        },
                    );
                    if see_all {
                        asked.open = Some(Route::FavoritesOf(kind));
                    }
                    if moved && selected.is_some_and(|position| position.section == section) {
                        target = Some(rect);
                    }
                }
                if let Some(rect) = target {
                    crate::layout::reveal(ui, rect, None);
                }
            });
    });
    backdrop::scroll_edge(ui, &area);
    if let Some(route) = asked.open {
        cx.nav.push(NavRequest::Push(route));
    }
    if let Some((action, item)) = asked.menu
        && let Some(MenuAction::AddToPlaylist) = cx.services.carry_out(action, &item)
    {
        *dialog = Some(AddToPlaylist::new(cx, &item));
    }
}

/// What *See all* is called to AccessKit: which kind it lists.
fn see_all_name(kind: BaseItemKind) -> String {
    match kind {
        BaseItemKind::Movie => tr!("favorites-see-all-films"),
        BaseItemKind::Series => tr!("favorites-see-all-shows"),
        _ => tr!("favorites-see-all-episodes"),
    }
}

impl Browse for FavoritesPage {
    fn cursor(&mut self) -> &mut Cursor {
        &mut self.cursor
    }

    /// One row per shelf: its *See all*, then its cards.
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

    fn activate(&mut self, position: Position, cx: &mut PageCx) {
        if let Load::Loaded(favorites) = &self.data
            && let Some((kind, of_kind)) = favorites.shelves().get(position.section)
        {
            if position.index == 0 {
                cx.nav.push(NavRequest::Push(Route::FavoritesOf(*kind)));
                return;
            }
            if let Some(item) = of_kind.items.get(position.index - 1) {
                cx.nav.push(NavRequest::Push(Route::for_item(item)));
            }
        }
    }
}
