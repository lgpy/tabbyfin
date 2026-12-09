//! The dialog wiring from the pages that open them: *Add to playlist…* from a Favorites card
//! and from a Library card (right-click menu, then the dialog, then a playlist picked), and
//! the playlist item page's *Edit…* and *Delete playlist…* dialogs (More menu, then the
//! dialog, then a save or a confirmed delete). The item page's own *Add to playlist* is in
//! the parent module (`dialogs.rs`); Search and Person cards open their dialogs through the
//! same right-click `open_item_menu` shape Favorites uses, so they are not repeated here.

use jellyfin::models::CollectionType;
use serde_json::json;

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer};

/// The favorite movie the Favorites server gives.
const FAV_MOVIE: &str = "fav-movie-1";
/// The first movie of the captured `/Items` fixture (the Library grid's first card, sorted
/// by name).
const SECOND_MOVIE: &str = "e3d531e90b24926325c2f94f12019dfc";
/// The playlist the item-page tests open.
const PLAYLIST: &str = "pl1";

/// Two playlists, as the *Add to playlist* dialog's list request answers them.
fn playlists() -> serde_json::Value {
    json!({
        "Items": [
            { "Id": "p1", "Name": "Road trip", "Type": "Playlist", "ChildCount": 3 },
            { "Id": "p2", "Name": "Rainy days", "Type": "Playlist", "ChildCount": 1 },
        ],
        "TotalRecordCount": 2,
    })
}

fn empty_items() -> serde_json::Value {
    json!({ "Items": [], "TotalRecordCount": 0 })
}

/// Answers the duplicate check for `p2` (a movie is looked up there first) and takes the
/// addition to it.
fn take_addition(server: &FixtureServer) {
    server.json_value("GET", "/Playlists/p2/Items", &empty_items());
    server.status("POST", "/Playlists/p2/Items", 204);
}

/// The dialog is open with both playlists listed: picking *Rainy days* adds `movie_id` to
/// that playlist only, and closes the dialog once the server took it.
fn pick_rainy_days(h: &mut AppHarness, server: &FixtureServer, movie_id: &str) {
    h.wait_for_role_label("button", "Rainy days, 1 item");
    assert!(
        h.has_label("Add to playlist"),
        "the dialog's title; labels: {:?}",
        h.all_names()
    );
    assert!(h.has_role_label("button", "Road trip, 3 items"));

    h.click_role_label("button", "Rainy days, 1 item");
    h.step_until("the dialog to close", |h| {
        !h.has_role_label("button", "Rainy days, 1 item")
    });
    assert_eq!(server.requests("GET", "/Playlists/p2/Items"), 1);
    assert_eq!(server.requests("POST", "/Playlists/p2/Items"), 1);
    assert_eq!(server.requests("POST", "/Playlists/p1/Items"), 0);
    assert_eq!(
        server.queries("POST", "/Playlists/p2/Items"),
        [format!("ids={movie_id}")]
    );
}

/// A server whose one favorite film is `FAV_MOVIE`, with the dialog's playlists answered by
/// their own query (mounted first, ahead of the per-kind answers).
fn favorites_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json_value_for_query("GET", "/Items", "includeItemTypes", "Playlist", &playlists());
    server.json_value_for_query(
        "GET",
        "/Items",
        "includeItemTypes",
        "Movie",
        &json!({
            "Items": [{ "Id": FAV_MOVIE, "Name": "Fav Film", "Type": "Movie" }],
            "TotalRecordCount": 1,
            "StartIndex": 0,
        }),
    );
    server.json_value_for_query("GET", "/Items", "includeItemTypes", "Series", &empty_items());
    server.json_value_for_query("GET", "/Items", "includeItemTypes", "Episode", &empty_items());
    server.json_value(
        "GET",
        "/Items/fav-movie-1",
        &json!({ "Id": FAV_MOVIE, "Name": "Fav Film", "Type": "Movie" }),
    );
    take_addition(&server);
    server
}

/// *Add to playlist…* on a Favorites card opens the dialog listing the user's playlists, and
/// picking one adds the card's film to it.
#[test]
fn add_to_playlist_from_a_favorites_card_adds_to_the_picked_playlist() {
    let _config = ConfigDir::new("dialog-wiring-favorites-add");
    let server = favorites_server();
    let mut h = AppHarness::signed_in(&server);
    h.push(Route::Favorites);
    h.wait_for_role_label("button", "Fav Film");

    h.right_click_role_label("button", "Fav Film");
    h.wait_for_role_label("menu-item", "Add to playlist…");
    h.click_role_label("menu-item", "Add to playlist…");

    pick_rainy_days(&mut h, &server, FAV_MOVIE);
    h.step_until("the added toast", |h| h.has_label_contains("Added to Rainy days"));
}

/// The library server of `library.rs` (Home's answers included), except the dialog's
/// playlist list is answered by its own query, mounted ahead of the grid's general one.
fn library_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json_value_for_query("GET", "/Items", "includeItemTypes", "Playlist", &playlists());
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    server.json("GET", "/Items", "items_movies");
    server.json("GET", "/Items/Filters", "item_filters");
    take_addition(&server);
    server
}

/// The same path from a Library card: its menu opens the dialog, and picking a playlist
/// adds the card's film there.
#[test]
fn add_to_playlist_from_a_library_card_adds_to_the_picked_playlist() {
    let _config = ConfigDir::new("dialog-wiring-library-add");
    let server = library_server();
    let mut h = AppHarness::signed_in(&server);
    h.push(Route::Library {
        id: "ui-test-movies".into(),
        name: "Movies".into(),
        collection_type: Some(CollectionType::Movies),
        newest_first: false,
    });
    h.step_until("the library page", |h| h.has_label("2 items") && h.has_label("Year"));
    h.wait_for_role_label("button", "Second Movie (2025)");

    h.right_click_role_label("button", "Second Movie (2025)");
    h.wait_for_role_label("menu-item", "Add to playlist…");
    h.click_role_label("menu-item", "Add to playlist…");

    pick_rainy_days(&mut h, &server, SECOND_MOVIE);
    h.step_until("the added toast", |h| h.has_label_contains("Added to Rainy days"));
}

/// The playlist item the item-page tests open: deletable, and empty.
fn playlist_item() -> serde_json::Value {
    json!({
        "Id": PLAYLIST,
        "Name": "Road trip",
        "Type": "Playlist",
        "ChildCount": 0,
        "CanDelete": true,
    })
}

/// A server with that playlist's page: the item, no entries, and private (which the *Edit*
/// dialog reads when it opens).
fn playlist_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json_value("GET", "/Items/pl1", &playlist_item());
    server.json_value("GET", "/Playlists/pl1/Items", &empty_items());
    server.json_value(
        "GET",
        "/Playlists/pl1",
        &json!({ "OpenAccess": false, "open_access": false }),
    );
    server
}

/// The playlist's page, with its *More* button up.
fn playlist_page(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Item {
        id: PLAYLIST.into(),
        name: "Road trip".into(),
    });
    h.wait_for_role_label("button", "More");
    h
}

/// *Edit…* opens the dialog prefilled with the playlist's name (typing appends to it, so
/// the field can only end up renamed from the name it opened with), and *Save* sends the
/// rename to the server and closes the dialog.
#[test]
fn edit_playlist_dialog_is_prefilled_and_save_posts_the_new_name() {
    let _config = ConfigDir::new("dialog-wiring-edit-playlist");
    let server = playlist_server();
    server.status("POST", "/Playlists/pl1", 204);
    let mut h = playlist_page(&server);

    h.click_role_label("button", "More");
    h.wait_for_role_label("menu-item", "Edit…");
    h.click_role_label("menu-item", "Edit…");
    h.wait_for_label("Edit playlist");
    // The sharing read the dialog opens with has landed.
    h.wait_for_label("Everyone on this server can see it");

    h.type_text("!");
    h.step_until("the name with the suffix", |h| h.has_label("Road trip!"));

    h.click_role_label("button", "Save");
    h.step_until("the dialog to close", |h| !h.has_label("Road trip!"));
    assert_eq!(server.requests("POST", "/Playlists/pl1"), 1);
    assert_eq!(
        server.bodies("POST", "/Playlists/pl1"),
        [json!({ "Name": "Road trip!", "IsPublic": false })]
    );
}

/// *Delete playlist…* only asks: nothing is deleted until the confirmation's *Delete* is
/// picked, and then the playlist is gone from the server and the page goes back.
#[test]
fn delete_playlist_asks_first_then_deletes_and_goes_back() {
    let _config = ConfigDir::new("dialog-wiring-delete-playlist");
    let server = playlist_server();
    server.status("DELETE", "/Items/pl1", 204);
    let mut h = playlist_page(&server);

    h.click_role_label("button", "More");
    h.wait_for_role_label("menu-item", "Delete playlist…");
    h.click_role_label("menu-item", "Delete playlist…");
    h.wait_for_label("Delete \u{201c}Road trip\u{201d}?");
    assert_eq!(
        server.requests("DELETE", "/Items/pl1"),
        0,
        "the menu pick deleted without asking"
    );

    h.click_role_label("button", "Delete");
    h.step_until("back off the deleted playlist", |h| {
        h.top_title().as_deref() != Some("Road trip") && h.has_label_contains("Deleted Road trip")
    });
    assert_eq!(server.requests("DELETE", "/Items/pl1"), 1);
}
