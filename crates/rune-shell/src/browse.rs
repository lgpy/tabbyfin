//! Browsing, once signed in: Home, a library's grid and an item's page, on a stack under the
//! floating bar. What the pages load and how the cursor walks them is core's; this module owns
//! the stack, the keys and where each page was left.
//!
//! Not here yet: playback (so no Play button), search, favorites, people, settings, the item
//! menu, and the library's genre, tag, rating, year and resolution filters with its letter bar.

mod home;
mod item;
mod library;

use std::cell::Cell;
use std::rc::Rc;

use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType};
use jellyfin::{Client, Error};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx, Waker, col, el, row, text};
use tabbyfin_core::CoreError;
use tabbyfin_core::browse::{Cursor, Move, Position, Section};
use tabbyfin_core::config::Config;
use tabbyfin_core::layout::SPOTLIGHT_BAR_H;
use tabbyfin_core::runtime::Task;
use tabbyfin_core::session::Session;
use tabbyfin_i18n::tr;

use self::home::HomePage;
use self::item::ItemPage;
use self::library::LibraryPage;
use crate::pictures::Pictures;
use crate::screens::State;
use crate::session::describe_core_error;
use crate::theme::{self, Appearance, Look};
use crate::widgets::{BACK, Scene, frosted_round, place_key, place_of};

/// A page's data: on its way, here, or failed with why.
#[derive(Debug, Default)]
enum Load<T> {
    #[default]
    Loading,
    Loaded(T),
    Failed(CoreError),
}

/// Where a page sits: how far it's scrolled, and the card it was left from.
#[derive(Debug, Default)]
struct Place {
    scroll: Rc<Cell<f32>>,
    cursor: Cell<Position>,
}

enum Page {
    Library(Box<LibraryPage>),
    Item(Box<ItemPage>),
}

/// What a page's requests share.
#[derive(Clone)]
struct Requests {
    client: Client,
    wake: Waker,
}

impl Requests {
    /// Runs `work` on core's runtime, waking the app when it's done.
    fn spawn<T: Send + 'static>(&self, work: impl Future<Output = T> + Send + 'static) -> Task<T> {
        let wake = self.wake.clone();
        Task::spawn(move || wake(), work)
    }
}

pub struct Browser {
    requests: Requests,
    pictures: Pictures,
    appearance: Appearance,
    hide_spoilers: bool,
    /// The account's name, and *name on server*.
    user: String,
    account: String,
    home: HomePage,
    home_place: Place,
    /// The pages over Home, the open one last.
    pages: Vec<(Page, Place)>,
}

impl Browser {
    pub fn new(session: &Session, config: &Config, wake: Waker) -> Self {
        let requests = Requests {
            client: session.client.clone(),
            wake: wake.clone(),
        };
        let saved = session.saved_server();
        let name = saved.username.clone();
        let server = saved.server_name.clone().unwrap_or_else(|| saved.url.clone());
        Self {
            pictures: Pictures::new(session.client.clone(), wake),
            appearance: Appearance::of(config),
            hide_spoilers: config.hide_spoilers.unwrap_or(false),
            user: saved.username,
            account: tr!("shell-account-on", name = name, server = server),
            home: HomePage::new(config.home.clone(), &requests),
            home_place: Place::default(),
            pages: Vec::new(),
            requests,
        }
    }

    /// Whether everything the open page asked for is here, for a snapshot to wait on.
    pub fn settled(&self) -> bool {
        let loading = match self.pages.last() {
            None => self.home.loading(),
            Some((Page::Library(page), _)) => page.loading(),
            Some((Page::Item(page), _)) => page.loading(),
        };
        !loading && !self.pictures.busy()
    }

    /// Takes what finished loading and moves the hero on. An error that ends the session comes
    /// back for the shell to act on.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> (bool, Option<Error>) {
        let mut expired = None;
        let mut changed = self.pictures.arrived();
        changed |= self.home.poll(&mut expired);
        for (page, _) in &mut self.pages {
            changed |= match page {
                Page::Library(page) => page.poll(&self.requests, &mut expired),
                Page::Item(page) => page.poll(&mut expired),
            };
        }
        if self.pages.is_empty() {
            changed |= self.home.tick(clock, tx);
        }
        (changed, expired)
    }

    /// The key of the open page's scroll area.
    fn page_key(&self) -> String {
        format!("page-{}", self.pages.len())
    }

    fn place(&self) -> &Place {
        self.pages.last().map_or(&self.home_place, |(_, place)| place)
    }

    fn push(&mut self, page: Page, tx: &mut Tx) {
        // The card this opened from, for the way back.
        if let Some(at) = tx.focused().and_then(place_of) {
            self.place().cursor.set(at);
        }
        self.pages.push((page, Place::default()));
    }

    /// Opens an item's page, or the grid of what holds others.
    pub fn open_item(&mut self, item: &BaseItemDto, tx: &mut Tx) {
        match item.kind {
            BaseItemKind::CollectionFolder | BaseItemKind::UserView | BaseItemKind::Folder => {
                self.open_library(item, false, tx);
            }
            _ => self.open_id(item.id.clone(), tx),
        }
    }

    fn open_id(&mut self, id: String, tx: &mut Tx) {
        let page = ItemPage::new(id, &self.requests);
        self.push(Page::Item(Box::new(page)), tx);
    }

    fn open_library(&mut self, library: &BaseItemDto, newest_first: bool, tx: &mut Tx) {
        let page = LibraryPage::new(library, newest_first, &self.requests);
        self.push(Page::Library(Box::new(page)), tx);
    }

    /// A tab of the bar: its page alone over Home.
    fn open_tab(&mut self, library: Option<&BaseItemDto>, tx: &mut Tx) {
        self.pages.clear();
        if let Some(library) = library {
            let page = LibraryPage::new(library, false, &self.requests);
            self.pages.push((Page::Library(Box::new(page)), Place::default()));
        } else {
            tx.scroll_to_y(self.page_key(), 0.);
        }
    }

    /// Closes the open page, returning to where the one under it was. Returns whether there was
    /// one to close.
    pub fn back(&mut self, tx: &mut Tx) -> bool {
        if self.pages.pop().is_none() {
            return false;
        }
        let place = self.place();
        tx.scroll_to_instant(self.page_key(), 0., place.scroll.get());
        tx.focus_when_shown(place_key(place.cursor.get()), tx.focus_visible());
        true
    }

    /// Asks again for a page that failed.
    pub fn retry(&mut self) {
        match self.pages.last_mut() {
            None => self.home = HomePage::new(self.home.settings().clone(), &self.requests),
            Some((Page::Library(page), _)) => page.reload(&self.requests),
            Some((Page::Item(page), _)) => **page = ItemPage::new(page.id().to_owned(), &self.requests),
        }
    }

    fn sections(&self) -> Vec<Section> {
        match self.pages.last() {
            None => self.home.sections(),
            Some((Page::Library(page), _)) => page.sections(),
            Some((Page::Item(page), _)) => page.sections(),
        }
    }

    pub fn on_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let plain = !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo);
        let step = match event.key {
            Key::Left if event.mods.alt => return self.back(tx),
            Key::Escape | Key::Backspace if plain => return self.escape(tx),
            Key::Left if plain => Move::Left,
            Key::Right if plain => Move::Right,
            Key::Up if plain => Move::Up,
            Key::Down if plain => Move::Down,
            _ => return false,
        };
        let sections = self.sections();
        // Rune's focus is the cursor: it starts from the focused card, or shows where the page
        // was left.
        let mut cursor = Cursor::starting_at(self.place().cursor.get());
        match tx.focused().and_then(place_of) {
            Some(at) => cursor.show_at(at),
            // In the bar, only Down comes back to the page.
            None if tx.focused().is_some() && step != Move::Down => return false,
            None => {}
        }
        match cursor.apply(step, &sections) {
            Some(at) => {
                self.place().cursor.set(at);
                tx.scroll_into_view(place_key(at));
                tx.focus_when_shown(place_key(at), true);
            }
            None if step == Move::Up => tx.focus(self.open_tab_key(), true),
            None => {}
        }
        true
    }

    /// Escape closes the library's open menu, then the page.
    fn escape(&mut self, tx: &mut Tx) -> bool {
        if let Some((Page::Library(page), _)) = self.pages.last_mut()
            && page.close_menu()
        {
            return true;
        }
        self.back(tx)
    }

    fn open_library_page(&mut self) -> Option<(&mut LibraryPage, &Requests)> {
        match self.pages.last_mut()? {
            (Page::Library(page), _) => Some((page, &self.requests)),
            (Page::Item(_), _) => None,
        }
    }

    fn open_item_page(&mut self) -> Option<(&mut ItemPage, &Requests)> {
        match self.pages.last_mut()? {
            (Page::Item(page), _) => Some((page, &self.requests)),
            (Page::Library(_), _) => None,
        }
    }

    /// The tab that's open: the library of the first page over Home, or Home.
    fn open_tab_id(&self) -> Option<&str> {
        match self.pages.first() {
            None => None,
            Some((Page::Library(page), _)) => Some(page.id()),
            Some((Page::Item(_), _)) => None,
        }
    }

    fn open_tab_key(&self) -> String {
        tab_key(self.open_tab_id())
    }

    pub fn view(&self, cx: &mut Cx<State>) -> El {
        let look = self.appearance.look(cx);
        cx.foreground(look.ink);
        let (width, height) = cx.window_size();
        self.pictures.begin_frame();
        let scene = Scene {
            look,
            pictures: &self.pictures,
            hide_spoilers: self.hide_spoilers,
            width,
            height,
        };
        let content = match self.pages.last() {
            None => self.home.view(scene),
            Some((Page::Library(page), _)) => page.view(scene),
            Some((Page::Item(page), _)) => page.view(scene),
        };
        let scroll = self.place().scroll.clone();
        el().w_full()
            .h_full()
            .gradient(look.backdrop_top, look.backdrop_bottom)
            .child(
                col()
                    .key(self.page_key())
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .scroll(ScrollSpec::default())
                    .scroll_margin(24.)
                    .on_scroll_offset(move |pos| scroll.set(pos.offset[1]))
                    .child(content),
            )
            .child(self.bar(scene))
    }

    /// The bar over the page: Back, the tabs in the middle, the account.
    fn bar(&self, scene: Scene) -> El {
        let look = scene.look;
        let open = self.open_tab_id();
        // An item opened from Home leaves no tab open but Home's.
        let mut tabs = row()
            .key("tabs")
            .h(42.)
            .padding(4.)
            .max_w((scene.width - 2. * 88.).max(120.))
            .radius(21.)
            .fill(look.frost())
            .border(1., look.surface_border)
            .scroll_x()
            .focus_group()
            .child(tab(look, None, tr!("shell-home"), open.is_none()));
        for library in self.home.libraries() {
            let on = open == Some(library.id.as_str());
            tabs = tabs.child(tab(look, Some(library.clone()), library.name.clone(), on));
        }
        let mut bar = el()
            .pin(Some(0.), Some(0.), Some(0.), None)
            .h(SPOTLIGHT_BAR_H)
            .child(row().pin(Some(0.), Some(0.), Some(0.), Some(0.)).center().child(tabs));
        if !self.pages.is_empty() {
            bar = bar.child(
                frosted_round(look, "back", &BACK, 40., 22., tr!("widget-back"))
                    .pin(Some(32.), Some(18.), None, None)
                    .on_press(|state: &mut State, tx: &mut Tx| state.back(tx)),
            );
        }
        let initial = self
            .user
            .trim()
            .chars()
            .next()
            .map_or_else(|| "?".to_owned(), |first| first.to_uppercase().collect());
        bar.child(
            el().key("account")
                .pin(None, Some(18.), Some(32.), None)
                .size(40., 40.)
                .center()
                .radius(20.)
                .fill(theme::avatar(&self.user))
                .role("img")
                .label(self.account.clone())
                .help(self.account.clone())
                .child(text(initial).font(look.text(theme::LG)).color(theme::avatar_ink())),
        )
    }
}

fn tab_key(library: Option<&str>) -> String {
    format!("tab-{}", library.unwrap_or("home"))
}

fn tab(look: Look, library: Option<BaseItemDto>, name: String, on: bool) -> El {
    let ink = if on { look.brand_foreground } else { look.ink };
    let mut tab = el()
        .key(tab_key(library.as_ref().map(|library| library.id.as_str())))
        .h(34.)
        .px(16.)
        .shrink_by(0.)
        .center()
        .radius(17.)
        .role("tab")
        .label(name.clone())
        .focusable(true)
        .focus_selected(on)
        .press_on_return()
        .focus_ring(2., 1., look.brand)
        .cursor(rune::Cursor::Pointer)
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.open_tab(library.as_ref(), tx);
            }
        })
        .child(text(name).font(look.text(theme::SM)).color(ink).nowrap());
    if on {
        tab = tab.fill(look.brand);
    } else {
        tab = tab.hover(look.ink.alpha(0.08));
    }
    tab
}

/// How many items a library's grid says it has, by what it holds.
fn count_text(collection_type: Option<CollectionType>, count: usize) -> String {
    let shown = tabbyfin_i18n::grouped(count as u64);
    match collection_type {
        Some(CollectionType::Movies) => tr!("library-count-movies", count = count, shown = shown),
        Some(CollectionType::TvShows) => tr!("library-count-shows", count = count, shown = shown),
        Some(CollectionType::BoxSets) => tr!("library-count-collections", count = count, shown = shown),
        Some(CollectionType::Playlists) => tr!("library-count-playlists", count = count, shown = shown),
        _ => tr!("library-count-items", count = count, shown = shown),
    }
}

/// Notes a request's failure: an expired session is the shell's to end, anything else the page's
/// to show.
fn failed(error: Error, expired: &mut Option<Error>) -> CoreError {
    let shown = CoreError::from_jellyfin(&error);
    if matches!(error, Error::Unauthorized) {
        *expired = Some(error);
    }
    shown
}

/// A failed page's words and Retry.
fn failure(look: Look, height: f32, error: &CoreError) -> El {
    el().w_full().h(height).child(crate::widgets::message(
        look,
        "page-error",
        describe_core_error(error),
        true,
    ))
}

#[cfg(test)]
mod tests;
