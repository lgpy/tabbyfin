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
    /// A person's movies and shows.
    Person {
        id: String,
        name: String,
    },
    /// The user's libraries, the phone's bottom bar's second place.
    Libraries,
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
pub enum NavRequest {
    /// Opens a page on top of the stack.
    Push(Route),
    /// Closes the top page, like the Back button.
    Back,
    /// Puts the keyboard in the top bar's search box, opening it. A page's own menu asks for
    /// this on Ctrl/Cmd+F: egui keeps the keys while a popup is open, so the shell's binding
    /// never sees that key, and the account menu has always closed itself and focused the box.
    OpenSearch,
}
