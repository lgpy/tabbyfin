//! The screens: the signed-in shell and its pages, sign-in, the player, dialogs.
//!
//! A page is a plain struct implementing Page, kept on the shell's stack while it's open, and
//! drawn each frame from the app state. Pages never await: their loads are tasks on the app's
//! tokio runtime, polled from Page::poll; their input arrives as key actions (keys.rs) and as
//! handlers on the elements they build, which mutate the app state between frames.

pub mod dialogs;
pub mod downloads;
pub mod favorites;
pub mod home;
pub mod item;
pub mod library;
pub mod login;
pub mod person;
pub mod player;
pub mod search;
pub mod settings;
pub mod shell;
pub mod subtitle_search;
pub mod subtitle_sync;
pub mod value_filters;

use rune::{Cx, El, Tx, col, text};

use crate::app::State;
use crate::keys::{Action, Press, Scope};
use crate::services::Services;
use crate::nav::Route;
use crate::theme::text as text_style;

/// The page for route. The shell applies the result (see shell.rs).
pub fn open(route: Route, client: &jellyfin::Client, user_data: u64) -> Box<dyn Page> {
    match route {
        Route::Home => Box::new(home::HomePage::default()),
        Route::Library {
            id,
            name,
            collection_type,
            newest_first,
        } => Box::new(library::LibraryPage::new(
            library::Source::Folder {
                id,
                collection_type,
                newest_first,
            },
            name,
            client,
            user_data,
        )),
        Route::Item { id, name } => Box::new(item::ItemPage::new(id, name)),
        Route::Person { id, name, from } => Box::new(person::PersonPage::new(id, name, from)),
        Route::Search => Box::new(search::SearchPage::default()),
        Route::Favorites => Box::new(favorites::FavoritesPage::default()),
        Route::FavoritesOf(kind) => Box::new(library::LibraryPage::new(
            library::Source::Favorites { kind },
            favorites::kind_title(kind),
            client,
            user_data,
        )),
        Route::Downloads => Box::new(downloads::DownloadsPage::default()),
        Route::Settings => Box::new(settings::SettingsPage::new()),
        Route::SettingsSection(section) => Box::new(settings::SettingsPage::for_section(section)),
    }
}

/// A page shell for a screen whose real drawing hasn't been ported yet: its title, centred.
pub fn placeholder(s: &State, cx: &mut Cx<State>, title: &str) -> El {
    let t = s.tokens(cx);
    let scale = s.text_scale(cx);
    col()
        .key("placeholder")
        .w_full()
        .h_full()
        .center()
        .child(text(title.to_owned()).font(text_style::style("lg", scale)).color(t.ink))
}

/// A browsing page's keys, its cursor, and what Enter opens. This is the old Browse trait
/// renamed for the Rune model: handlers and polls take the whole app state, and reach the
/// services and the nav requests through it.
pub trait Page {
    /// The top bar's title while the page is on top, in the interface's language.
    fn title(&self) -> String;

    /// The key bindings the page uses, besides the shell's (keys.rs). None leaves Tab, the
    /// arrows, Space and Enter to Rune's own focus, for a page of ordinary controls.
    fn scope(&self) -> Option<Scope> {
        None
    }

    /// Draws the page from the app state.
    fn view(&self, s: &State, cx: &mut Cx<State>) -> El;

    /// Polls the page's tasks and timers; returns whether anything visible changed.
    fn poll(&mut self, _services: &mut Services, _nav: &mut Vec<crate::nav::NavRequest>, _tx: &mut Tx) -> bool {
        false
    }

    /// A key bound in Page::scope, after the top bar. Returns whether the page used it; the
    /// ones it didn't go on to the shell.
    fn on_key(&mut self, _action: Action, _services: &mut Services, _nav: &mut Vec<crate::nav::NavRequest>, _tx: &mut Tx) -> bool {
        false
    }

    /// Text typed while the page has the keyboard and no field owns it: the library's letter
    /// jump. Returns whether the page used it.
    fn on_text(&mut self, _text: &str, _services: &mut Services, _nav: &mut Vec<crate::nav::NavRequest>, _tx: &mut Tx) -> bool {
        false
    }

    /// The search field typed a new term (trimmed, never empty), for the results page to
    /// search for. Only the search page uses it.
    fn set_search_term(&mut self, _term: &str, _services: &mut Services) {}

    /// Enter or Down in the search field: the results page takes the keyboard. Returns
    /// whether it did, i.e. whether there is something to put the cursor on.
    fn enter_results(&mut self, _services: &mut Services) -> bool {
        false
    }

    /// Puts the keyboard in the page's own search field, for Ctrl/Cmd+F and the bar's Search
    /// button: the search page and Settings have one. Returns whether the page has such a field.
    /// The default delegates to Page::focus_search.
    fn focus_search_field(&mut self, _services: &mut Services) -> bool {
        self.focus_search()
    }

    /// Puts the keyboard in the page's own search field without the app state, for the shell's
    /// capture and poll contexts (which have no State to hand): the search page and Settings
    /// implement this. Returns whether the page has such a field.
    fn focus_search(&mut self) -> bool {
        false
    }

    /// How the page's main scroll area moved last frame, for the bar that rides on it to hide
    /// while the page scrolls down and come back as it scrolls up (the shell's hiding bar,
    /// fed with layout::PageScroll::note). None until the page reports one.
    fn page_scroll(&self) -> Option<crate::layout::PageScroll> {
        None
    }

    /// A phone's floating top row: the element (the search page's field) that takes the rest
    /// of the row, with the row's right-hand buttons gone. None for an ordinary page.
    fn phone_top_row(&self, _s: &State, _cx: &mut Cx<State>) -> Option<El> {
        None
    }

    /// A key while one of the page's own dialogs is open, read before the page's bound scope.
    /// Returns whether the page used it.
    fn overlay_key(
        &mut self,
        _press: &Press,
        _services: &mut Services,
        _nav: &mut Vec<crate::nav::NavRequest>,
        _tx: &mut Tx,
    ) -> bool {
        false
    }

    /// Whether one of the page's text fields has the keyboard: while it does, Rune's focus
    /// handling keeps the keys and the app's capture stands aside (except the zoom keys).
    fn text_focused(&self) -> bool {
        false
    }

    /// The page as a library page, for the library's own element handlers (its virtual
    /// grid's builder and visibility reports reach the page through the app state, and a
    /// trait object has no downcast). Only [`library::LibraryPage`] overrides these.
    fn as_library(&self) -> Option<&library::LibraryPage> {
        None
    }

    /// [`Page::as_library`], mutably, for the same handlers.
    fn as_library_mut(&mut self) -> Option<&mut library::LibraryPage> {
        None
    }

    /// The page as a home page, for its element handlers (the same reason as
    /// [`Page::as_library`]). Only [`home::HomePage`] overrides these.
    fn as_home(&self) -> Option<&home::HomePage> {
        None
    }

    /// [`Page::as_home`], mutably, for the same handlers.
    fn as_home_mut(&mut self) -> Option<&mut home::HomePage> {
        None
    }

    /// The page as a settings page, for its own element handlers (the same reason as
    /// [`Page::as_library`]). Only [`settings::SettingsPage`] overrides these.
    fn as_settings(&self) -> Option<&settings::SettingsPage> {
        None
    }

    /// [`Page::as_settings`], mutably, for the same handlers.
    fn as_settings_mut(&mut self) -> Option<&mut settings::SettingsPage> {
        None
    }

    /// Takes the page's keyboard cursor off screen, for the top bar or the search box taking
    /// the keyboard: the next Down on the page shows it where it was.
    fn hide_cursor(&mut self) {}
}
