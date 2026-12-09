//! The *Add to playlist* dialog over a real item page: its rows, a click that adds, and an
//! addition in flight that neither Esc nor a click outside dismisses.
//!
//! The playlist page's *Edit…* and *Delete playlist…* confirmations, and *Add to playlist…*
//! from the Favorites and Library cards, are driven end to end in the `dialog_wiring`
//! submodule below (its file sits beside this one).

#[path = "dialog_wiring.rs"]
pub mod dialog_wiring;

use std::time::Duration;

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer};

/// The movie the fixtures give.
const MOVIE: &str = "d265861eae31cee1d44b13adac305eac";

/// The server with two playlists, ready to take an addition to either (`delay` to answer one).
fn server_with_playlists(delay: Duration) -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/Items/d265861eae31cee1d44b13adac305eac", "item_movie");
    server.json_value(
        "GET",
        "/Items",
        &serde_json::json!({
            "Items": [
                { "Id": "p1", "Name": "Road trip", "Type": "Playlist", "ChildCount": 3 },
                { "Id": "p2", "Name": "Rainy days", "Type": "Playlist", "ChildCount": 1 },
            ],
            "TotalRecordCount": 2,
        }),
    );
    server.json_value(
        "GET",
        "/Playlists/p2/Items",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    server.status_after("POST", "/Playlists/p2/Items", 204, delay);
    server
}

/// The movie's page with *Add to playlist…* picked: the dialog up, its rows loaded.
fn add_to_playlist(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Item {
        id: MOVIE.into(),
        name: "Test Movie (2024)".into(),
    });
    h.wait_for_role_label("button", "More");
    h.click_role_label("button", "More");
    h.wait_for_role_label("menu-item", "Add to playlist…");
    h.click_role_label("menu-item", "Add to playlist…");
    h.wait_for_role_label("button", "Rainy days, 1 item");
    h
}

/// Each playlist is one row, named with its entry count.
#[test]
fn add_to_playlist_lists_each_playlist_as_a_row() {
    let _config = ConfigDir::new("dialogs-add-rows");
    let server = server_with_playlists(Duration::ZERO);
    let h = add_to_playlist(&server);
    assert!(
        h.has_role_label("button", "Road trip, 3 items"),
        "labels: {:?}",
        h.all_names()
    );
    assert!(h.has_role_label("button", "Rainy days, 1 item"));
}

/// A click on a row adds the item to that playlist and closes the dialog.
#[test]
fn a_click_on_a_row_adds_to_that_playlist() {
    let _config = ConfigDir::new("dialogs-add-click");
    let server = server_with_playlists(Duration::ZERO);
    let mut h = add_to_playlist(&server);

    h.click_role_label("button", "Rainy days, 1 item");
    // It closes only once the server took the addition.
    h.step_until("the dialog to close", |h| {
        !h.has_role_label("button", "Rainy days, 1 item")
    });
    // The duplicate check read the playlist, then the movie went into that one, not the other.
    assert_eq!(server.requests("GET", "/Playlists/p2/Items"), 1);
    assert_eq!(server.requests("POST", "/Playlists/p2/Items"), 1);
    assert_eq!(server.requests("POST", "/Playlists/p1/Items"), 0);
    assert_eq!(server.queries("POST", "/Playlists/p2/Items"), [format!("ids={MOVIE}")]);
}

/// While the addition is out, Esc and a click on the backdrop leave the dialog open, since
/// closing it would drop the request and its toast; once the server answers it closes, having
/// sent the addition once.
#[test]
fn an_addition_in_flight_keeps_the_dialog_open() {
    let _config = ConfigDir::new("dialogs-add-busy");
    let server = server_with_playlists(Duration::from_millis(600));
    let mut h = add_to_playlist(&server);

    h.click_role_label("button", "Rainy days, 1 item");
    h.escape();
    h.frames(3);
    // A click on the dimmed page, outside the dialog.
    h.click_at(5.0, 5.0);
    h.frames(3);
    assert!(
        h.has_role_label("button", "Rainy days, 1 item"),
        "closed while busy; labels: {:?}",
        h.all_names()
    );

    h.step_until("the dialog to close", |h| {
        !h.has_role_label("button", "Rainy days, 1 item")
    });
    assert_eq!(server.requests("POST", "/Playlists/p2/Items"), 1);
    h.step_until("the added toast", |h| h.has_label_contains("Added to Rainy days"));
}
