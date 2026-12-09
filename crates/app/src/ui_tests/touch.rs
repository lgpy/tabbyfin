//! The phone's layout (`layout::Size::Compact`), driven headless with touch controls on for the
//! runtime: the dock's tabs, the library's grid, the item page's Resume and More, and a long
//! press opening a card's menu.

use jellyfin::models::CollectionType;

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer};

/// The movie the fixtures give.
const MOVIE: &str = "d265861eae31cee1d44b13adac305eac";

fn home_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    server.json("GET", "/Items", "items_movies");
    server.json("GET", "/Items/Filters", "item_filters");
    server
}

fn movies_route() -> Route {
    Route::Library {
        id: "ui-test-movies".into(),
        name: "Movies".into(),
        collection_type: Some(CollectionType::Movies),
        newest_first: false,
    }
}

/// The dock leads to the desktop bar's tabs (Home, each library view, Favorites), each right
/// above Home; the top row has Search, SyncPlay and the account, but no Settings.
#[test]
fn the_dock_opens_its_tabs_above_home() {
    let _config = ConfigDir::new("touch-dock-tabs");
    let server = home_server();
    let mut h = AppHarness::phone(&server);
    h.wait_for_label("Continue Watching");
    assert!(!h.has_label("My Media"), "no libraries shelf on a phone");
    for tab in ["Home", "Collections", "More", "Favorites"] {
        assert!(
            h.has_role_label("tab", tab),
            "a {tab} dock tab; tabs: {:?}",
            h.labels("tab")
        );
    }
    assert!(!h.has_role_label("tab", "Search"));
    assert!(
        !h.has_role_label("button", "Settings"),
        "no Settings button in a phone's top row"
    );
    assert!(h.has_role_label("button", "Search"));

    // A tap (touch press and release) on the Collections dock tab.
    let at = h.bounds_of("tab", "Collections").expect("the Collections tab");
    let (cx, cy) = (at[0] + at[2] * 0.5, at[1] + at[3] * 0.5);
    h.touch_down(cx, cy);
    h.touch_up(cx, cy);
    h.wait_for_role_label("combo-box", "Sort");
    assert!(!h.has_label("Back"), "a tab's page is a root");
}

/// A long press on a card opens its menu, as a right click does with a mouse, and doesn't open
/// the card.
#[test]
fn a_long_press_on_a_card_opens_its_menu() {
    let _config = ConfigDir::new("touch-long-press");
    let server = home_server();
    let mut h = AppHarness::phone(&server);
    h.push(movies_route());
    h.wait_for_label("2 items");

    let at = h.bounds_of("button", "Test Movie (2024)").expect("the card");
    h.long_press_at(at[0] + at[2] * 0.5, at[1] + at[3] * 0.5);
    h.wait_for_role_label("menu-item", "Watched");
    assert_eq!(
        h.top_title().as_deref(),
        Some("Movies"),
        "the press didn't open the card"
    );
    assert!(h.has_role_label("menu-item", "Watched"), "the menu stays open");
}

/// A phone's item page is Spotlight's: Resume (or Play) across the page less the More button,
/// and no other action on the page itself.
#[test]
fn a_phones_item_page_has_resume_and_more() {
    let _config = ConfigDir::new("touch-item");
    let server = FixtureServer::start();
    server.json("GET", "/Items/d265861eae31cee1d44b13adac305eac", "item_movie");
    let mut h = AppHarness::phone(&server);
    h.push(Route::Item {
        id: MOVIE.into(),
        name: "Test Movie (2024)".into(),
    });
    h.wait_for_role_label("button", "More");
    assert!(
        h.has_role_label("button", "Play") || h.has_role_label("button", "Resume"),
        "the main action; labels: {:?}",
        h.all_names()
    );
    assert!(h.has_role_label("button", "More"));
    // The page's only actions: everything else is in More's sheet.
    for name in ["Watched", "Favorite", "From start", "Download", "Shuffle"] {
        assert!(
            !h.has_role_label("button", name),
            "{name} is in the sheet, not on the page"
        );
    }
}
