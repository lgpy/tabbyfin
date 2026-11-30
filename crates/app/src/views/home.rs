//! Home: a hero for what's next, then Continue Watching, Next Up, Favorites and a Latest shelf per
//! library, in the order and with the libraries the user set in the web client's Settings → Home.
//!
//! The page is the exemplar the other pages copy:
//!
//! - Data loads through a [`Task`] polled in `show`, never awaited on the UI thread, and the
//!   page shows what it has until new data arrives.
//! - It loads again when `services.user_data` moves on (watch data changed elsewhere), checked
//!   in `show`, so a page under others catches up when it's back on top.
//! - Clicks and Enter open pages through `cx.nav`; Esc going back is the shell's.
//! - The browse cursor: [`Browse`] for the keys, `Cursor::take_reveal` and
//!   [`browse::hide_on_click`] while drawing.
//! - Cards and shelves are `widgets/`, the item menu `widgets/menu.rs`; what a menu asks for is
//!   carried out here, after the frame's drawing. *Add to playlist…* opens the dialog
//!   (`views/dialogs.rs`).
//!
//! On a desktop (`!layout::compact`, Spotlight) the page opens on the hero
//! ([`crate::widgets::hero`]): the first Continue Watching item's picture edge to edge, with its
//! Resume and Details, and *Continue Watching* rising into the hero's bottom edge. There's no
//! *My Media* on either layout: the bar's tabs (and the phone's bottom bar) are the libraries.
//!
//! The shelves come in one after another as the page appears ([`crate::motion`]).

use std::collections::HashMap;

use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType, ItemField, ItemFilter, ItemSortBy};
use jellyfin::{Client, ItemsQuery};

use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::downloads::Downloads;
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::item_menu::{is_playable, resume_point};
use crate::keys::{Action, Scope};
use crate::layout;
use crate::motion;
use crate::nav::{NavRequest, Route};
use crate::task::Task;
use crate::views::dialogs::AddToPlaylist;
use crate::views::{Page, PageCx};
use crate::widgets::hero::{self, Hero};
use crate::widgets::menu::{self, MenuAction};
use crate::widgets::text::Load;
use crate::widgets::{backdrop, button, card, shelf, state};
use egui_material_icons::icons::{ICON_INFO, ICON_PLAY_ARROW};

/// How many items each shelf asks for.
const SHELF_LIMIT: u32 = 24;
const FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];
/// Spotlight's hero: 520 points tall, with *Continue Watching* starting inside its bottom edge,
/// at 394, so the cards rise into its fade.
const HERO_H: f32 = hero::HEIGHT;
const HERO_FLOW: f32 = 394.;
/// Spotlight's cards: the Continue Watching row's are 214 × 120, 18 apart, so four of them sit
/// beside the hero; the rest of the page keeps Home's bigger cards.
const CONTINUE_SCALE: f32 = 214. / crate::widgets::text::LANDSCAPE_W;
const CONTINUE_GAP: f32 = 18.;
/// Home's cards are larger than the other pages', with more room between them.
const CARD_SCALE: f32 = 1.2;
const CARD_GAP: f32 = 24.;
const COMPACT_CARD_GAP: f32 = 12.;
/// Spotlight's words start at x 40, as the hero's do; the shelves keep their title row close to
/// their cards.
const SPOTLIGHT_PADDING: f32 = 40.;
const SPOTLIGHT_TITLE_GAP: f32 = 4.;
/// Home's cards start closer under their shelf's title than the other pages' (8 px).
const TITLE_GAP: f32 = 8.;
/// The page's top and bottom padding, and the space between its shelves.
const PAGE_PADDING: f32 = 24.;
const SHELF_GAP: f32 = 32.;

/// The Home sections of the web client's Settings → Home that this app has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeSection {
    MyMedia,
    Resume,
    NextUp,
    Latest,
}

/// The web client's section for each of its ten Home slots when the user hasn't picked one.
pub const DEFAULT_SECTIONS: [&str; 10] = [
    "smalllibrarytiles",
    "resume",
    "resumeaudio",
    "resumebook",
    "livetv",
    "nextup",
    "latestmedia",
    "none",
    "none",
    "none",
];

/// The sections in the user's order, from the web client's `homesection0`…`homesection9`
/// preferences. Sections this app doesn't have (music, books, live TV) are skipped, and a
/// section listed twice keeps its first place.
pub fn home_sections(prefs: &HashMap<String, String>) -> Vec<HomeSection> {
    let mut sections = Vec::new();
    for (slot, default) in DEFAULT_SECTIONS.iter().enumerate() {
        let value = prefs
            .get(&format!("homesection{slot}"))
            .map_or(*default, String::as_str);
        let section = match value {
            "smalllibrarytiles" | "librarybuttons" => HomeSection::MyMedia,
            "resume" => HomeSection::Resume,
            "nextup" => HomeSection::NextUp,
            "latestmedia" => HomeSection::Latest,
            _ => continue,
        };
        if !sections.contains(&section) {
            sections.push(section);
        }
    }
    sections
}

struct HomeData {
    sections: Vec<HomeSection>,
    resume: Vec<BaseItemDto>,
    next_up: Vec<BaseItemDto>,
    favorites: Vec<BaseItemDto>,
    /// Latest items per library.
    latest: Vec<(BaseItemDto, Vec<BaseItemDto>)>,
}

async fn load(client: Client) -> jellyfin::Result<HomeData> {
    let favorites = ItemsQuery {
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series, BaseItemKind::Episode],
        recursive: true,
        filters: vec![ItemFilter::IsFavorite],
        sort_by: vec![ItemSortBy::SortName],
        fields: FIELDS.to_vec(),
        limit: Some(SHELF_LIMIT),
        ..Default::default()
    };
    // The user's Home settings are a nicety: without them, Home uses the defaults.
    let settings = async {
        let (user, prefs) = tokio::join!(
            client.current_user(),
            client.display_preferences("usersettings", "emby")
        );
        let latest_excludes = user
            .inspect_err(|err| tracing::warn!("couldn't read the user's settings: {err}"))
            .ok()
            .and_then(|user| user.configuration)
            .unwrap_or_default()
            .latest_items_excludes;
        let prefs = prefs
            .inspect_err(|err| tracing::warn!("couldn't read the Home settings: {err}"))
            .unwrap_or_default()
            .custom_prefs;
        Ok((home_sections(&prefs), latest_excludes))
    };
    let (views, resume, next_up, favorites, (sections, latest_excludes)) = tokio::try_join!(
        client.user_views(),
        client.resume(SHELF_LIMIT, FIELDS),
        client.next_up(SHELF_LIMIT, FIELDS),
        client.items(&favorites),
        settings,
    )?;
    // One request after another, so a server with many libraries isn't asked for all at once.
    let mut latest = Vec::new();
    for view in &views.items {
        if matches!(
            view.collection_type,
            Some(CollectionType::Movies | CollectionType::TvShows)
        ) && !latest_excludes.contains(&view.id)
        {
            let items = client.latest(&view.id, SHELF_LIMIT, FIELDS).await?;
            if !items.is_empty() {
                latest.push((view.clone(), items));
            }
        }
    }
    Ok(HomeData {
        sections,
        resume: resume.items,
        next_up: next_up.items,
        favorites: favorites.items,
        latest,
    })
}

/// Where Spotlight's hero takes its item from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeroFrom {
    Resume,
    NextUp,
    Latest,
}

/// The item the hero shows, and where it came from: the first Continue Watching item, else Next
/// Up's first, else the newest of the first Latest shelf. Nothing on a phone, which has no hero.
fn hero_of(data: &HomeData, spotlight: bool) -> Option<(&BaseItemDto, HeroFrom)> {
    if !spotlight {
        return None;
    }
    if let Some(item) = data.resume.first() {
        return Some((item, HeroFrom::Resume));
    }
    if let Some(item) = data.next_up.first() {
        return Some((item, HeroFrom::NextUp));
    }
    let (_, items) = data.latest.first()?;
    Some((items.first()?, HeroFrom::Latest))
}

/// One row of cards on the page, in display order.
struct Shelf<'a> {
    id: ShelfId,
    title: String,
    items: &'a [BaseItemDto],
    cards: Cards,
    /// Where the title leads: a Latest shelf's library.
    link: Option<Route>,
    /// How big its cards are, and the room between them.
    scale: f32,
    gap: f32,
}

/// How a shelf draws its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cards {
    Landscape,
    /// Spotlight's Continue Watching: landscape cards with the time left under each.
    Continue,
    Poster,
}

/// A shelf's identity, so each row keeps its own scroll position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ShelfId {
    Resume,
    NextUp,
    Favorites,
    /// The shelf of the library at this index in `HomeData::latest`.
    Latest(usize),
}

/// The shelves in the user's section order. Favorites, which the web client has no section
/// for, comes just before the Latest shelves, or last without them. Empty shelves are left out,
/// so the cursor never stops on a row with nothing in it. *My Media* is left out in both
/// layouts: the bar's tabs and the phone's bottom bar are the libraries.
///
/// In Spotlight the Continue Watching row leaves out the item the hero shows, and its cards are
/// smaller and closer together, so four fit beside the hero's words.
fn shelves(data: &HomeData, spotlight: bool) -> Vec<Shelf<'_>> {
    let favorites = || {
        row(
            ShelfId::Favorites,
            tr!("home-favorites"),
            &data.favorites,
            Cards::Poster,
        )
    };
    let mut shelves = Vec::new();
    for section in &data.sections {
        match section {
            // The libraries are the bar's tabs (and the phone's bottom bar): *My Media* would be
            // a row of the same places.
            HomeSection::MyMedia => {}
            HomeSection::Resume => {
                // The hero is the first item's own page: it doesn't need a card under itself.
                let items = match data.resume.split_first() {
                    Some((_, rest)) if spotlight => rest,
                    _ => &data.resume[..],
                };
                let mut shelf = row(
                    ShelfId::Resume,
                    tr!("home-continue-watching"),
                    items,
                    if spotlight { Cards::Continue } else { Cards::Landscape },
                );
                if spotlight {
                    shelf.scale = CONTINUE_SCALE;
                    shelf.gap = CONTINUE_GAP;
                }
                shelves.push(shelf);
            }
            HomeSection::NextUp => shelves.push(row(
                ShelfId::NextUp,
                tr!("home-next-up"),
                &data.next_up,
                Cards::Landscape,
            )),
            HomeSection::Latest => {
                shelves.push(favorites());
                shelves.extend(data.latest.iter().enumerate().map(|(i, (view, items))| {
                    let mut shelf = row(
                        ShelfId::Latest(i),
                        tr!("home-latest", library = view.name.as_str()),
                        items,
                        Cards::Poster,
                    );
                    shelf.link = Some(match Route::for_item(view) {
                        Route::Library {
                            id,
                            name,
                            collection_type,
                            ..
                        } => Route::Library {
                            id,
                            name,
                            collection_type,
                            newest_first: true,
                        },
                        route => route,
                    });
                    shelf
                }));
            }
        }
    }
    if !data.sections.contains(&HomeSection::Latest) {
        shelves.push(favorites());
    }
    shelves.retain(|shelf| !shelf.items.is_empty());
    shelves
}

fn row<'a>(id: ShelfId, title: String, items: &'a [BaseItemDto], cards: Cards) -> Shelf<'a> {
    Shelf {
        id,
        title,
        items,
        cards,
        link: None,
        scale: CARD_SCALE,
        gap: CARD_GAP,
    }
}

pub struct HomePage {
    data: Load<HomeData>,
    loading: Option<Task<jellyfin::Result<HomeData>>>,
    /// The `services.user_data` the data was loaded at; `None` before the first load or after
    /// Retry.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// *Add to playlist…* from a card's menu, while it's open.
    add_to_playlist: Option<AddToPlaylist>,
    /// Whether the page is Spotlight's, with its hero and no *My Media*: everything but a
    /// phone in portrait. Set as the page draws, for the cursor's sections too.
    spotlight: bool,
}

impl Default for HomePage {
    fn default() -> Self {
        Self {
            data: Load::Loading,
            loading: None,
            loaded_at: None,
            cursor: Cursor::default(),
            add_to_playlist: None,
            spotlight: true,
        }
    }
}

impl HomePage {
    /// Fetches everything again. What's on screen stays up until it arrives; a load still
    /// running is replaced, which cancels it.
    fn reload(&mut self, cx: &mut PageCx) {
        self.loaded_at = Some(cx.services.user_data);
        let client = cx.services.session.client.clone();
        self.loading = Some(Task::spawn(cx.ctx, load(client)));
    }
}

impl Page for HomePage {
    fn title(&self) -> String {
        tr!("home-title")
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
            self.reload(cx);
        }
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            self.data = match result {
                Ok(data) => Load::Loaded(data),
                Err(err) => Load::Failed(cx.services.handle_error(&err)),
            };
        }
        browse::hide_on_click(&mut self.cursor, ui);
        self.spotlight = !crate::layout::compact(ui.ctx());
        let spotlight = self.spotlight;

        match &self.data {
            Load::Loading => state::spinner(ui),
            Load::Failed(message) => {
                let retry = state::error(ui, message.clone());
                if retry {
                    self.data = Load::Loading;
                    self.loaded_at = None;
                }
            }
            // The same line shows whenever there's no shelf to draw, whether the server has no
            // libraries or the user hid every section in the web client.
            Load::Loaded(data) if hero_of(data, spotlight).is_none() && shelves(data, spotlight).is_empty() => {
                state::empty(ui, tr!("library-empty"));
            }
            Load::Loaded(data) => show_page(ui, data, spotlight, &mut self.cursor, &mut self.add_to_playlist, cx),
        }

        if let Some(dialog) = &mut self.add_to_playlist
            && !dialog.show(cx)
        {
            self.add_to_playlist = None;
        }
    }
}

/// What the cards asked for this frame, carried out once the page is drawn: a page to open and
/// a menu action to take.
#[derive(Default)]
struct Asked {
    open: Option<Route>,
    hovered: Option<Route>,
    menu: Option<(MenuAction, BaseItemDto)>,
}

/// The page's hero (in Spotlight) and shelves, then what they asked for.
fn show_page(
    ui: &mut egui::Ui,
    data: &HomeData,
    spotlight: bool,
    cursor: &mut Cursor,
    dialog: &mut Option<AddToPlaylist>,
    cx: &mut PageCx,
) {
    let rows = shelves(data, spotlight);
    let hero_item = hero_of(data, spotlight);
    // The hero's two actions are the cursor's first row, so the keyboard reaches Resume and
    // Details as it does the cards.
    let hero_section = hero_item.is_some();
    let mut asked = Asked::default();
    // A key moved the cursor this frame: the card scrolls itself into view inside its shelf, and
    // the page scrolls to the whole shelf. The page's target has to wait until every shelf is
    // drawn, because the next scroll area to finish takes it — which would otherwise be another
    // shelf's own row (a horizontal area, which ignores the vertical part).
    let moved = cursor.take_reveal();
    let selected = cursor.selected();
    let mut target = None;
    let area = crate::smooth_scroll::page(ui, egui::ScrollArea::vertical(), |ui| {
        // The page keeps clear of the window's top and bottom edges, and each shelf is inset by
        // its own padding, so its row scrolls to the window's edge. Spotlight's hero is the
        // page's top, so the page starts there.
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: if hero_section {
                    0
                } else {
                    // Without a hero the page keeps clear of the floating bar, whose room is part
                    // of the content here so it scrolls away with the page (0 on a phone).
                    (PAGE_PADDING + layout::bar_room(ui.ctx())) as i8
                },
                bottom: PAGE_PADDING as i8,
            })
            .show(ui, |ui| {
                if let Some((item, from)) = hero_item {
                    show_hero(ui, data, item, from, moved, cursor, cx);
                }
                let downloads = &cx.services.downloads;
                // A phone's shelves sit closer to its edges, their cards closer together.
                let compact = crate::layout::compact(ui.ctx());
                let padding = if compact {
                    crate::layout::side(ui.ctx())
                } else if spotlight {
                    SPOTLIGHT_PADDING
                } else {
                    shelf::PADDING
                };
                for (index, row) in rows.iter().enumerate() {
                    if index > 0 {
                        ui.add_space(SHELF_GAP);
                    }
                    // The hero's actions are the cursor's first section.
                    let section = if hero_section { index + 1 } else { index };
                    let mut title_clicked = false;
                    let gap = if compact { COMPACT_CARD_GAP } else { row.gap };
                    let title_gap = if spotlight { SPOTLIGHT_TITLE_GAP } else { TITLE_GAP };
                    let shelf = motion::enter(ui, ("shelf", row.id), motion::shelf_delay(index), |ui| {
                        let body = |ui: &mut egui::Ui| {
                            cards(
                                ui,
                                row.items,
                                section,
                                row.cards,
                                row.scale,
                                moved,
                                &mut *cursor,
                                &mut cx.services.images,
                                downloads,
                                &mut asked,
                            );
                        };
                        if row.link.is_some() {
                            shelf::shelf_linked(
                                ui,
                                row.id,
                                &row.title,
                                &mut title_clicked,
                                gap,
                                title_gap,
                                padding,
                                body,
                            )
                        } else {
                            shelf::shelf_with_gaps(ui, row.id, &row.title, gap, title_gap, padding, body)
                        }
                    });
                    if title_clicked {
                        asked.open = row.link.clone();
                    }
                    if moved && selected.is_some_and(|position| position.section == section) {
                        target = Some(shelf);
                    }
                }
                if let Some(rect) = target {
                    crate::layout::reveal(ui, rect, None);
                }
            });
    });
    if spotlight {
        // The hero runs to the window's top: nothing above the content to separate from.
        backdrop::note_scroll(ui, &area);
    } else {
        backdrop::scroll_edge(ui, &area);
    }
    if let Some(route) = asked.hovered {
        cx.services.prefetch.hover(route);
    }
    if let Some(route) = asked.open {
        cx.nav.push(NavRequest::Push(route));
    }
    if let Some((action, item)) = asked.menu {
        act(action, &item, dialog, cx);
    }
}

/// Spotlight's hero for `item`: its backdrop, its logo or name, the meta line and synopsis, then
/// Resume (with the time left) and Details, and how far through it is. Its overline says where
/// the item came from.
fn show_hero(
    ui: &mut egui::Ui,
    data: &HomeData,
    item: &BaseItemDto,
    from: HeroFrom,
    moved: bool,
    cursor: &mut Cursor,
    cx: &mut PageCx,
) {
    let overline = match from {
        HeroFrom::Resume => tr!("home-continue-watching"),
        HeroFrom::NextUp => tr!("home-next-up"),
        HeroFrom::Latest => data
            .latest
            .first()
            .map(|(view, _)| tr!("home-latest", library = view.name.as_str()))
            .unwrap_or_default(),
    };
    let progress = card::progress(item);
    let resume = resume_point(item).is_some();
    let action = play_action(item);
    let mut build = Hero::new(item, HERO_H)
        .flow(HERO_FLOW)
        .overline(overline)
        .tail(hero::genres(item, 2));
    if let Some(fraction) = progress {
        build = build.progress(fraction);
    }
    let play = cursor.is_selected(0, 0);
    let details = cursor.is_selected(0, 1);
    let mut asked = Asked::default();
    let out = build.show(ui, &mut cx.services.images, |ui| {
        if let Some(action) = action {
            let label = if resume { tr!("item-resume") } else { tr!("item-play") };
            let note = resume.then(|| hero::time_left(item, item.run_time_ticks)).flatten();
            if button::brand_note(ui, ICON_PLAY_ARROW, &label, note.as_deref(), play).clicked() {
                asked.menu = Some((action, item.clone()));
            }
        }
        if button::frosted(ui, ICON_INFO, &tr!("home-details"), details).clicked() {
            asked.open = Some(Route::for_item(item));
        }
    });
    if moved && (play || details) {
        crate::layout::reveal(ui, out.rect, None);
    }
    if let Some(route) = asked.open {
        cx.nav.push(NavRequest::Push(route));
    }
    if let Some((action, item)) = asked.menu {
        cx.services.carry_out(action, &item);
    }
}

/// What a card's menu asked for: the services play it or mark it, and *Add to playlist…* opens
/// the dialog, which this page then keeps until it's done.
fn act(action: MenuAction, item: &BaseItemDto, dialog: &mut Option<AddToPlaylist>, cx: &mut PageCx) {
    if let Some(MenuAction::AddToPlaylist) = cx.services.carry_out(action, item) {
        *dialog = Some(AddToPlaylist::new(cx, item));
    }
}

/// One shelf's cards (the libraries' tiles in *My Media*), in the cursor's section: a click (or
/// Enter) opens the item's page, the play button in its middle plays it, and a right-click opens
/// its menu. `scale` sizes the cards. `moved` says a key moved the cursor this frame, so the
/// selected card scrolls into view inside its shelf.
#[allow(clippy::too_many_arguments)]
fn cards(
    ui: &mut egui::Ui,
    items: &[BaseItemDto],
    section: usize,
    kind: Cards,
    scale: f32,
    moved: bool,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) {
    for (index, item) in items.iter().enumerate() {
        let selected = cursor.is_selected(section, index);
        let response = match kind {
            Cards::Landscape => card::landscape_scaled(ui, images, item, scale, selected),
            Cards::Continue => card::landscape_left(ui, images, item, scale, selected),
            Cards::Poster => card::poster_scaled(ui, images, item, scale, selected),
        };
        if selected && moved {
            response.scroll_to_me(None);
        }
        if response.hovered() {
            asked.hovered = Some(Route::for_item(item));
        }
        if let Some(action) = play_action(item)
            && card::play_button(ui, &response)
        {
            asked.menu = Some((action, item.clone()));
        } else if response.clicked() {
            asked.open = Some(Route::for_item(item));
        }
        if let Some(action) = menu::item_menu(&response, item, downloads) {
            asked.menu = Some((action, item.clone()));
        }
    }
}

/// What a card's play button does: the item from where it was left (Continue Watching resumes),
/// or a series' or season's next episode. Nothing for what can't be played (a library).
fn play_action(item: &BaseItemDto) -> Option<MenuAction> {
    if is_playable(item) {
        Some(MenuAction::Play {
            start: resume_point(item),
        })
    } else if matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season) {
        Some(MenuAction::UpNext)
    } else {
        None
    }
}

impl Browse for HomePage {
    fn cursor(&mut self) -> &mut Cursor {
        &mut self.cursor
    }

    /// The hero's actions, then one row per shelf.
    fn sections(&self) -> Vec<Section> {
        match &self.data {
            Load::Loaded(data) => {
                let hero = hero_of(data, self.spotlight).is_some();
                let mut sections: Vec<Section> = if hero { vec![Section::row(2)] } else { Vec::new() };
                sections.extend(
                    shelves(data, self.spotlight)
                        .iter()
                        .map(|shelf| Section::row(shelf.items.len())),
                );
                sections
            }
            _ => Vec::new(),
        }
    }

    fn activate(&mut self, position: Position, cx: &mut PageCx) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let hero = hero_of(data, self.spotlight);
        let offset = usize::from(hero.is_some());
        if let Some((item, _)) = hero
            && position.section == 0
        {
            if position.index == 0 {
                if let Some(action) = play_action(item) {
                    cx.services.carry_out(action, item);
                }
            } else {
                cx.nav.push(NavRequest::Push(Route::for_item(item)));
            }
            return;
        }
        if let Some(item) = shelves(data, self.spotlight)
            .get(position.section.saturating_sub(offset))
            .and_then(|shelf| shelf.items.get(position.index))
        {
            cx.nav.push(NavRequest::Push(Route::for_item(item)));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use jellyfin::models::BaseItemDto;

    use super::{HomeData, HomeSection, ShelfId, hero_of, home_sections, shelves};

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id, "Type": "Movie" })).expect("item")
    }

    fn data(sections: Vec<HomeSection>) -> HomeData {
        HomeData {
            sections,
            resume: vec![item("resume")],
            next_up: vec![item("next")],
            favorites: vec![item("favorite")],
            latest: vec![(item("movies"), vec![item("latest")])],
        }
    }

    fn shown(data: &HomeData, spotlight: bool) -> Vec<(ShelfId, String)> {
        shelves(data, spotlight)
            .into_iter()
            .map(|shelf| (shelf.id, shelf.title))
            .collect()
    }

    fn name(id: ShelfId, title: &str) -> (ShelfId, String) {
        (id, title.to_owned())
    }

    #[test]
    fn default_home_sections() {
        let sections = home_sections(&HashMap::new());
        assert_eq!(
            sections,
            [
                HomeSection::MyMedia,
                HomeSection::Resume,
                HomeSection::NextUp,
                HomeSection::Latest
            ]
        );
    }

    #[test]
    fn the_users_order_with_hidden_and_unknown_sections() {
        let prefs: HashMap<String, String> = [
            ("homesection0", "nextup"),
            ("homesection1", "livetv"),
            ("homesection2", "librarybuttons"),
            ("homesection3", "none"),
            ("homesection4", "nextup"),
            ("homesection5", "none"),
            ("homesection6", "none"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        // Slots 7–9 default to none: no Continue Watching and no Latest.
        assert_eq!(home_sections(&prefs), [HomeSection::NextUp, HomeSection::MyMedia]);
    }

    #[test]
    fn favorites_go_just_before_the_latest_shelves() {
        let data = data(home_sections(&HashMap::new()));
        assert_eq!(
            shown(&data, false),
            [
                name(ShelfId::Resume, "Continue Watching"),
                name(ShelfId::NextUp, "Next Up"),
                name(ShelfId::Favorites, "Favorites"),
                name(ShelfId::Latest(0), "Latest movies"),
            ]
        );
    }

    #[test]
    fn favorites_go_last_without_latest() {
        let data = data(vec![HomeSection::NextUp, HomeSection::MyMedia]);
        assert_eq!(
            shown(&data, false),
            [name(ShelfId::NextUp, "Next Up"), name(ShelfId::Favorites, "Favorites")]
        );
    }

    #[test]
    fn empty_shelves_are_left_out() {
        let mut data = data(vec![HomeSection::Resume]);
        data.resume.clear();
        data.favorites.clear();
        data.latest.clear();
        assert!(shown(&data, false).is_empty());
    }

    /// Spotlight has no *My Media* (the tabs are the libraries), and its hero takes the first
    /// Continue Watching item, which its own row then leaves out.
    #[test]
    fn spotlight_has_no_my_media_and_the_hero_leads() {
        let mut data = data(home_sections(&HashMap::new()));
        // Two resume items: the hero takes the first and the row under it has the second.
        data.resume.push(item("resume-2"));
        assert_eq!(
            shown(&data, true),
            [
                name(ShelfId::Resume, "Continue Watching"),
                name(ShelfId::NextUp, "Next Up"),
                name(ShelfId::Favorites, "Favorites"),
                name(ShelfId::Latest(0), "Latest movies"),
            ]
        );
        let (item, from) = hero_of(&data, true).expect("a hero");
        assert_eq!(item.id, "resume");
        assert_eq!(from, super::HeroFrom::Resume);
        // The row under the hero doesn't repeat it: no shelf has the item's id.
        let mut rows = shelves(&data, true);
        let row = rows.remove(0);
        assert_eq!(row.items.len(), 1);
        assert_eq!(row.items[0].id, "resume-2");
    }

    #[test]
    fn the_hero_falls_back_to_next_up_then_latest() {
        let mut data = data(home_sections(&HashMap::new()));
        data.resume.clear();
        let (item, from) = hero_of(&data, true).expect("a hero");
        assert_eq!(item.id, "next");
        assert_eq!(from, super::HeroFrom::NextUp);
        data.next_up.clear();
        let (item, from) = hero_of(&data, true).expect("a hero");
        assert_eq!(item.id, "latest");
        assert_eq!(from, super::HeroFrom::Latest);
        // A phone has no hero.
        assert!(hero_of(&data, false).is_none());
    }
}
