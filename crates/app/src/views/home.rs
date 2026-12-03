//! Home: a hero, then what you're watching (Continue Watching, then Next Up) and the latest films
//! and shows. It's the app's own layout: Settings → Home on this device ([`HomeSettings`]) leaves
//! libraries out of Latest and keeps or drops what's been watched there; the web client's Home
//! settings aren't read.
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
//! On a desktop (`!layout::compact`, Spotlight) the page is meant to fit the window without
//! scrolling: the hero ([`crate::widgets::hero`], a picture edge to edge with its Play or Resume
//! and Details) as tall as the window leaves room for ([`HeroSize`]), *Continue Watching* rising
//! into its bottom edge, then Latest Movies and Latest TV Shows side by side, a gutter between them
//! (a [`Band`] of two shelves, which the cursor walks as one row). A window too short for that
//! scrolls. On a phone the hero is a 300-point backdrop band with the words under it and Resume
//! across the page (`Hero::phone`), and the shelves stack: Continue Watching as landscape cards,
//! then Latest Movies and Latest TV Shows as sideways shelves of posters. The hero takes turns
//! with up to five items ([`hero_items`]: what was just added, and films and shows not watched
//! yet), each for [`HERO_TURN`] seconds, with a bar per item at its right (centred under the
//! buttons on a phone) that shows it when clicked. The turns wait while the pointer or the cursor
//! is on the hero, or the window is in the background. There's no *My Media* on either layout: the
//! bar's tabs (and the phone's dock) are the libraries.
//!
//! The shelves come in one after another as the page appears ([`crate::motion`]).

use std::time::Duration;

use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType, ItemField, ItemFilter, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};

use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::config::HomeSettings;
use crate::downloads::Downloads;
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::item_menu::{is_playable, resume_point};
use crate::keys::{Action, Scope};
use crate::layout;
use crate::motion;
use crate::nav::{NavRequest, Route};
use crate::task::Task;
use crate::theme::{self, over_video};
use crate::views::dialogs::AddToPlaylist;
use crate::views::{Page, PageCx};
use crate::widgets::hero::{self, Hero};
use crate::widgets::menu::{self, MenuAction};
use crate::widgets::text::Load;
use crate::widgets::{backdrop, button, card, focus, progress, shelf, state};
use egui_material_icons::icons::{ICON_INFO, ICON_PLAY_ARROW};

/// How many items each shelf asks for.
const SHELF_LIMIT: u32 = 24;
const FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];
/// Latest's fields: when a film or show was added, to merge several libraries of a kind by it.
const LATEST_FIELDS: &[ItemField] = &[
    ItemField::PrimaryImageAspectRatio,
    ItemField::CanDownload,
    ItemField::DateCreated,
];
/// Spotlight's hero ([`HeroSize`]): *Continue Watching* starts inside its bottom edge, at its
/// flow, so the cards rise into its fade, which runs on for [`HERO_FADE`] under them. Its flow is
/// what the window has left over [`BELOW_HERO`] (Continue Watching and the Latest band, with the
/// page's bottom padding), between the two limits: at 900 points tall that's 330.
const HERO_FLOW_MAX: f32 = 394.;
const HERO_FLOW_MIN: f32 = 280.;
const HERO_FADE: f32 = 126.;
const BELOW_HERO: f32 = 570.;
/// Where the hero's Play and Details sit: this far above its flow, the same place for every
/// item, the words stacked up from them, so they don't move as the hero changes items; the
/// progress bar under them stays clear of *Continue Watching*.
const ACTIONS_ABOVE_FLOW: f32 = 80.;
/// How many items the hero takes turns with, and how long each one's turn is, in seconds.
const HERO_ITEMS: usize = 5;
const HERO_TURN: f64 = 10.;
/// The glyph on the hero's round Details button, as on an item page's round toggles.
const HERO_GLYPH: f32 = 20.;
/// The hero's bars, one per item: an item's 10 wide, the shown one's 44, 5 tall and 8 apart,
/// level with the middle of Play and Details and their right edge at the words' inset. Each
/// takes clicks over 24 points of height and its gap, so a small bar is easy to hit.
const BAR_W: f32 = 10.;
const BAR_SHOWN_W: f32 = 44.;
const BAR_H: f32 = 5.;
const BAR_GAP: f32 = 8.;
const BAR_HIT_H: f32 = 24.;
/// Spotlight's cards: the Continue Watching row's are 214 × 120, 18 apart, so four of them sit
/// beside the hero; the rest of the page keeps Home's bigger cards.
const CONTINUE_SCALE: f32 = 214. / crate::widgets::text::LANDSCAPE_W;
const CONTINUE_GAP: f32 = 18.;
/// A phone's Home: landscape cards 220 × 124 and posters 112 wide, 12 apart.
const PHONE_CONTINUE_SCALE: f32 = 220. / crate::widgets::text::LANDSCAPE_W;
const PHONE_POSTER_SCALE: f32 = 112. / crate::widgets::text::POSTER_W;
const PHONE_GAP: f32 = 12.;
/// Home's cards on a phone are larger than the other pages', with more room between them;
/// Spotlight's Latest posters are a little smaller, so a band of them fits under the hero.
const CARD_SCALE: f32 = 1.2;
const LATEST_SCALE: f32 = 0.9;
const LATEST_GAP: f32 = 18.;
const CARD_GAP: f32 = 24.;
/// Spotlight's words start at x 40, as the hero's do; the shelves keep their title row close to
/// their cards.
const SPOTLIGHT_PADDING: f32 = 40.;
const SPOTLIGHT_TITLE_GAP: f32 = 4.;
/// Between the Latest band's two rows, where each fades out over [`SPLIT_FADE`].
const SPLIT_GUTTER: f32 = 48.;
const SPLIT_FADE: f32 = 72.;
/// Home's cards start closer under their shelf's title than the other pages' (8 px).
const TITLE_GAP: f32 = 8.;
/// The page's top and bottom padding, and the space between its shelves.
const PAGE_PADDING: f32 = 24.;
const SHELF_GAP: f32 = 32.;

/// How tall Spotlight's hero is in a window of `height`, how much of the page's flow it takes,
/// and where its buttons sit.
#[derive(Debug, Clone, Copy, PartialEq)]
struct HeroSize {
    height: f32,
    flow: f32,
    actions: f32,
}

impl HeroSize {
    fn for_window(height: f32) -> Self {
        let flow = (height - BELOW_HERO).clamp(HERO_FLOW_MIN, HERO_FLOW_MAX);
        Self {
            height: flow + HERO_FADE,
            flow,
            actions: flow - ACTIONS_ABOVE_FLOW,
        }
    }
}

struct HomeData {
    /// Continue Watching, then the Next Up episodes not already in it.
    watching: Vec<BaseItemDto>,
    movies: Vec<BaseItemDto>,
    shows: Vec<BaseItemDto>,
    /// Where each Latest shelf's title leads: its library, newest first, when there's one of
    /// that kind.
    movies_link: Option<Route>,
    shows_link: Option<Route>,
    /// Films and shows not watched yet, in a random order, for the hero.
    unwatched: Vec<BaseItemDto>,
}

async fn load(client: Client) -> jellyfin::Result<HomeData> {
    // The device's Home settings, read here rather than on the UI thread.
    let settings = crate::config::Config::load().home;
    // A few more than the hero takes, since it passes over what has no backdrop. The hero is a
    // nicety: without them it has the Latest items alone.
    let unwatched = ItemsQuery {
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
        recursive: true,
        filters: vec![ItemFilter::IsUnplayed],
        sort_by: vec![ItemSortBy::Random],
        fields: FIELDS.to_vec(),
        limit: Some(3 * HERO_ITEMS as u32),
        ..Default::default()
    };
    let unwatched = async {
        let items = client.items(&unwatched).await;
        Ok(items
            .inspect_err(|err| tracing::warn!("couldn't pick unwatched items for the hero: {err}"))
            .map(|result| result.items)
            .unwrap_or_default())
    };
    let (views, resume, next_up, unwatched) = tokio::try_join!(
        client.user_views(),
        client.resume(SHELF_LIMIT, FIELDS),
        client.next_up(SHELF_LIMIT, FIELDS),
        unwatched,
    )?;
    let (movies, movies_link) = latest(&client, &views.items, CollectionType::Movies, &settings).await?;
    let (shows, shows_link) = latest(&client, &views.items, CollectionType::TvShows, &settings).await?;
    let mut watching = resume.items;
    for item in next_up.items {
        if watching.iter().all(|other| other.id != item.id) {
            watching.push(item);
        }
    }
    Ok(HomeData {
        watching,
        movies,
        shows,
        movies_link,
        shows_link,
        unwatched,
    })
}

/// What's newest in the libraries of one `kind` that Settings → Home doesn't leave out: films by
/// when they were added, shows by when an episode last was (so a show with a new episode comes
/// back up as the show, never as that episode), and none already watched unless Settings says
/// otherwise. Several libraries of a kind are asked one after another (so a server with many
/// isn't asked for all at once) and merged by those dates. With one, the shelf's title opens it.
async fn latest(
    client: &Client,
    views: &[BaseItemDto],
    kind: CollectionType,
    settings: &HomeSettings,
) -> jellyfin::Result<(Vec<BaseItemDto>, Option<Route>)> {
    let libraries: Vec<&BaseItemDto> = views
        .iter()
        .filter(|view| view.collection_type == Some(kind) && !settings.latest_hidden.contains(&view.id))
        .collect();
    let (item_kind, sort) = match kind {
        CollectionType::Movies => (BaseItemKind::Movie, ItemSortBy::DateCreated),
        _ => (BaseItemKind::Series, ItemSortBy::DateLastContentAdded),
    };
    let mut items = Vec::new();
    for library in &libraries {
        let query = ItemsQuery {
            parent_id: Some(library.id.clone()),
            include_item_types: vec![item_kind],
            recursive: true,
            filters: if settings.hide_watched_in_latest() {
                vec![ItemFilter::IsUnplayed]
            } else {
                Vec::new()
            },
            sort_by: vec![sort],
            sort_order: Some(SortOrder::Descending),
            fields: LATEST_FIELDS.to_vec(),
            limit: Some(SHELF_LIMIT),
            ..Default::default()
        };
        items.extend(client.items(&query).await?.items);
    }
    if libraries.len() > 1 {
        let added = |item: &BaseItemDto| {
            item.date_last_media_added
                .clone()
                .or_else(|| item.date_created.clone())
                .unwrap_or_default()
        };
        items.sort_by_key(|item| std::cmp::Reverse(added(item)));
        items.truncate(SHELF_LIMIT as usize);
    }
    let link = match libraries.as_slice() {
        [library] => Some(match Route::for_item(library) {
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
        }),
        _ => None,
    };
    Ok((items, link))
}

/// Where an item in the hero comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeroFrom {
    /// Latest Movies.
    Movie,
    /// Latest TV Shows.
    Show,
    /// A film or show not watched yet, picked at random.
    Unwatched,
}

/// The items the hero takes turns with, up to [`HERO_ITEMS`]: one just added (a film, then a
/// show, and so on), one not watched yet, and round again. What's under way and what's next have
/// their own row; the hero is for something to start. It takes only what it can show well: an
/// item with a backdrop (its own, or its show's), not a special (season 0), and not another of a
/// show it already has.
fn hero_items(data: &HomeData) -> Vec<(&BaseItemDto, HeroFrom)> {
    let deepest = data.movies.len().max(data.shows.len());
    let latest = (0..deepest).flat_map(|depth| {
        let movie = data.movies.get(depth).map(|item| (item, HeroFrom::Movie));
        let show = data.shows.get(depth).map(|item| (item, HeroFrom::Show));
        movie.into_iter().chain(show)
    });
    let mut sources: [Box<dyn Iterator<Item = (&BaseItemDto, HeroFrom)>>; 2] = [
        Box::new(latest),
        Box::new(data.unwatched.iter().map(|item| (item, HeroFrom::Unwatched))),
    ];
    let show = |item: &BaseItemDto| item.series_id.clone().unwrap_or_else(|| item.id.clone());
    let shows_well = |item: &BaseItemDto| {
        let special =
            item.parent_index_number == Some(0) || (item.kind == BaseItemKind::Season && item.index_number == Some(0));
        item.backdrop_image().is_some() && !special
    };
    let mut chosen: Vec<(&BaseItemDto, HeroFrom)> = Vec::new();
    let mut dry = [false; 2];
    while chosen.len() < HERO_ITEMS && !dry.iter().all(|&dry| dry) {
        for (source, dry) in sources.iter_mut().zip(dry.iter_mut()) {
            if chosen.len() == HERO_ITEMS {
                break;
            }
            let next =
                source.find(|(item, _)| shows_well(item) && chosen.iter().all(|(other, _)| show(other) != show(item)));
            match next {
                Some(entry) => chosen.push(entry),
                None => *dry = true,
            }
        }
    }
    chosen
}

/// Whose turn it is in the hero, and since when.
#[derive(Debug, Default)]
struct HeroTurn {
    index: usize,
    /// When the shown item's turn began (egui's clock), or `None` while the turns wait.
    started: Option<f64>,
    /// The item on show, and the one it turned from with when: a turn crossfades the picture and
    /// brings the new item's words in, then is forgotten once that's over.
    shown: Option<BaseItemDto>,
    turning: Option<(BaseItemDto, f64)>,
}

impl HeroTurn {
    /// Moves on to the next of `count` items once the turn is over, unless `waiting`, and asks
    /// for the frame that's due: while the shown bar fills (with animations on), the one where
    /// its fill reaches the next physical pixel, since a frame between two of those draws the
    /// same bar (44 points over 10 s is a frame every 0.23 s at 100 %, 0.11 s at 200 %); else
    /// the one at the turn's end. egui redraws the whole window on any frame, so asking for no
    /// more than the bar can show is what keeps a turning hero cheap. Returns how far through
    /// its turn the item is, or `None` while the turns wait (a wait starts the turn over).
    fn tick(&mut self, ctx: &egui::Context, count: usize, waiting: bool) -> Option<f32> {
        self.index %= count.max(1);
        if count < 2 || waiting {
            self.started = None;
            return None;
        }
        let now = ctx.input(|input| input.time);
        let mut elapsed = now - *self.started.get_or_insert(now);
        if elapsed >= HERO_TURN {
            self.index = (self.index + 1) % count;
            self.started = Some(now);
            elapsed = 0.;
        }
        let pixels = theme::animations(ctx).then(|| ctx.pixels_per_point());
        ctx.request_repaint_after(Duration::from_secs_f64(next_frame(elapsed, pixels)));
        Some((elapsed / HERO_TURN) as f32)
    }

    /// Shows the item at `index` now, with a full turn ahead of it.
    fn show(&mut self, index: usize) {
        self.index = index;
        self.started = None;
    }

    /// Notes the item on show, and returns the one the hero is turning from with when it started,
    /// while that lasts: the picture crossfades from it and the new item's words rise in, whether
    /// the turn was the timer's or a bar's.
    fn crossfade(&mut self, item: &BaseItemDto, now: f64) -> Option<(&BaseItemDto, f64)> {
        if self.shown.as_ref().is_none_or(|shown| shown.id != item.id) {
            self.turning = self.shown.replace(item.clone()).map(|shown| (shown, now));
        }
        if self
            .turning
            .as_ref()
            .is_some_and(|(_, since)| now - since >= motion::CROSSFADE)
        {
            self.turning = None;
        }
        self.turning.as_ref().map(|(from, since)| (from, *since))
    }
}

/// How long until the hero needs its next frame, `elapsed` into a turn: the moment the shown
/// bar's fill reaches its next physical pixel at `pixels_per_point` (`None` with animations
/// off, when the bar doesn't fill), and never past the turn's end. At least a millisecond, so a
/// frame landing right on a step doesn't ask for itself again at once.
fn next_frame(elapsed: f64, pixels_per_point: Option<f32>) -> f64 {
    let left = HERO_TURN - elapsed;
    let next = match pixels_per_point {
        Some(scale) => {
            let pixel = HERO_TURN / f64::from(BAR_SHOWN_W * scale).max(1.);
            ((elapsed / pixel).floor() + 1.) * pixel - elapsed
        }
        None => left,
    };
    // Not `clamp`: near the turn's end `left` is under the floor, which `clamp` panics on.
    next.min(left).max(0.001)
}

/// One row of cards on the page.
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
    /// Continue Watching: landscape cards with the time left under each.
    Continue,
    Poster,
}

/// A shelf's identity, so each row keeps its own scroll position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ShelfId {
    Watching,
    Movies,
    Shows,
}

/// A band of the page: one shelf across it, or two side by side, a gutter between them
/// (Spotlight's Latest Movies and Latest TV Shows). The cursor walks a band as one row, so Right
/// from the last film goes on to the first show.
struct Band<'a> {
    shelves: Vec<Shelf<'a>>,
}

impl Band<'_> {
    fn len(&self) -> usize {
        self.shelves.iter().map(|shelf| shelf.items.len()).sum()
    }

    /// The item at `index` along the band.
    fn item(&self, mut index: usize) -> Option<&BaseItemDto> {
        for shelf in &self.shelves {
            if index < shelf.items.len() {
                return shelf.items.get(index);
            }
            index -= shelf.items.len();
        }
        None
    }
}

/// The page's bands: what you're watching (Continue Watching, then Next Up), then Latest Movies
/// and Latest TV Shows, side by side in Spotlight and one under the other on a phone. Empty
/// shelves are left out, so the cursor never stops on a row with nothing in it, and a Latest
/// shelf without its partner takes the band's whole width. There's no *My Media* (the bar's tabs
/// and the phone's bottom bar are the libraries) and no Favorites (it's a tab of its own).
///
/// In Spotlight the Continue Watching row's cards are smaller and closer together, so four fit
/// beside the hero's words, and the Latest posters are smaller, so the band fits under it.
fn bands(data: &HomeData, spotlight: bool) -> Vec<Band<'_>> {
    let mut watching = row(
        ShelfId::Watching,
        tr!("home-continue-watching"),
        &data.watching,
        Cards::Continue,
    );
    // Spotlight's row is smaller and closer together, so four fit beside the hero's words; a
    // phone's is 220 × 124 with the time left, and its posters 112 wide.
    let (continue_scale, continue_gap) = if spotlight {
        (CONTINUE_SCALE, CONTINUE_GAP)
    } else {
        (PHONE_CONTINUE_SCALE, PHONE_GAP)
    };
    watching.scale = continue_scale;
    watching.gap = continue_gap;
    let latest = |id, title: String, items, link: &Option<Route>| {
        let mut shelf = row(id, title, items, Cards::Poster);
        shelf.link = link.clone();
        let (scale, gap) = if spotlight {
            (LATEST_SCALE, LATEST_GAP)
        } else {
            (PHONE_POSTER_SCALE, PHONE_GAP)
        };
        shelf.scale = scale;
        shelf.gap = gap;
        shelf
    };
    let movies = latest(
        ShelfId::Movies,
        tr!("home-latest-movies"),
        &data.movies,
        &data.movies_link,
    );
    let shows = latest(ShelfId::Shows, tr!("home-latest-shows"), &data.shows, &data.shows_link);
    let mut bands = vec![Band {
        shelves: vec![watching],
    }];
    if spotlight {
        bands.push(Band {
            shelves: vec![movies, shows],
        });
    } else {
        bands.push(Band { shelves: vec![movies] });
        bands.push(Band { shelves: vec![shows] });
    }
    for band in &mut bands {
        band.shelves.retain(|shelf| !shelf.items.is_empty());
    }
    bands.retain(|band| !band.shelves.is_empty());
    bands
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
    hero: HeroTurn,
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
            hero: HeroTurn::default(),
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
            // The same line shows whenever there's nothing to draw: the server has no libraries,
            // or nothing in them yet.
            Load::Loaded(data) if hero_items(data).is_empty() && bands(data, spotlight).is_empty() => {
                state::empty(ui, tr!("library-empty"));
            }
            Load::Loaded(data) => show_page(
                ui,
                data,
                spotlight,
                &mut self.hero,
                &mut self.cursor,
                &mut self.add_to_playlist,
                cx,
            ),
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

/// The page's hero (in Spotlight) and bands, then what they asked for.
fn show_page(
    ui: &mut egui::Ui,
    data: &HomeData,
    spotlight: bool,
    turn: &mut HeroTurn,
    cursor: &mut Cursor,
    dialog: &mut Option<AddToPlaylist>,
    cx: &mut PageCx,
) {
    let rows = bands(data, spotlight);
    let hero = hero_items(data);
    // The hero's two actions and its bars are the cursor's first row, so the keyboard reaches
    // Play and Details as it does the cards, and picks an item by its bar.
    let hero_section = !hero.is_empty();
    let size = HeroSize::for_window(ui.available_height());
    let mut asked = Asked::default();
    // A key moved the cursor this frame: the card scrolls itself into view inside its shelf, and
    // the page scrolls to the whole band. The page's target has to wait until every band is
    // drawn, because the next scroll area to finish takes it — which would otherwise be a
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
                bottom: (PAGE_PADDING + layout::page_end(ui.ctx())) as i8,
            })
            .show(ui, |ui| {
                if hero_section {
                    show_hero(ui, &hero, size, spotlight, turn, moved, cursor, cx);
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
                let title_gap = if spotlight { SPOTLIGHT_TITLE_GAP } else { TITLE_GAP };
                for (index, band) in rows.iter().enumerate() {
                    if index > 0 {
                        ui.add_space(SHELF_GAP);
                    }
                    // The hero's actions are the cursor's first section.
                    let section = if hero_section { index + 1 } else { index };
                    let mut opened = None;
                    let mut draw = |ui: &mut egui::Ui, row: &Shelf, offset: usize| {
                        let mut title_clicked = false;
                        let gap = row.gap;
                        let body = |ui: &mut egui::Ui| {
                            cards(
                                ui,
                                row.items,
                                (section, offset),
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
                            );
                        } else {
                            shelf::shelf_with_gaps(ui, row.id, &row.title, gap, title_gap, padding, body);
                        }
                        if title_clicked {
                            opened = row.link.clone();
                        }
                    };
                    let rect = motion::enter(ui, ("band", index), motion::shelf_delay(index), |ui| {
                        let top = ui.cursor().min;
                        match band.shelves.as_slice() {
                            [left, right] => {
                                // Side by side, a gutter between them and no rule: each row
                                // fades into the page at its right end while it has more, so
                                // the poster cut at the gutter reads as "more this way" rather
                                // than a crop. Each row keeps its padding at the window's edge;
                                // the gutter stands in for the inner ones, so both rows show
                                // as much.
                                let width = ui.available_width();
                                let left_w = (width - SPLIT_GUTTER) / 2.;
                                let inset = (SPLIT_GUTTER - padding).max(0.);
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.;
                                    let layout = egui::Layout::top_down(egui::Align::Min);
                                    ui.allocate_ui_with_layout(egui::vec2(left_w, 0.), layout, |ui| {
                                        ui.set_width(left_w);
                                        draw(ui, left, 0);
                                        shelf::fade_end(ui, left.id, SPLIT_FADE);
                                    });
                                    ui.add_space(inset);
                                    let right_w = width - left_w - inset;
                                    ui.allocate_ui_with_layout(egui::vec2(right_w, 0.), layout, |ui| {
                                        ui.set_width(right_w);
                                        draw(ui, right, left.items.len());
                                        shelf::fade_end(ui, right.id, SPLIT_FADE);
                                    });
                                });
                            }
                            shelves => {
                                for row in shelves {
                                    draw(ui, row, 0);
                                }
                            }
                        }
                        egui::Rect::from_min_max(top, ui.min_rect().max)
                    });
                    if let Some(route) = opened {
                        asked.open = Some(route);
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
    if spotlight || hero_section {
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

/// The hero for the item whose turn it is: on Spotlight its backdrop edge to edge, its logo or
/// name, the meta line and synopsis, then Play or Resume (with the time left) and Details, and a
/// bar per item at its bottom right; on a phone its backdrop in a 300-point band, the words
/// under it left-aligned, Resume across the width with its progress in the button, Details as a
/// round button and the bars centred under them. The others' pictures load meanwhile, so a turn
/// never waits for one.
#[allow(clippy::too_many_arguments)]
fn show_hero(
    ui: &mut egui::Ui,
    items: &[(&BaseItemDto, HeroFrom)],
    size: HeroSize,
    spotlight: bool,
    turn: &mut HeroTurn,
    moved: bool,
    cursor: &mut Cursor,
    cx: &mut PageCx,
) {
    let compact = !spotlight;
    // The turns wait while the pointer is on the hero above the row rising into it, the cursor
    // is on its row, or the window is in the background.
    let height = if compact { hero::PHONE_BAND_H } else { size.flow };
    let top = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), height));
    let ctx = ui.ctx().clone();
    let waiting = ui.rect_contains_pointer(top)
        || cursor.selected().is_some_and(|position| position.section == 0)
        || !ctx.input(|input| input.viewport().focused.unwrap_or(true));
    let through = turn.tick(&ctx, items.len(), waiting);
    let index = turn.index;
    let (item, _) = items[index];
    // The next items first, so the one a turn brings is the first to be ready.
    for offset in 1..items.len() {
        hero::preload(&mut cx.services.images, items[(index + offset) % items.len()].0);
    }
    let now = ui.input(|input| input.time);
    let turning = turn.crossfade(item, now);
    let progress = card::progress(item);
    let resume = resume_point(item).is_some();
    let action = play_action(item);
    let play = cursor.is_selected(0, 0);
    let details = cursor.is_selected(0, 1);
    let mut asked = Asked::default();
    let out = if compact {
        let mut build = Hero::new(item, hero::PHONE_BAND_H)
            .phone(layout::side(&ctx))
            .name_size(hero::PHONE_NAME)
            .overview_lines(3)
            .tail(hero::genres(item, 2));
        if let Some((from, since)) = turning {
            build = build.turning(from, since);
        }
        build.show(ui, &mut cx.services.images, |ui| {
            let width = ui.available_width();
            if let Some(action) = action {
                let label = if resume { tr!("item-resume") } else { tr!("item-play") };
                let note = resume.then(|| hero::time_left(item, item.run_time_ticks)).flatten();
                if button::brand_wide(
                    ui,
                    ICON_PLAY_ARROW,
                    &label,
                    note.as_deref(),
                    progress,
                    (width - 60.).max(0.),
                    play,
                )
                .clicked()
                {
                    asked.menu = Some((action, item.clone()));
                }
            }
            let label = tr!("home-details");
            if button::frosted_round(ui, ICON_INFO, &label, 48., HERO_GLYPH, None, details).clicked() {
                asked.open = Some(Route::for_item(item));
            }
        })
    } else {
        let mut build = Hero::new(item, size.height)
            .flow(size.flow)
            .actions_at(size.actions)
            .tail(hero::genres(item, 2));
        if let Some((from, since)) = turning {
            build = build.turning(from, since);
        }
        if let Some(fraction) = progress {
            build = build.progress(fraction);
        }
        build.show(ui, &mut cx.services.images, |ui| {
            if let Some(action) = action {
                let label = if resume { tr!("item-resume") } else { tr!("item-play") };
                let note = resume.then(|| hero::time_left(item, item.run_time_ticks)).flatten();
                if button::brand_note(ui, ICON_PLAY_ARROW, &label, note.as_deref(), play).clicked() {
                    asked.menu = Some((action, item.clone()));
                }
            }
            // Details is the round button an item's page has for its toggles: named and
            // tooltipped, so Play is the one word in the row.
            let label = tr!("home-details");
            if button::frosted_round(ui, ICON_INFO, &label, hero::HERO_ACTION, HERO_GLYPH, None, details).clicked() {
                asked.open = Some(Route::for_item(item));
            }
        })
    };
    if items.len() > 1 {
        let ringed = cursor
            .selected()
            .filter(|position| position.section == 0 && position.index >= 2)
            .map(|position| position.index - 2);
        let clicked = if compact {
            let titles: Vec<String> = items
                .iter()
                .map(|(item, _)| item.series_name.clone().unwrap_or_else(|| item.name.clone()))
                .collect();
            let clicked = hero::phone_bars(
                ui,
                ui.max_rect().center().x,
                out.rect.bottom() + 2.,
                &titles,
                turn.index,
                through,
                ringed,
            );
            ui.add_space(2. + hero::PHONE_BAR_H + 14.);
            clicked
        } else {
            bars(ui, out.rect, size, items, turn.index, through, ringed)
        };
        if let Some(index) = clicked {
            turn.show(index);
        }
    }
    if moved && cursor.selected().is_some_and(|position| position.section == 0) {
        crate::layout::reveal(ui, out.rect, None);
    }
    if let Some(route) = asked.open {
        cx.nav.push(NavRequest::Push(route));
    }
    if let Some((action, item)) = asked.menu {
        cx.services.carry_out(action, &item);
    }
}

/// The hero's bars, one per item, at its bottom right: the shown item's longer and filling with
/// its turn (`through`; full while the turns wait), the others short. Each is a button named
/// after its item; `ringed` is the one the cursor is on. Returns the one clicked.
fn bars(
    ui: &mut egui::Ui,
    hero: egui::Rect,
    size: HeroSize,
    items: &[(&BaseItemDto, HeroFrom)],
    shown: usize,
    through: Option<f32>,
    ringed: Option<usize>,
) -> Option<usize> {
    let width = (items.len() - 1) as f32 * (BAR_W + BAR_GAP) + BAR_SHOWN_W;
    let y = hero.top() + size.actions + hero::HERO_ACTION / 2.;
    let mut x = hero.right() - hero::WORDS_X - width;
    let mut clicked = None;
    for (index, (item, _)) in items.iter().enumerate() {
        let is_shown = index == shown;
        let w = if is_shown { BAR_SHOWN_W } else { BAR_W };
        let bar = egui::Rect::from_min_size(egui::pos2(x, y - BAR_H / 2.), egui::vec2(w, BAR_H));
        let hit = egui::Rect::from_center_size(bar.center(), egui::vec2(w + BAR_GAP, BAR_HIT_H));
        let response = ui.interact(hit, ui.scope_id().with(("hero_bar", index)), egui::Sense::CLICK);
        let title = item.series_name.clone().unwrap_or_else(|| item.name.clone());
        let name = tr!("home-hero-show", name = title.as_str());
        response.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, is_shown, &name));
        let response = response.on_hover_text(title);
        if is_shown {
            progress::paint(
                ui,
                bar,
                through.unwrap_or(1.),
                progress::PICTURE_TRACK,
                over_video::BRAND,
            );
        } else {
            let alpha = if response.hovered() { 235 } else { 150 };
            let radius = egui::CornerRadius::same((BAR_H / 2.).round() as u8);
            ui.painter()
                .rect_filled(bar, radius, egui::Color32::from_white_alpha(alpha));
        }
        if ringed == Some(index) {
            focus::ring(ui, bar, BAR_H / 2., focus::Place::Outside);
        }
        if response.clicked() {
            clicked = Some(index);
        }
        x += w + BAR_GAP;
    }
    clicked
}

/// What a card's menu asked for: the services play it or mark it, and *Add to playlist…* opens
/// the dialog, which this page then keeps until it's done.
fn act(action: MenuAction, item: &BaseItemDto, dialog: &mut Option<AddToPlaylist>, cx: &mut PageCx) {
    if let Some(MenuAction::AddToPlaylist) = cx.services.carry_out(action, item) {
        *dialog = Some(AddToPlaylist::new(cx, item));
    }
}

/// One shelf's cards, in the cursor's section from the given index on (a band's second shelf
/// goes on from its first): a click (or Enter) opens the item's page, the play button in its
/// middle plays it, and a right-click opens its menu. `scale` sizes the cards. `moved` says a
/// key moved the cursor this frame, so the selected card scrolls into view inside its shelf.
#[allow(clippy::too_many_arguments)]
fn cards(
    ui: &mut egui::Ui,
    items: &[BaseItemDto],
    (section, offset): (usize, usize),
    kind: Cards,
    scale: f32,
    moved: bool,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) {
    for (index, item) in items.iter().enumerate() {
        let selected = cursor.is_selected(section, offset + index);
        let response = match kind {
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

    /// The hero's actions and its bars (with more than one item), then one row per band.
    fn sections(&self) -> Vec<Section> {
        match &self.data {
            Load::Loaded(data) => {
                let hero = hero_items(data).len();
                let bars = if hero > 1 { hero } else { 0 };
                let mut sections: Vec<Section> = if hero > 0 {
                    vec![Section::row(2 + bars)]
                } else {
                    Vec::new()
                };
                sections.extend(bands(data, self.spotlight).iter().map(|band| Section::row(band.len())));
                sections
            }
            _ => Vec::new(),
        }
    }

    fn activate(&mut self, position: Position, cx: &mut PageCx) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let hero = hero_items(data);
        let offset = usize::from(!hero.is_empty());
        if !hero.is_empty() && position.section == 0 {
            let (item, _) = hero[self.hero.index % hero.len()];
            match position.index {
                0 => {
                    if let Some(action) = play_action(item) {
                        cx.services.carry_out(action, item);
                    }
                }
                1 => cx.nav.push(NavRequest::Push(Route::for_item(item))),
                bar => self.hero.show(bar - 2),
            }
            return;
        }
        if let Some(item) = bands(data, self.spotlight)
            .get(position.section.saturating_sub(offset))
            .and_then(|band| band.item(position.index))
        {
            cx.nav.push(NavRequest::Push(Route::for_item(item)));
        }
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;

    use super::{HERO_TURN, HeroFrom, HeroSize, HeroTurn, HomeData, ShelfId, bands, hero_items, next_frame};
    use crate::motion;

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id, "Type": "Movie" })).expect("item")
    }

    fn with_backdrop(id: &str) -> BaseItemDto {
        let mut item = item(id);
        item.backdrop_image_tags = vec!["tag".into()];
        item
    }

    fn data() -> HomeData {
        HomeData {
            watching: vec![item("resume"), item("next")],
            movies: vec![item("film")],
            shows: vec![item("show")],
            movies_link: None,
            shows_link: None,
            unwatched: Vec::new(),
        }
    }

    /// Each band's shelves, by id.
    fn shown(data: &HomeData, spotlight: bool) -> Vec<Vec<ShelfId>> {
        bands(data, spotlight)
            .iter()
            .map(|band| band.shelves.iter().map(|shelf| shelf.id).collect())
            .collect()
    }

    /// Spotlight has what you're watching, then Latest Movies and Latest TV Shows side by side; a
    /// phone stacks them.
    #[test]
    fn the_bands() {
        let data = data();
        assert_eq!(
            shown(&data, true),
            [vec![ShelfId::Watching], vec![ShelfId::Movies, ShelfId::Shows]]
        );
        assert_eq!(
            shown(&data, false),
            [vec![ShelfId::Watching], vec![ShelfId::Movies], vec![ShelfId::Shows]]
        );
    }

    /// An empty shelf is left out: its partner takes the band, and a band with neither goes.
    #[test]
    fn empty_shelves_are_left_out() {
        let mut data = data();
        data.shows.clear();
        assert_eq!(shown(&data, true), [vec![ShelfId::Watching], vec![ShelfId::Movies]]);
        data.movies.clear();
        data.watching.clear();
        assert!(shown(&data, true).is_empty());
    }

    /// The cursor walks the Latest band as one row: the films, then the shows.
    #[test]
    fn a_band_is_one_row() {
        let mut data = data();
        data.movies.push(item("film-2"));
        let bands = bands(&data, true);
        let latest = &bands[1];
        assert_eq!(latest.len(), 3);
        let ids: Vec<&str> = (0..3)
            .filter_map(|index| latest.item(index))
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(ids, ["film", "film-2", "show"]);
        assert!(latest.item(3).is_none());
    }

    /// The hero takes turns between what was just added (a film, then a show) and what hasn't
    /// been watched, five at most, passing over what it can't show well: no backdrop, a special,
    /// another of a show it already has. Continue Watching and Next Up stay in their row.
    #[test]
    fn the_hero_takes_turns_with_new_and_unwatched() {
        let mut data = data();
        data.watching = vec![with_backdrop("resume")];
        let mut special = with_backdrop("special");
        special.parent_index_number = Some(0);
        let mut same_show = with_backdrop("show-again");
        same_show.series_id = Some("show".into());
        data.movies = vec![with_backdrop("film-1"), item("no-backdrop"), with_backdrop("film-2")];
        data.shows = vec![special, with_backdrop("show")];
        data.unwatched = vec![same_show, with_backdrop("film-1"), with_backdrop("old-film")];
        let chosen: Vec<(&str, HeroFrom)> = hero_items(&data)
            .into_iter()
            .map(|(item, from)| (item.id.as_str(), from))
            .collect();
        assert_eq!(
            chosen,
            [
                ("film-1", HeroFrom::Movie),
                ("show-again", HeroFrom::Unwatched),
                ("film-2", HeroFrom::Movie),
                ("old-film", HeroFrom::Unwatched),
            ]
        );
    }

    #[test]
    fn nothing_to_show_no_hero() {
        let mut data = data();
        data.unwatched = vec![item("no-backdrop-either")];
        assert!(hero_items(&data).is_empty(), "nothing it can show");
        data.movies.clear();
        data.shows.clear();
        data.unwatched = vec![with_backdrop("film")];
        assert_eq!(hero_items(&data).len(), 1, "the unwatched alone");
    }

    /// The hero gives the window's height over what goes under it, between its limits, and its
    /// buttons keep their place above its flow.
    #[test]
    fn the_hero_fits_the_window() {
        let at_900 = HeroSize::for_window(900.);
        assert_eq!(at_900.flow, 330.);
        assert_eq!(at_900.actions, 250.);
        assert_eq!(at_900.height, 456.);
        assert_eq!(HeroSize::for_window(1400.).flow, 394.);
        assert_eq!(HeroSize::for_window(600.).flow, 280.);
    }

    /// The hero's next frame is the bar's next pixel, cut at the turn's end, and never zero or
    /// a panic, even in the turn's last instant.
    #[test]
    fn the_heros_next_frame() {
        // 44 points over 10 s at 100 %: a pixel every 10 / 44 s.
        let pixel = HERO_TURN / 44.;
        assert!((next_frame(0., Some(1.)) - pixel).abs() < 1e-9);
        assert!((next_frame(pixel / 2., Some(1.)) - pixel / 2.).abs() < 1e-9);
        // At 200 % twice as often.
        assert!((next_frame(0., Some(2.)) - pixel / 2.).abs() < 1e-9);
        // Animations off: the turn's end.
        assert!((next_frame(4., None) - 6.).abs() < 1e-9);
        // The last instant of a turn, where the floor is past the end.
        assert_eq!(next_frame(HERO_TURN - 0.0006, Some(1.)), 0.001);
        assert_eq!(next_frame(HERO_TURN - 0.0006, None), 0.001);
    }

    /// A turn — the timer's or a bar's — crossfades from the item it left, and once that's over
    /// the hero is simply the new item: no fade is left to draw.
    #[test]
    fn a_turn_crossfades_from_the_item_it_left() {
        let (first, second) = (with_backdrop("first"), with_backdrop("second"));
        let mut turn = HeroTurn::default();
        assert!(turn.crossfade(&first, 0.).is_none(), "the first item just shows");
        assert!(turn.crossfade(&first, 1.).is_none(), "the same item keeps its place");
        let (from, since) = turn.crossfade(&second, 2.).expect("a turn crossfades");
        assert_eq!(from.id, first.id);
        assert_eq!(since, 2.);
        // Still turning from it halfway through, then simply there.
        let (from, _) = turn
            .crossfade(&second, 2. + motion::CROSSFADE / 2.)
            .expect("still crossfading");
        assert_eq!(from.id, first.id);
        // A hair past the crossfade's end (floating point keeps 2. + 0.4 just under 0.4 over).
        assert!(turn.crossfade(&second, 2. + motion::CROSSFADE + 0.01).is_none());
        assert!(turn.crossfade(&second, 3.).is_none());
        // A bar's click turns the same way, from whatever was showing.
        let (from, _) = turn.crossfade(&first, 4.).expect("a click crossfades too");
        assert_eq!(from.id, second.id);
    }
}
