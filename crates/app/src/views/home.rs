//! Home: a hero, then what you're watching (Continue Watching, then Next Up) and the latest
//! films and shows. It's the app's own layout: Settings -> Home on this device
//! ([`HomeSettings`]) leaves libraries out of Latest and keeps or drops what's been watched
//! there; the web client's Home settings aren't read.
//!
//! The page is the exemplar the other pages copy:
//!
//! - Data loads through a [`Task`](crate::task::Task) polled in `poll`, never awaited on
//!   the UI thread, and the page shows what it has until new data arrives. (The wake the
//!   task needs is stashed from the first view: `poll` gets no `State`, and a view is the
//!   first place one is available; until it lands the poll wakes itself again shortly.)
//! - It loads again when `services.user_data` moves on (watch data changed elsewhere),
//!   checked in `poll`, so a page under others catches up when it's back on top.
//! - Clicks and Enter open pages through the nav requests; Esc going back is the shell's.
//! - The browse cursor: [`Browse`] for the keys; after a move, `poll` takes the reveal
//!   flag and scrolls the selected card (or hero control) into view in both its shelf and
//!   this page.
//! - Cards press to open their item and carry a play disc over the picture that plays
//!   them (the item menu's *Play*/*Up next* action, carried out by the services). Hovering
//!   a card prefetches its item page. Context menus are not wired here: they arrive with
//!   the menu widget's port, and cards just press until then.
//!
//! On a desktop (`!layout::compact`, Spotlight) the page is meant to fit the window
//! without scrolling: the hero ([`crate::widgets::hero`], a picture edge to edge with its
//! Play or Resume and Details) as tall as the window leaves room for ([`HeroSize`]),
//! *Continue Watching* rising into its bottom edge, then Latest Movies and Latest TV Shows
//! side by side, a gutter between them (a [`Band`] of two shelves, which the cursor walks
//! as one row). A window too short for that scrolls. On a phone the hero is a 300-point
//! backdrop band with the words under it and Resume across the page (`Hero::phone`), and
//! the shelves stack: Continue Watching as landscape cards, then Latest Movies and Latest
//! TV Shows as shelves of posters. The hero takes turns with up to five items
//! ([`hero_items`]: what was just added, and films and shows not watched yet), each for
//! [`HERO_TURN`] seconds, with a bar per item at its right (centred under the buttons on a
//! phone) that shows it when clicked. The turns wait while the cursor is on the hero row.
//! (The egui version also waited for the pointer over the hero and for the window's focus:
//! a Rune poll has neither, so only the cursor waits them now.) There's no *My Media* on
//! either layout: the bar's tabs (and the phone's dock) are the libraries.
//!
//! The shelves' staggered entrance and the hero's words rising in are Rune springs' work
//! for the page that ports them; the crossfade itself is drawn (see `widgets::hero`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType, ItemField, ItemFilter, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};
use rune::{Cx, El, ScrollSpec, Tx, col, el, row, text};

use crate::app::State;
use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::config::HomeSettings;
use crate::i18n::tr;
use crate::item_menu::{is_playable, resume_point};
use crate::keys::{Action, Scope};
use crate::layout;
use crate::nav::{NavRequest, Route};
use crate::services::Services;
use crate::task::{Task, Wake};
use crate::theme::text as text_style;
use crate::views::Page;
use crate::views::dialogs::{AddToPlaylist, AddToPlaylistSlot};
use crate::widgets::hero::{self, Hero};
use crate::widgets::menu::MenuAction;
use crate::widgets::text::Load;
use crate::widgets::{backdrop, button, card, mascot, shelf, surface};

/// How many items each shelf asks for.
const SHELF_LIMIT: u32 = 24;
const FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];
/// Latest's fields: when a film or show was added, to merge several libraries of a kind by it.
const LATEST_FIELDS: &[ItemField] = &[
    ItemField::PrimaryImageAspectRatio,
    ItemField::CanDownload,
    ItemField::DateCreated,
];
/// Spotlight's hero ([`HeroSize`]): *Continue Watching* starts inside its bottom edge, at
/// its flow, so the cards rise into its fade, which runs on for [`HERO_FADE`] under them.
/// Its flow is what the window has left over [`BELOW_HERO`] (Continue Watching and the
/// Latest band, with the page's bottom padding), between the two limits: at 900 points
/// tall that's 330.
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
/// Spotlight's cards: the Continue Watching row's are 214 x 120, 18 apart, so four of them
/// sit beside the hero; the rest of the page keeps Home's bigger cards.
const CONTINUE_SCALE: f32 = 214. / crate::widgets::text::LANDSCAPE_W;
const CONTINUE_GAP: f32 = 18.;
/// A phone's Home: landscape cards 220 x 124 and posters 112 wide, 12 apart.
const PHONE_CONTINUE_SCALE: f32 = 220. / crate::widgets::text::LANDSCAPE_W;
const PHONE_POSTER_SCALE: f32 = 112. / crate::widgets::text::POSTER_W;
const PHONE_GAP: f32 = 12.;
/// Home's cards on a phone are larger than the other pages', with more room between them;
/// Spotlight's Latest posters are a little smaller, so a band of them fits under the hero.
const CARD_SCALE: f32 = 1.2;
const LATEST_SCALE: f32 = 0.9;
const LATEST_GAP: f32 = 18.;
const CARD_GAP: f32 = 24.;
/// Spotlight's words start at x 40, as the hero's do; the shelves keep their title row close
/// to their cards.
const SPOTLIGHT_PADDING: f32 = 40.;
const SPOTLIGHT_TITLE_GAP: f32 = 4.;
/// Between the Latest band's two rows, where each fades out over [`SPLIT_FADE`] (the
/// shelf's own edge fade now).
const SPLIT_GUTTER: f32 = 48.;
#[allow(dead_code)]
const SPLIT_FADE: f32 = 72.;
/// Home's cards start closer under their shelf's title than the other pages' (8 px).
const TITLE_GAP: f32 = 8.;
/// The page's top and bottom padding, and the space between its shelves.
const PAGE_PADDING: f32 = 24.;
const SHELF_GAP: f32 = 32.;
/// The shell's top bar height, which the page's window height has already spent (the bar
/// is in the flow here, unlike the egui version's floating one, so no room is kept for it
/// inside the page).
/// The mascot's glow on the loading, empty and failed states.
const GLOW_RADIUS: f32 = 200.;
const GLOW_DROP: f32 = 18.;
/// How far into a frame the hero's turn wake is capped while a crossfade runs, so the
/// fade is drawn in steps rather than one jump at the bar's next pixel.
const CROSSFADE_STEP: Duration = Duration::from_millis(16);

/// How tall Spotlight's hero is in a window of `height`, how much of the page's flow it
/// takes, and where its buttons sit.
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
    /// Where each Latest shelf's title leads: its library, newest first, when there's one
    /// of that kind.
    movies_link: Option<Route>,
    shows_link: Option<Route>,
    /// Films and shows not watched yet, in a random order, for the hero.
    unwatched: Vec<BaseItemDto>,
}

async fn load(client: Client) -> jellyfin::Result<HomeData> {
    // The device's Home settings, read here rather than on the UI thread.
    let settings = crate::config::Config::load().home;
    // A few more than the hero takes, since it passes over what has no backdrop. The hero
    // is a nicety: without them it has the Latest items alone.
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

/// What's newest in the libraries of one `kind` that Settings -> Home doesn't leave out:
/// films by when they were added, shows by when an episode last was (so a show with a new
/// episode comes back up as the show, never as that episode), and none already watched
/// unless Settings says otherwise. Several libraries of a kind are asked one after another
/// (so a server with many isn't asked for all at once) and merged by those dates. With
/// one, the shelf's title opens it.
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

/// The items the hero takes turns with, up to [`HERO_ITEMS`]: one just added (a film, then
/// a show, and so on), one not watched yet, and round again. What's under way and what's
/// next have their own row; the hero is for something to start. It takes only what it can
/// show well: an item with a backdrop (its own, or its show's), not a special (season 0),
/// and not another of a show it already has.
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

/// Whose turn it is in the hero, and since when. Behind an `Rc<RefCell>` on the page: a
/// bar's press handler gets only the app state, so it reaches the turn through a clone of
/// the cell (and a view, which borrows the page, reads it the same way).
#[derive(Debug, Default)]
struct HeroTurn {
    index: usize,
    /// When the shown item's turn began (seconds on the wall clock), or `None` while the
    /// turns wait.
    started: Option<f64>,
    /// The item on show, and the one it turned from with when: a turn crossfades the
    /// picture and brings the new item's words in, then is forgotten once that's over.
    shown: Option<BaseItemDto>,
    turning: Option<(BaseItemDto, f64)>,
    /// How far through its turn the shown item is, for its bar's fill.
    through: Option<f32>,
}

impl HeroTurn {
    /// Moves on to the next of `count` items once the turn is over, unless `waiting`, at
    /// wall-clock time `now` (seconds). Returns how far through its turn the item is and
    /// how long until the hero needs its next frame (the shown bar's next pixel, cut at
    /// the turn's end: see [`next_frame`]), or `None` while the turns wait (a wait starts
    /// the turn over). The page raises the next poll after that duration, which is now
    /// the only frame a turning hero asks for.
    fn tick(&mut self, count: usize, waiting: bool, now: f64) -> Option<(f32, Duration)> {
        self.index %= count.max(1);
        if count < 2 || waiting {
            self.started = None;
            self.through = None;
            return None;
        }
        let mut elapsed = now - *self.started.get_or_insert(now);
        if elapsed >= HERO_TURN {
            self.index = (self.index + 1) % count;
            self.started = Some(now);
            elapsed = 0.;
        }
        let through = (elapsed / HERO_TURN) as f32;
        self.through = Some(through);
        Some((through, Duration::from_secs_f64(next_frame(elapsed, Some(1.)))))
    }

    /// Shows the item at `index` now, with a full turn ahead of it.
    fn show(&mut self, index: usize) {
        self.index = index;
        self.started = None;
        self.through = None;
    }

    /// Notes the item on show, and returns the one the hero is turning from with when it
    /// started, while that lasts: the picture crossfades from it and the new item's words
    /// rise in, whether the turn was the timer's or a bar's.
    fn crossfade(&mut self, item: &BaseItemDto, now: f64) -> Option<(&BaseItemDto, f64)> {
        if self.shown.as_ref().is_none_or(|shown| shown.id != item.id) {
            self.turning = self.shown.replace(item.clone()).map(|shown| (shown, now));
        }
        if self
            .turning
            .as_ref()
            .is_some_and(|(_, since)| now - since >= hero::CROSSFADE_SECS)
        {
            self.turning = None;
        }
        self.turning.as_ref().map(|(from, since)| (from, *since))
    }
}

/// How long until the hero needs its next frame, `elapsed` into a turn: the moment the
/// shown bar's fill reaches its next physical pixel at `pixels_per_point` (`None` with
/// animations off, when the bar doesn't fill), and never past the turn's end. At least a
/// millisecond, so a frame landing right on a step doesn't ask for itself again at once.
fn next_frame(elapsed: f64, pixels_per_point: Option<f32>) -> f64 {
    let left = HERO_TURN - elapsed;
    let next = match pixels_per_point {
        Some(scale) => {
            let pixel = HERO_TURN / f64::from(hero::BAR_SHOWN_W * scale).max(1.);
            ((elapsed / pixel).floor() + 1.) * pixel - elapsed
        }
        None => left,
    };
    // Not `clamp`: near the turn's end `left` is under the floor, which `clamp` panics on.
    next.min(left).max(0.001)
}

/// The wall clock in seconds, for the hero turn.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0., |d| d.as_secs_f64())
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
    /// Posters.
    Poster,
}

/// A shelf's identity, so each row keeps its own scroll position and key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ShelfId {
    Watching,
    Movies,
    Shows,
}

impl ShelfId {
    fn key(self) -> &'static str {
        match self {
            ShelfId::Watching => "home-watching",
            ShelfId::Movies => "home-movies",
            ShelfId::Shows => "home-shows",
        }
    }
}

/// A band of the page: one shelf across it, or two side by side, a gutter between them
/// (Spotlight's Latest Movies and Latest TV Shows). The cursor walks a band as one row, so
/// Right from the last film goes on to the first show.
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

/// The page's bands: what you're watching (Continue Watching, then Next Up), then Latest
/// Movies and Latest TV Shows, side by side in Spotlight and one under the other on a
/// phone. Empty shelves are left out, so the cursor never stops on a row with nothing in
/// it, and a Latest shelf without its partner takes the band's whole width. There's no *My
/// Media* (the bar's tabs and the phone's bottom bar are the libraries) and no Favorites
/// (it's a tab of its own).
///
/// In Spotlight the Continue Watching row's cards are smaller and closer together, so four
/// fit beside the hero's words, and the Latest posters are smaller, so the band fits under
/// it.
fn bands(data: &HomeData, spotlight: bool) -> Vec<Band<'_>> {
    let mut watching = shelf_row(
        ShelfId::Watching,
        tr!("home-continue-watching"),
        &data.watching,
        Cards::Continue,
    );
    // Spotlight's row is smaller and closer together, so four fit beside the hero's words;
    // a phone's is 220 x 124 with the time left, and its posters 112 wide.
    let (continue_scale, continue_gap) = if spotlight {
        (CONTINUE_SCALE, CONTINUE_GAP)
    } else {
        (PHONE_CONTINUE_SCALE, PHONE_GAP)
    };
    watching.scale = continue_scale;
    watching.gap = continue_gap;
    let latest = |id, title: String, items, link: &Option<Route>| {
        let mut shelf = shelf_row(id, title, items, Cards::Poster);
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

fn shelf_row<'a>(id: ShelfId, title: String, items: &'a [BaseItemDto], cards: Cards) -> Shelf<'a> {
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

/// What a card's play disc does: the item from where it was left (Continue Watching
/// resumes), or a series' or season's next episode. Nothing for what can't be played (a
/// library).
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

/// A card's unique key in the page, for the cursor's reveal (`Tx::scroll_into_view` names
/// the first element with a key, so the card wrapper carries this, its inner card keeping
/// the shared "card" key).
fn card_key(section: usize, index: usize) -> String {
    format!("home-card-{section}-{index}")
}

/// Opens a card's item menu hung from the card's wrapper key, carried out by the
/// services (with *Add to playlist…* opening this page's dialog).
fn open_card_menu(st: &mut State, item: BaseItemDto, anchor: String, point: Option<(f32, f32)>) {
    let tokens = crate::theme::Tokens::of(st.config().theme == crate::config::ThemePreference::Dark);
    let Some((entries, actions)) = crate::widgets::menu::item_menu_entries(
        &item,
        &st.services().downloads,
        st.services().queueing(),
        &tokens,
        false,
    ) else {
        return;
    };
    st.open_popup_menu(
        anchor,
        entries,
        crate::widgets::popup::Opened::Pointer,
        point,
        move |st: &mut State, index: usize| {
            let Some(action) = actions.get(index).copied() else {
                return;
            };
            if matches!(action, MenuAction::AddToPlaylist) {
                st.home_open_add_playlist(item.clone());
            } else {
                st.signed_in_mut().services.carry_out(action, &item);
            }
        },
    );
}

impl State {
    /// Opens the *Add to playlist* dialog on the home page, from a menu pick.
    fn home_open_add_playlist(&mut self, item: BaseItemDto) {
        let client = self.services().session.client.clone();
        let wake = self.wake();
        let dialog = AddToPlaylist::new(&item, client, &wake);
        if let Some((page, _, _)) = self.top_page_mut()
            && let Some(home) = page.as_home_mut()
            && let Ok(mut slot) = home.add_slot.lock()
        {
            *slot = Some(dialog);
        }
    }
}

pub struct HomePage {
    data: Load<HomeData>,
    loading: Option<Task<jellyfin::Result<HomeData>>>,
    /// The `services.user_data` the data was loaded at; `None` before the first load or
    /// after Retry.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// Whether the page is Spotlight's, with its hero and no *My Media*: everything but a
    /// phone in portrait. Set as the page draws (a view borrows the page), for the
    /// cursor's sections too.
    spotlight: Cell<bool>,
    /// The hero's turn, shared with the bars' press handlers (see [`HeroTurn`]).
    hero: Rc<RefCell<HeroTurn>>,
    /// *Retry* was pressed on the failed state; the next poll reloads. Shared the same
    /// way, for its handler.
    retry: Rc<Cell<bool>>,
    /// The shelf card under the pointer, for its play disc (shown only there, as egui
    /// drew it). Shared with the cards' hover handlers.
    hovered_card: Rc<Cell<Option<(usize, usize)>>>,
    /// The wake the load task needs, stashed from the first view (see the module docs).
    wake: RefCell<Option<Wake>>,
    /// *Add to playlist…* from a card's menu, while it's open.
    add_slot: AddToPlaylistSlot,
}

impl Default for HomePage {
    fn default() -> Self {
        Self {
            data: Load::Loading,
            loading: None,
            loaded_at: None,
            cursor: Cursor::default(),
            spotlight: Cell::new(true),
            hero: Rc::new(RefCell::new(HeroTurn::default())),
            retry: Rc::new(Cell::new(false)),
            hovered_card: Rc::new(Cell::new(None)),
            wake: RefCell::new(None),
            add_slot: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }
}

impl HomePage {
    /// Fetches everything again. What's on screen stays up until it arrives; a load still
    /// running is replaced, which cancels it. Returns whether a load started (it cannot
    /// until a view has stashed the wake).
    fn reload(&mut self, services: &Services) -> bool {
        let Some(wake) = self.wake.borrow().clone() else {
            return false;
        };
        self.loaded_at = Some(services.user_data);
        let client = services.session.client.clone();
        self.loading = Some(Task::spawn(&wake, load(client)));
        true
    }

    /// Polls the hero's turn: advances it unless the cursor is on the hero row, keeps the
    /// crossfade bookkeeping current, and wakes again at the next frame the bar (or the
    /// fade) needs. Returns whether anything visible changed.
    fn poll_hero(&mut self, tx: &mut Tx) -> bool {
        let Load::Loaded(data) = &self.data else {
            return false;
        };
        let count = hero_items(data).len();
        if count == 0 {
            return false;
        }
        let waiting = self.cursor.selected().is_some_and(|p| p.section == 0);
        let now = now_secs();
        let heroes = hero_items(data);
        let mut turn = self.hero.borrow_mut();
        // Bookkeeping: note the shown item (expiring a finished crossfade). The view
        // reads the same turn to draw it.
        let current = heroes[turn.index % count].0.clone();
        let _ = turn.crossfade(&current, now);
        let ticked = turn.tick(count, waiting, now);
        let turning = turn.turning.is_some();
        drop(turn);
        let mut changed = false;
        if let Some((_, mut delay)) = ticked {
            // While a crossfade runs, step at the animation rate, not the bar's pixel.
            if turning {
                delay = delay.min(CROSSFADE_STEP);
            }
            tx.wake_after(delay);
            changed = true;
        } else if turning {
            tx.wake_after(CROSSFADE_STEP);
        }
        changed
    }

    /// The element the cursor's selected card or hero control carries, for the reveal.
    fn reveal_key(&self) -> Option<String> {
        let Load::Loaded(data) = &self.data else {
            return None;
        };
        let position = self.cursor.selected()?;
        if !hero_items(data).is_empty() && position.section == 0 {
            return Some(match position.index {
                0 => "hero-play".to_owned(),
                1 => "hero-details".to_owned(),
                bar => format!("hero-bar-{}", bar - 2),
            });
        }
        Some(card_key(position.section, position.index))
    }

    fn view_loading(&self, s: &State, cx: &mut Cx<State>, tokens: &crate::theme::Tokens, scale: f32) -> El {
        col()
            .key("home-loading")
            .w_full()
            .h_full()
            .center()
            .child(mascot_in_glow(mascot::Face::Cute, s, cx, tokens, scale))
    }

    fn view_failed(
        &self,
        message: &str,
        s: &State,
        cx: &mut Cx<State>,
        tokens: &crate::theme::Tokens,
        scale: f32,
    ) -> El {
        let retry = self.retry.clone();
        col()
            .key("home-failed")
            .w_full()
            .h_full()
            .center()
            .gap(surface::GAP_FIELD)
            .child(mascot_in_glow(mascot::Face::Confused, s, cx, tokens, scale))
            .child(el().key("home-failed-notice").w(420.).child(surface::notice(
                surface::Kind::Danger,
                message,
                tokens,
                scale,
            )))
            .child(
                button::brand(
                    &tr!("widget-retry"),
                    Some(120.),
                    button::State::Ready,
                    button::Focus::Skip,
                    tokens,
                    scale,
                )
                .key("home-retry")
                .on_press_tx(move |_s: &mut State, tx| {
                    retry.set(true);
                    tx.wake_after(Duration::from_millis(1));
                }),
            )
    }

    fn view_empty(&self, s: &State, cx: &mut Cx<State>, tokens: &crate::theme::Tokens, scale: f32) -> El {
        col()
            .key("home-empty")
            .w_full()
            .h_full()
            .center()
            .gap(16.)
            .child(mascot_in_glow(mascot::Face::Confused, s, cx, tokens, scale))
            .child(
                text(tr!("library-empty"))
                    .font(text_style::style("base", scale))
                    .color(tokens.ink_muted),
            )
    }

    /// The page's hero and bands, for loaded data.
    fn show_page(&self, data: &HomeData, spotlight: bool, s: &State, cx: &mut Cx<State>) -> El {
        let (win_w, win_h) = cx.window_size();
        let size_class = s.layout_size(cx);
        let heroes = hero_items(data);
        let hero_section = !heroes.is_empty();
        let size = HeroSize::for_window(win_h);
        let mut content = col()
            .key("home-page")
            .w_full()
            .pt(if hero_section { 0. } else { PAGE_PADDING })
            .pb(PAGE_PADDING + layout::page_end(size_class));
        if hero_section {
            content = content.child(self.hero_el(&heroes, size, spotlight, s, cx));
        }
        for (index, band) in bands(data, spotlight).iter().enumerate() {
            if index > 0 {
                content = content.child(el().key(format!("home-band-gap-{index}")).h(SHELF_GAP));
            }
            let section = if hero_section { index + 1 } else { index };
            content = content.child(self.band_el(band, section, spotlight, win_w, size_class, s, cx));
        }
        col()
            .key("home-scroll")
            .w_full()
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .scroll_edge_fade(24.)
            .child(content)
    }

    /// The hero for the item whose turn it is, with its bars (centred under its actions on
    /// a phone, at its bottom right in Spotlight). The next items' pictures load meanwhile,
    /// so a turn never waits for one.
    fn hero_el(
        &self,
        heroes: &[(&BaseItemDto, HeroFrom)],
        size: HeroSize,
        spotlight: bool,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let (win_w, _) = cx.window_size();
        let size_class = s.layout_size(cx);
        let turn_rc = self.hero.clone();
        let mut turn = turn_rc.borrow_mut();
        turn.index %= heroes.len().max(1);
        let shown_index = turn.index;
        let (item, _) = heroes[shown_index];
        let item = item.clone();
        for offset in 1..heroes.len() {
            hero::preload(s, heroes[(shown_index + offset) % heroes.len()].0);
        }
        let now = now_secs();
        let turning_from = turn.crossfade(&item, now).map(|(from, since)| (from.clone(), since));
        let through = turn.through;
        drop(turn);
        let progress_frac = card::progress(&item);
        let resume = resume_point(&item).is_some();
        let action = play_action(&item);
        let play_selected = self.cursor.is_selected(0, 0);
        let details_selected = self.cursor.is_selected(0, 1);
        let mut actions: Vec<El> = Vec::new();
        if let Some(action) = action {
            let label = if resume { tr!("item-resume") } else { tr!("item-play") };
            let note = if resume {
                hero::time_left(&item, item.run_time_ticks)
            } else {
                None
            };
            let pressed_item = item.clone();
            let button_el = if spotlight {
                hero::play_button(&label, note, play_selected, &tokens, scale)
            } else {
                let side = layout::side(size_class);
                hero::play_button_wide(
                    &label,
                    note,
                    progress_frac,
                    (win_w - 2. * side - 60.).max(0.),
                    play_selected,
                    &tokens,
                    scale,
                )
            };
            actions.push(button_el.key("hero-play").on_press(move |st: &mut State| {
                let _ = st.services_mut().carry_out(action, &pressed_item);
            }));
        }
        {
            let label = tr!("home-details");
            let route = Route::for_item(&item);
            let button_el = hero::details_button(
                &label,
                if spotlight { hero::HERO_ACTION } else { 48. },
                details_selected,
                &tokens,
                scale,
            );
            actions.push(
                button_el
                    .key("hero-details")
                    .on_press(move |st: &mut State| st.nav.push(NavRequest::Push(route.clone()))),
            );
        }
        let mut build = if spotlight {
            Hero::new(&item, size.height).flow(size.flow).actions_at(size.actions)
        } else {
            Hero::new(&item, hero::PHONE_BAND_H)
                .phone(layout::side(size_class))
                .name_size(hero::PHONE_NAME)
                .overview_lines(3)
        };
        build = build.tail(hero::genres(&item, 2));
        if spotlight && let Some(fraction) = progress_frac {
            build = build.progress(fraction);
        }
        if let Some((from, since)) = &turning_from {
            build = build.turning(from, *since);
        }
        let hero_el = build.show(actions, s, cx);
        if heroes.len() <= 1 {
            return hero_el;
        }
        let ringed = self
            .cursor
            .selected()
            .filter(|p| p.section == 0 && p.index >= 2)
            .map(|p| p.index - 2);
        let titles: Vec<String> = heroes
            .iter()
            .map(|(item, _)| item.series_name.clone().unwrap_or_else(|| item.name.clone()))
            .collect();
        let turn_cell = self.hero.clone();
        let on_show = move |_s: &mut State, index: usize| {
            turn_cell.borrow_mut().show(index);
        };
        if spotlight {
            let bars_el = hero::bars(&titles, shown_index, through, ringed, &tokens, on_show);
            let total_w = (heroes.len() - 1) as f32 * (hero::BAR_GAP + hero::BAR_W) + hero::BAR_SHOWN_W;
            let x = (win_w - hero::WORDS_X - total_w).max(0.);
            let y = size.actions + hero::HERO_ACTION / 2. - hero::BAR_HIT_H / 2.;
            hero_el.child(el().key("home-hero-bars").absolute(x, y).child(bars_el))
        } else {
            let bars_el = hero::phone_bars(&titles, shown_index, through, ringed, &tokens, on_show);
            col().key("home-hero-phone").w_full().child(hero_el).child(
                row()
                    .key("home-hero-bars-row")
                    .w_full()
                    .center()
                    .pt(2.)
                    .pb(14.)
                    .child(bars_el),
            )
        }
    }

    /// One band: a shelf across the page, or (Spotlight's Latest) two side by side with a
    /// gutter between them. Each shelf is inset by its own padding, so its row scrolls to
    /// the page's edge and fades at the gutter while it has more.
    #[allow(clippy::too_many_arguments)]
    fn band_el(
        &self,
        band: &Band<'_>,
        section: usize,
        spotlight: bool,
        win_w: f32,
        size_class: layout::Size,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        match band.shelves.as_slice() {
            [only] => self.shelf_el(only, section, 0, win_w, spotlight, size_class, s, cx),
            [left, right] => {
                let left_w = ((win_w - SPLIT_GUTTER) / 2.).max(0.);
                // Each shelf insets by its own padding, so the row gap is the gutter less
                // that: the right shelf's title lands SPLIT_GUTTER past the left shelf's
                // edge, as the egui page laid it out.
                let padding = if layout::compact(size_class) {
                    layout::side(size_class)
                } else if spotlight {
                    SPOTLIGHT_PADDING
                } else {
                    shelf::PADDING
                };
                let gap = (SPLIT_GUTTER - padding).max(0.);
                row()
                    .key(format!("home-band-{section}"))
                    .w_full()
                    .gap(gap)
                    .child(
                        el().key("home-band-left")
                            .w(left_w)
                            .child(self.shelf_el(left, section, 0, left_w, spotlight, size_class, s, cx)),
                    )
                    .child(el().key("home-band-right").w(win_w - left_w - gap).child(self.shelf_el(
                        right,
                        section,
                        left.items.len(),
                        win_w - left_w - gap,
                        spotlight,
                        size_class,
                        s,
                        cx,
                    )))
            }
            shelves => {
                let mut col_el = col().key(format!("home-band-{section}")).w_full();
                for shelf in shelves {
                    col_el = col_el.child(self.shelf_el(shelf, section, 0, win_w, spotlight, size_class, s, cx));
                }
                col_el
            }
        }
    }

    /// One shelf of a band, its cards in the cursor's section from `offset` on (a band's
    /// second shelf goes on from its first).
    #[allow(clippy::too_many_arguments)]
    fn shelf_el(
        &self,
        shelf: &Shelf<'_>,
        section: usize,
        offset: usize,
        shelf_w: f32,
        spotlight: bool,
        size_class: layout::Size,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        // A phone's shelves sit closer to its edges, their cards closer together.
        let padding = if layout::compact(size_class) {
            layout::side(size_class)
        } else if spotlight {
            SPOTLIGHT_PADDING
        } else {
            shelf::PADDING
        };
        let title_gap = if spotlight { SPOTLIGHT_TITLE_GAP } else { TITLE_GAP };
        let cards: Vec<El> = shelf
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let global = offset + index;
                card_el(
                    item,
                    shelf.cards,
                    shelf.scale,
                    self.cursor.is_selected(section, global),
                    section,
                    global,
                    &self.hovered_card,
                    s,
                    cx,
                )
            })
            .collect();
        // Whether the row overflows its shelf (the page arrows' cue), from its card widths.
        let card_w = match shelf.cards {
            Cards::Continue => crate::widgets::text::LANDSCAPE_W * shelf.scale,
            Cards::Poster => crate::widgets::text::POSTER_W * shelf.scale,
        };
        let n = shelf.items.len() as f32;
        let content_w = if shelf.items.is_empty() {
            0.
        } else {
            2. * padding + n * card_w + (n - 1.).max(0.) * shelf.gap
        };
        let arrows = content_w > shelf_w + 0.5;
        let key = shelf.id.key();
        match &shelf.link {
            Some(route) => {
                let route = route.clone();
                shelf::shelf_linked(
                    key,
                    &shelf.title,
                    shelf.gap,
                    title_gap,
                    padding,
                    arrows,
                    move |st: &mut State| st.nav.push(NavRequest::Push(route.clone())),
                    cards,
                    s,
                    cx,
                )
            }
            None => shelf::shelf(key, &shelf.title, shelf.gap, title_gap, padding, arrows, cards, s, cx),
        }
    }
}

/// The play disc's size against the picture's smaller side, as card.rs draws its disc.
const PLAY_RATIO: f32 = 0.32;

/// One shelf's card, wrapped: a play disc over the picture (playing the item, as the menu's
/// *Play* does) where the item has one, and hover prefetching its page. The wrapper carries
/// the card's unique key for the cursor's reveal; press opens the item.
#[allow(clippy::too_many_arguments)]
fn card_el(
    item: &BaseItemDto,
    kind: Cards,
    scale: f32,
    selected: bool,
    section: usize,
    index: usize,
    hovered_card: &Rc<Cell<Option<(usize, usize)>>>,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let text_scale = s.text_scale(cx);
    let (card_w, card_h) = match kind {
        // Continue Watching's time-left subtitle arrives with card.rs's left_text; until
        // then landscape_left draws the plain landscape card (see widgets::hero's
        // time_left for the note its Play button carries).
        Cards::Continue => (
            crate::widgets::text::LANDSCAPE_W * scale,
            crate::widgets::text::LANDSCAPE_H * scale,
        ),
        Cards::Poster => (
            crate::widgets::text::POSTER_W * scale,
            crate::widgets::text::POSTER_H * scale,
        ),
    };
    let inner = match kind {
        Cards::Continue => card::landscape_left(item, scale, selected, false, s, cx),
        Cards::Poster => card::poster(item, scale, selected, false, s, cx),
    };
    let route = Route::for_item(item);
    let hover_route = route.clone();
    let press_route = route.clone();
    let mut wrap = el()
        .key(card_key(section, index))
        .focusable(false)
        .on_hover(move |st: &mut State| {
            st.services_mut().prefetch.hover(hover_route.clone());
        })
        .on_hover_change({
            let hovered_cell = hovered_card.clone();
            move |_st: &mut State, is_hovered: bool, _tx: &mut Tx| {
                if is_hovered {
                    hovered_cell.set(Some((section, index)));
                } else if hovered_cell.get() == Some((section, index)) {
                    hovered_cell.set(None);
                }
            }
        })
        .on_press(move |st: &mut State| st.nav.push(NavRequest::Push(press_route.clone())))
        .on_secondary_press({
            let menu_item = item.clone();
            let anchor = card_key(section, index);
            move |st: &mut State, press, _tx| {
                open_card_menu(st, menu_item.clone(), anchor.clone(), Some((press.x, press.y)))
            }
        })
        .child(inner);
    // The disc shows under the pointer only, as egui drew it.
    if hovered_card.get() == Some((section, index))
        && let Some(action) = play_action(item)
    {
        // The play disc in the picture's middle, as card.rs draws it: a brand disc under
        // the pointer's press, aimed by the same geometry.
        let d = (card_w.min(card_h) * PLAY_RATIO).clamp(32., 56.);
        let pressed = item.clone();
        wrap = wrap.child(
            el().key("card-play")
                .size(d, d)
                .radius(d / 2.)
                .fill(tokens.brand)
                .hover(tokens.brand_hover)
                .shadow(
                    4.0,
                    16.0,
                    rune::Color {
                        r: 0.,
                        g: 0.,
                        b: 0.,
                        a: 90. / 255.,
                    },
                )
                .center()
                .focusable(false)
                .child(
                    text("\u{e037}")
                        .font(text_style::icon_at(d * 0.625 * text_scale, true))
                        .color(tokens.brand_foreground),
                )
                .on_press(move |st: &mut State| {
                    let _ = st.services_mut().carry_out(action, &pressed);
                })
                .absolute((card_w - d) / 2., (card_h - d) / 2.),
        );
    }
    wrap
}

/// The mascot in its glow, centred in a page-sized square's worth of room: the loading,
/// empty and failed states' picture.
fn mascot_in_glow(face: mascot::Face, s: &State, cx: &mut Cx<State>, tokens: &crate::theme::Tokens, scale: f32) -> El {
    let animated = s.animations(cx);
    let _ = scale;
    el().key("home-mascot")
        .size(mascot::PAGE, mascot::PAGE)
        .center()
        .child(backdrop::glow(GLOW_RADIUS, tokens).absolute(
            mascot::PAGE / 2. - GLOW_RADIUS,
            mascot::PAGE / 2. - GLOW_RADIUS * 0.85 + GLOW_DROP,
        ))
        .child(mascot::show(face, mascot::PAGE, animated, 1.0))
}

impl Page for HomePage {
    fn title(&self) -> String {
        tr!("home-title")
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn on_key(&mut self, action: Action, services: &mut Services, nav: &mut Vec<NavRequest>, _tx: &mut Tx) -> bool {
        browse::on_key(self, action, services, nav)
    }

    fn hide_cursor(&mut self) {
        self.cursor.hide();
    }

    fn as_home_mut(&mut self) -> Option<&mut HomePage> {
        Some(self)
    }

    fn overlay_key(
        &mut self,
        press: &crate::keys::Press,
        services: &mut Services,
        _nav: &mut Vec<NavRequest>,
        _tx: &mut Tx,
    ) -> bool {
        // The *Add to playlist* dialog's keys, before the page's bound scope.
        if let Ok(mut guard) = self.add_slot.lock()
            && let Some(dialog) = guard.as_mut()
        {
            let wake = self.wake.borrow().clone().unwrap_or_else(crate::task::noop_wake);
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
        false
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        if self.wake.borrow().is_none() {
            *self.wake.borrow_mut() = Some(s.wake());
        }
        let spotlight = !layout::compact(s.layout_size(cx));
        self.spotlight.set(spotlight);
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let content = match &self.data {
            Load::Loading => self.view_loading(s, cx, &tokens, scale),
            Load::Failed(message) => self.view_failed(message, s, cx, &tokens, scale),
            // The same line shows whenever there's nothing to draw: the server has no
            // libraries, or nothing in them yet.
            Load::Loaded(data) if hero_items(data).is_empty() && bands(data, spotlight).is_empty() => {
                self.view_empty(s, cx, &tokens, scale)
            }
            Load::Loaded(data) => self.show_page(data, spotlight, s, cx),
        };
        let root = el().key("home-root").w_full().h_full().child(content);
        if let Ok(guard) = self.add_slot.lock()
            && let Some(dialog) = guard.as_ref()
        {
            dialog.mount(&self.add_slot, s, cx);
        }
        root
    }

    fn poll(&mut self, services: &mut Services, _nav: &mut Vec<NavRequest>, tx: &mut Tx) -> bool {
        let mut changed = false;
        if self.retry.take() {
            if matches!(self.data, Load::Failed(_)) {
                self.data = Load::Loading;
            }
            self.loaded_at = None;
            changed = true;
        }
        if self.loaded_at != Some(services.user_data) {
            if self.reload(services) {
                changed = true;
            } else {
                // No wake stashed yet (before the first view): ask again shortly.
                tx.wake_after(Duration::from_millis(16));
            }
        }
        if let Some(result) = self.loading.as_mut().and_then(|task| task.poll()) {
            self.loading = None;
            self.data = match result {
                Ok(data) => Load::Loaded(data),
                Err(err) => Load::Failed(services.handle_error(&err)),
            };
            changed = true;
        }
        changed |= self.poll_hero(tx);
        if self.cursor.take_reveal() {
            if let Some(key) = self.reveal_key() {
                tx.scroll_into_view(key);
            }
            changed = true;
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
                sections.extend(
                    bands(data, self.spotlight.get())
                        .iter()
                        .map(|band| Section::row(band.len())),
                );
                sections
            }
            _ => Vec::new(),
        }
    }

    fn activate(&mut self, position: Position, services: &mut Services, nav: &mut Vec<NavRequest>) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let hero = hero_items(data);
        let offset = usize::from(!hero.is_empty());
        if !hero.is_empty() && position.section == 0 {
            let index = self.hero.borrow().index % hero.len();
            let (item, _) = hero[index];
            match position.index {
                0 => {
                    if let Some(action) = play_action(item) {
                        let _ = services.carry_out(action, item);
                    }
                }
                1 => nav.push(NavRequest::Push(Route::for_item(item))),
                bar => self.hero.borrow_mut().show(bar - 2),
            }
            return;
        }
        if let Some(item) = bands(data, self.spotlight.get())
            .get(position.section.saturating_sub(offset))
            .and_then(|band| band.item(position.index))
        {
            nav.push(NavRequest::Push(Route::for_item(item)));
        }
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;

    use super::{
        HERO_TURN, HeroFrom, HeroSize, HeroTurn, HomeData, SPLIT_FADE, ShelfId, bands, hero_items, next_frame,
    };
    use crate::widgets::hero::{BAR_SHOWN_W, CROSSFADE_SECS};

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

    /// Spotlight has what you're watching, then Latest Movies and Latest TV Shows side by
    /// side; a phone stacks them.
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

    /// An empty shelf is left out: its partner takes the band, and a band with neither
    /// goes.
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

    /// The hero takes turns between what was just added (a film, then a show) and what
    /// hasn't been watched, five at most, passing over what it can't show well: no
    /// backdrop, a special, another of a show it already has. Continue Watching and Next
    /// Up stay in their row.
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

    /// The hero gives the window's height over what goes under it, between its limits, and
    /// its buttons keep their place above its flow.
    #[test]
    fn the_hero_fits_the_window() {
        let at_900 = HeroSize::for_window(900.);
        assert_eq!(at_900.flow, 330.);
        assert_eq!(at_900.actions, 250.);
        assert_eq!(at_900.height, 456.);
        assert_eq!(HeroSize::for_window(1400.).flow, 394.);
        assert_eq!(HeroSize::for_window(600.).flow, 280.);
        let _ = SPLIT_FADE;
    }

    /// The hero's next frame is the bar's next pixel, cut at the turn's end, and never zero
    /// or a panic, even in the turn's last instant.
    #[test]
    fn the_heros_next_frame() {
        // 44 points over 10 s at 100 %: a pixel every 10 / 44 s.
        let pixel = HERO_TURN / f64::from(BAR_SHOWN_W as u32);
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

    /// A turn — the timer's or a bar's — crossfades from the item it left, and once that's
    /// over the hero is simply the new item: no fade is left to draw.
    #[test]
    fn a_turn_crossfades_from_the_item_it_left() {
        let (first, second) = (with_backdrop("first"), with_backdrop("second"));
        let mut turn = HeroTurn::default();
        assert!(turn.crossfade(&first, 0.).is_none(), "the first item just showed");
        assert!(turn.crossfade(&first, 1.).is_none(), "the same item keeps its place");
        let (from, since) = turn.crossfade(&second, 2.).expect("a turn crossfades");
        assert_eq!(from.id, first.id);
        assert_eq!(since, 2.);
        // Still turning from it halfway through, then simply there.
        let (from, _) = turn
            .crossfade(&second, 2. + CROSSFADE_SECS / 2.)
            .expect("still crossfading");
        assert_eq!(from.id, first.id);
        assert!(turn.crossfade(&second, 2. + CROSSFADE_SECS + 1.).is_none());
    }
}
