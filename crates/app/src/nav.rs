//! Where pages lead: the routes the shell's page stack is made of, and the requests pages make
//! to change it.
//!
//! Pages don't hold the shell. They push a [`NavRequest`] into their `PageCx`, and the shell
//! applies it after the frame.

use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Home,
    /// A library or folder-like item, shown as a grid.
    Library {
        id: String,
        name: String,
        collection_type: Option<CollectionType>,
        /// Start sorted by date added, newest first (a *Latest* shelf's title leads here).
        newest_first: bool,
    },
    /// A detail page: movie, series, season or episode.
    Item {
        id: String,
        name: String,
    },
    /// A person's page: their portrait, biography and what of theirs is in the library.
    Person {
        id: String,
        name: String,
        /// The film or show the person was opened from (its cast), whose picture heads a phone's
        /// page; `None` from Search, where one of their own works stands in.
        from: Option<String>,
    },
    Search,
    /// What the user marked favorite, the desktop bar's last tab.
    Favorites,
    /// What the user marked favorite of one kind, as a grid (Favorites' *See all*).
    FavoritesOf(BaseItemKind),
    /// What's downloaded and on its way, from the account menu.
    Downloads,
    Settings,
    /// One section of Settings on a page of its own: a phone's Settings is a list of them.
    SettingsSection(crate::views::settings::Section),
}

impl Route {
    /// A person's page opened from `from`'s cast: an episode's or a season's person is headed by
    /// their show, so `from` is the series there.
    pub fn person(id: &str, name: &str, from: Option<&BaseItemDto>) -> Self {
        let from = from.map(|item| match item.kind {
            BaseItemKind::Episode | BaseItemKind::Season => item.series_id.clone().unwrap_or_else(|| item.id.clone()),
            _ => item.id.clone(),
        });
        Route::Person {
            id: id.to_owned(),
            name: name.to_owned(),
            from,
        }
    }

    pub fn for_item(item: &BaseItemDto) -> Self {
        match item.kind {
            BaseItemKind::CollectionFolder | BaseItemKind::UserView | BaseItemKind::Folder => Route::Library {
                id: item.id.clone(),
                name: item.name.clone(),
                collection_type: item.collection_type,
                newest_first: false,
            },
            _ => Route::Item {
                id: item.id.clone(),
                name: item.name.clone(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum NavRequest {
    /// Opens a page on top of the stack.
    Push(Route),
    /// Closes the top page, like the Back button.
    Back,
    /// Puts the keyboard in a page's own search field, opening the results where the page has
    /// none. A page's own menu asks for this on Ctrl/Cmd+F: egui keeps the keys while a popup is
    /// open, so the shell's binding never sees that key.
    OpenSearch,
}
