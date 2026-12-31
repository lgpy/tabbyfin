//! Browsing, once signed in: a stack of pages over Home, under the floating bar. What the pages
//! load and how the cursor walks them is core's, what a session does is the engine's
//! ([`Services`]); this module owns the stack, the keys and where each page was left.
//!
//! A page is a type that implements [`Page`]. Its handlers get the shell's [`State`] and find
//! their page again with [`State::page_mut`].

mod account;
mod bar;
mod cast;
pub(crate) mod downloads;
mod favorites;
#[cfg(any(test, feature = "snap"))]
pub mod gallery;
mod home;
mod item;
pub(crate) mod item_menu;
mod library;
mod page;
mod person;
pub(crate) mod play;
mod player;
mod playlists;
mod prefetch;
mod search;
pub(crate) mod settings;
mod syncplay;

use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use jellyfin::Error;
use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx, Waker, col, el};
use tabbyfin_core::browse::{Cursor, Move, Position, Section};
use tabbyfin_core::config::Config;
use tabbyfin_core::session::Session;
use tabbyfin_engine::services::{AppEvent, Services};
use tabbyfin_engine::wake::Wake;
use tabbyfin_i18n::tr;

use self::downloads::DownloadsPage;
use self::favorites::FavoritesPage;
use self::home::HomePage;
use self::item::ItemPage;
use self::library::LibraryPage;
use self::page::failure;
pub use self::page::{Frame, Load, Page, Requests, Work};
use self::person::PersonPage;
pub use self::player::PlayerPage;
use self::prefetch::Prefetch;
use self::search::SearchPage;
use self::settings::SettingsPage;
use crate::pictures::Pictures;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{Appearance, Look};
use crate::ui::{Dialog, Layers, place_key, place_of};

/// Where a page sits: how far it's scrolled, and the card it was left from.
#[derive(Debug, Default)]
struct Place {
    scroll: Rc<Cell<f32>>,
    cursor: Cell<Position>,
}

/// A page on the stack, and the count of the server's changes it has seen.
struct Slot {
    page: Box<dyn Page>,
    place: Place,
    seen: u64,
}

pub struct Browser {
    pub services: Services,
    requests: Requests,
    pictures: Pictures,
    appearance: Appearance,
    hide_spoilers: bool,
    home: HomePage,
    home_place: Place,
    home_seen: u64,
    /// The pages over Home, the open one last.
    pages: Vec<Slot>,
    /// Another page came up since the shell last asked.
    turned: bool,
    /// The window's size when it was last drawn, and whether it was full screen.
    window: Cell<(f32, f32, bool)>,
    /// Device pixels in a point.
    scale: Cell<f32>,
    /// The engine woke the app: what it changed shows wherever it's drawn.
    woken: Arc<AtomicBool>,
    /// The player has been told which frames it can send.
    video_ready: bool,
    /// The bar's slide away on scroll.
    bar: bar::BarState,
    /// Item pages loading ahead of a click.
    prefetch: Prefetch,
}

impl Browser {
    pub fn new(session: Session, config: &Config, wake: Waker) -> Self {
        Self::build(session, config, wake, true)
    }

    /// The browser of a session signed in without the server: Downloads is its only page, with no
    /// Home request and no tabs. The engine's offline services start no transfer or websocket.
    pub fn offline(session: Session, config: &Config, wake: Waker) -> Self {
        Self::build(session, config, wake, false)
    }

    fn build(session: Session, config: &Config, wake: Waker, online: bool) -> Self {
        let requests = Requests {
            client: session.client.clone(),
            wake: wake.clone(),
        };
        let woken = Arc::new(AtomicBool::new(false));
        let (told, noted) = (wake.clone(), woken.clone());
        let engine_wake = Wake::from_waker(move || {
            noted.store(true, Ordering::Relaxed);
            told();
        });
        let services = if online {
            Services::new(session, &engine_wake)
        } else {
            Services::offline(session, &engine_wake)
        };
        let home = if online {
            HomePage::new(config.home.clone(), &requests)
        } else {
            HomePage::idle(config.home.clone())
        };
        let seen = services.user_data;
        let mut pages = Vec::new();
        if !online {
            pages.push(Slot {
                page: Box::new(DownloadsPage::new(&requests)),
                place: Place::default(),
                seen,
            });
        }
        Self {
            pictures: Pictures::new(requests.client.clone(), wake.clone()),
            appearance: Appearance::of(config),
            hide_spoilers: config.hide_spoilers.unwrap_or(false),
            home,
            home_place: Place::default(),
            home_seen: seen,
            pages,
            turned: false,
            window: Cell::default(),
            scale: Cell::new(1.),
            woken,
            video_ready: false,
            bar: bar::BarState::new(wake),
            prefetch: Prefetch::default(),
            requests,
            services,
        }
    }

    /// Drops the loaded posters and backdrops from memory; pages ask for them again as shown.
    pub fn clear_images(&self) {
        self.pictures.clear_memory();
    }

    /// The settings that change how things look were saved.
    pub fn restyle(&mut self, config: &Config) {
        self.appearance = Appearance::of(config);
        self.hide_spoilers = config.hide_spoilers.unwrap_or(false);
        if self.services.online && *self.home.settings() != config.home {
            self.home = HomePage::new(config.home.clone(), &self.requests);
        }
    }

    fn open(&self) -> &dyn Page {
        self.pages.last().map_or(&self.home, |slot| slot.page.as_ref())
    }

    /// Whether everything the open page asked for is here, for a snapshot to wait on.
    pub fn settled(&self) -> bool {
        !self.open().loading() && !self.pictures.busy()
    }

    /// Ticks the session's services and takes what finished loading. An error that ends the
    /// session comes back for the shell to act on, and so do the events that are the shell's.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx, layers: &mut Layers) -> (bool, Option<Error>, Vec<AppEvent>) {
        self.scale.set(tx.scale());
        if !self.video_ready
            && let Some(import) = crate::video::import()
        {
            self.video_ready = true;
            self.services.playback.set_video_import(import);
        }
        let mut changed = self.woken.swap(false, Ordering::Relaxed);
        if self.bar.take_dirty() {
            // The scroll behind it was the user's, but Rune lands a change that comes from a poll at
            // once: the bar fades.
            tx.animated();
            changed = true;
        }
        self.services.tick();
        // A cast's progress moves between the receiver's reports: redraw the bar and panel card.
        if cast::has_bar(&self.services)
            && self.services.cast.casting().is_some_and(|casting| {
                casting.playing && !casting.paused && casting.duration.is_some_and(|duration| !duration.is_zero())
            })
        {
            tx.wake_after(std::time::Duration::from_millis(500));
        }
        let mut expired = None;
        changed |= self.pictures.arrived();
        let user_data = self.services.user_data;
        self.prefetch.tick(&self.requests, user_data);
        let mut work = Work {
            requests: &self.requests,
            services: &mut self.services,
            clock,
            tx,
            menu_open: layers.modal(),
            layers: None,
            pending_close: false,
            expired: &mut expired,
        };
        let home_open = self.pages.is_empty();
        changed |= self.home.poll(&mut work);
        if home_open && self.home_seen != user_data {
            self.home_seen = user_data;
            self.home.refresh(work.requests);
        }
        let last = self.pages.len().saturating_sub(1);
        for (index, slot) in self.pages.iter_mut().enumerate() {
            changed |= slot.page.poll(&mut work);
            if index == last && slot.seen != user_data {
                slot.seen = user_data;
                slot.page.refresh(work.requests);
            }
        }
        changed |= match self.pages.last_mut() {
            None => self.home.tick(&mut work),
            Some(slot) => slot.page.tick(&mut work),
        };
        changed |= layers.poll_dialogs(&mut work);
        if work.pending_close {
            layers.close_popup();
            changed = true;
        }
        let events = std::mem::take(&mut self.services.events);
        (changed, expired, events)
    }

    /// The key of the open page's scroll area.
    fn page_key(&self) -> String {
        format!("page-{}", self.pages.len())
    }

    fn place(&self) -> &Place {
        self.pages.last().map_or(&self.home_place, |slot| &slot.place)
    }

    /// Pages change all day: the old one doesn't linger over the new.
    fn turn(&mut self, tx: &mut Tx) {
        tx.instant();
        self.turned = true;
    }

    /// Whether another page came up since the last call.
    pub fn take_turned(&mut self) -> bool {
        std::mem::take(&mut self.turned)
    }

    /// Opens a page over the open one.
    pub fn push(&mut self, page: impl Page, tx: &mut Tx) {
        // The card this opened from, for the way back.
        if let Some(at) = tx.focused().and_then(place_of) {
            self.place().cursor.set(at);
        }
        self.bar.reset();
        self.turn(tx);
        self.pages.push(Slot {
            page: Box::new(page),
            place: Place::default(),
            seen: self.services.user_data,
        });
    }

    /// Opens a page of the bar's: alone over Home.
    pub fn open_tab(&mut self, page: Option<impl Page>, tx: &mut Tx) {
        self.turn(tx);
        self.leave_all();
        self.bar.reset();
        match page {
            Some(page) => self.push(page, tx),
            None => tx.scroll_to_y(self.page_key(), 0.),
        }
    }

    #[cfg(any(test, feature = "snap"))]
    pub fn open_gallery(&mut self) {
        self.bar.reset();
        self.pages.push(Slot {
            page: Box::new(gallery::GalleryPage::new()),
            place: Place::default(),
            seen: self.services.user_data,
        });
    }

    fn leave_all(&mut self) {
        while let Some(mut slot) = self.pages.pop() {
            slot.page.on_leave(&mut self.services);
        }
    }

    pub fn requests(&self) -> &Requests {
        &self.requests
    }

    /// Opens an item's page, or the grid of what holds others. Offline there is nowhere to go:
    /// item pages need the server, while a download plays from disk.
    pub fn open_item(&mut self, item: &BaseItemDto, tx: &mut Tx) {
        if !self.services.online {
            return;
        }
        match item.kind {
            BaseItemKind::CollectionFolder | BaseItemKind::UserView | BaseItemKind::Folder => {
                self.open_library(item, false, tx);
            }
            BaseItemKind::Person => {
                let page = PersonPage::new(item.id.clone(), &self.requests);
                self.push(page, tx);
            }
            _ => self.open_id(item.id.clone(), tx),
        }
    }

    pub fn open_id(&mut self, id: String, tx: &mut Tx) {
        let page = match self.prefetch.take(&id, self.services.user_data) {
            Some(started) => ItemPage::started(id, started, &self.requests),
            None => ItemPage::new(id, &self.requests),
        };
        self.push(page, tx);
    }

    /// The pointer came onto an item's card, or left it: its page loads ahead of a click.
    pub fn hover(&mut self, item: &BaseItemDto, on: bool, tx: &mut Tx) {
        let has_page = !matches!(
            item.kind,
            BaseItemKind::CollectionFolder | BaseItemKind::UserView | BaseItemKind::Folder | BaseItemKind::Person
        );
        if has_page && self.services.online {
            self.prefetch.hover(&item.id, on, tx);
        }
    }

    fn open_library(&mut self, library: &BaseItemDto, newest_first: bool, tx: &mut Tx) {
        let page = LibraryPage::new(library, newest_first, &self.requests);
        self.push(page, tx);
    }

    pub fn open_search(&mut self, tx: &mut Tx) {
        if !self.services.online {
            return;
        }
        if self.page::<SearchPage>().is_some() {
            if let Some(slot) = self.pages.last_mut() {
                let page: &mut dyn Any = slot.page.as_mut();
                if let Some(search) = page.downcast_mut::<SearchPage>() {
                    search.focus(tx);
                }
            }
            return;
        }
        let page = SearchPage::new(&self.requests);
        self.push(page, tx);
    }

    pub fn open_favorites(&mut self, tx: &mut Tx) {
        let page = FavoritesPage::new(&self.requests);
        self.open_tab(Some(page), tx);
    }

    pub fn open_settings(&mut self, tx: &mut Tx) {
        if self.page::<SettingsPage>().is_none() {
            let page = SettingsPage::new(&self.requests);
            self.push(page, tx);
        }
    }

    pub fn open_downloads(&mut self, tx: &mut Tx) {
        if self.page::<DownloadsPage>().is_none() {
            let page = DownloadsPage::new(&self.requests);
            self.push(page, tx);
        }
    }

    /// A playback session started. The open player takes it over: the last session's frame stays
    /// up until the next one's comes.
    pub fn player_started(&mut self, tx: &mut Tx) {
        // The player takes the keyboard: nothing behind it keeps focus.
        tx.blur();
        if self.page::<PlayerPage>().is_none() {
            self.push(PlayerPage::new(tx.clock()), tx);
        }
    }

    pub fn player_ended(&mut self, tx: &mut Tx) {
        if self.page::<PlayerPage>().is_some() {
            tx.set_full_screen(false);
            self.back(tx);
        }
    }

    /// Closes the open page, returning to where the one under it was. Returns whether there was
    /// one to close. An offline session's Downloads is its root and can't be closed.
    pub fn back(&mut self, tx: &mut Tx) -> bool {
        if !self.services.online && self.pages.len() <= 1 {
            return false;
        }
        let Some(mut slot) = self.pages.pop() else {
            return false;
        };
        slot.page.on_leave(&mut self.services);
        self.turn(tx);
        self.bar.reset();
        let place = self.place();
        let scroll = place.scroll.get();
        let cursor = place.cursor.get();
        tx.scroll_to_instant(self.page_key(), 0., scroll);
        if let Some(slot) = self.pages.last_mut() {
            let page: &mut dyn Any = slot.page.as_mut();
            if let Some(search) = page.downcast_mut::<SearchPage>() {
                search.focus(tx);
                return true;
            }
        }
        tx.focus_when_shown(place_key(cursor), tx.focus_visible());
        true
    }

    /// Updates every page of type `P` on the stack, when one kept below another needs to follow
    /// a change made on top (a search term remembered while a result is open).
    pub(super) fn update_page<P: Page>(&mut self, mut update: impl FnMut(&mut P)) {
        for slot in &mut self.pages {
            let page: &mut dyn Any = slot.page.as_mut();
            if let Some(page) = page.downcast_mut::<P>() {
                update(page);
            }
        }
    }

    /// Asks again for a page that failed.
    pub fn retry(&mut self) {
        match self.pages.last_mut() {
            None => self.home.reload(&self.requests),
            Some(slot) => slot.page.reload(&self.requests),
        }
    }

    pub fn on_key(&mut self, event: &KeyEvent, clock: f64, tx: &mut Tx, layers: &mut Layers) -> (bool, Option<Error>) {
        let mut expired = None;
        let mut work = Work {
            requests: &self.requests,
            services: &mut self.services,
            clock,
            tx: &mut *tx,
            menu_open: layers.modal(),
            layers: Some(layers),
            pending_close: false,
            expired: &mut expired,
        };
        let taken = match self.pages.last_mut() {
            None => self.home.on_key(event, &mut work),
            Some(slot) => slot.page.on_key(event, &mut work),
        };
        (taken || self.cursor_key(event, tx), expired)
    }

    fn cursor_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.mods.cmd && event.key == Key::Command('f') {
            self.open_search(tx);
            return true;
        }
        let plain = !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo);
        let step = match event.key {
            Key::Left if event.mods.alt => return self.back(tx),
            Key::Escape | Key::Backspace if plain => return self.back(tx),
            Key::Left if plain => Move::Left,
            Key::Right if plain => Move::Right,
            Key::Up if plain => Move::Up,
            Key::Down if plain => Move::Down,
            _ => return false,
        };
        let sections: Vec<Section> = self.open().sections();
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
            None if step == Move::Up && self.services.online => {
                self.bar.show();
                tx.focus(bar::tab_key(self.open_tab_id()), true);
            }
            None => {}
        }
        true
    }

    /// Whether the bar offers Back: there's a page over Home, or over an offline session's
    /// Downloads.
    pub(super) fn can_go_back(&self) -> bool {
        if self.services.online {
            !self.pages.is_empty()
        } else {
            self.pages.len() > 1
        }
    }

    /// Whether the bar shows Back rather than the mascot: a tab's own page is where its tab leads.
    fn offers_back(&self) -> bool {
        let on_tab = self.pages.len() == 1 && self.open().tab().is_some();
        self.can_go_back() && !on_tab
    }

    /// The tab that's open: the one the first page over Home is under, the library its item is in,
    /// or Home.
    fn open_tab_id(&self) -> Option<&str> {
        let first = self.pages.first()?;
        first.page.tab().or_else(|| {
            let kind = first.page.library()?;
            let mut libraries = self.home.libraries().iter();
            let library = libraries.find(|library| library.collection_type == Some(kind))?;
            // Two libraries of films: either could be the one.
            let another = libraries.any(|library| library.collection_type == Some(kind));
            (!another).then_some(library.id.as_str())
        })
    }

    /// What a view draws with, also for the parts of a page built outside its `view`: the rows of a
    /// virtual list.
    pub fn scene(&self, look: Look) -> Scene<'_> {
        let (width, height, full_screen) = self.window.get();
        Scene {
            look,
            pictures: &self.pictures,
            services: &self.services,
            hide_spoilers: self.hide_spoilers,
            width,
            height,
            scale: self.scale.get(),
            full_screen,
        }
    }

    /// The open page, if it's a `P`.
    pub fn page<P: Page>(&self) -> Option<&P> {
        let page: &dyn Any = self.open();
        page.downcast_ref()
    }

    pub fn view(&self, state: &State, cx: &mut Cx<State>) -> El {
        let frame = self.open().frame();
        let look = self.appearance.look(cx);
        // A cast's controller draws in the app's own theme; there's no video to keep dark for.
        let look = if frame == Frame::Bare && !self.services.is_casting() {
            look.over_video()
        } else {
            look
        };
        self.pictures.begin_frame();
        // The page of a film or a show takes its poster's colours.
        let hue = self.open().poster().and_then(|poster| self.pictures.hue(&poster));
        let look = hue.map_or(look, |hue| look.tinted(hue));
        cx.foreground(look.ink);
        let (width, height) = cx.window_size();
        self.window.set((width, height, cx.is_full_screen()));
        let scene = self.scene(look);
        let content = self.open().view(state, scene);
        let mut root = el().w_full().h_full();
        root = match frame {
            Frame::Bare => root.fill(rune::Color::BLACK).child(content.key(self.page_key())),
            Frame::Fixed => root
                .gradient(look.backdrop_top, look.backdrop_bottom)
                .child(
                    el().key(self.page_key())
                        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                        .child(content),
                )
                .child(self.bar(state, scene)),
            Frame::Scrolling => {
                let scroll = self.place().scroll.clone();
                let follow = self.bar.clone();
                root.gradient(look.backdrop_top, look.backdrop_bottom)
                    .child(
                        col()
                            .key(self.page_key())
                            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                            .scroll(ScrollSpec::default())
                            .scroll_margin(24.)
                            .on_scroll_offset(move |pos| {
                                scroll.set(pos.offset[1]);
                                follow.follow(pos, 2. * tabbyfin_core::layout::SPOTLIGHT_BAR_H);
                            })
                            .pb(if cast::has_bar(&self.services) {
                                cast::room()
                            } else {
                                0.
                            })
                            .child(content),
                    )
                    .child(self.bar(state, scene))
            }
        };
        if frame != Frame::Bare {
            root = root
                .children(self.open().overlay(state, scene))
                .children(cast::now_casting(state, scene));
        }
        root.children(state.layers.view(state, scene))
    }
}

impl Layers {
    /// Lets the open dialogs take what finished. Returns whether one changed or closed.
    fn poll_dialogs(&mut self, work: &mut Work) -> bool {
        use crate::ui::Polled;
        let mut changed = false;
        self.dialogs().retain_mut(|dialog| {
            let polled = Dialog::poll(dialog.as_mut(), work);
            changed |= polled != Polled::Same;
            polled != Polled::Close
        });
        changed
    }
}

impl State {
    /// The open page, if it's a `P`.
    pub(crate) fn page<P: Page>(&self) -> Option<&P> {
        self.browser()?.page()
    }

    /// The open page, if it's a `P`, with what its handlers need beside it.
    pub(crate) fn page_mut<P: Page>(&mut self) -> Option<(&mut P, &Requests, &mut Services)> {
        let browser = self.browser_mut()?;
        let page: &mut dyn Any = match browser.pages.last_mut() {
            None => &mut browser.home,
            Some(slot) => slot.page.as_mut(),
        };
        Some((page.downcast_mut()?, &browser.requests, &mut browser.services))
    }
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

#[cfg(test)]
mod tests;
