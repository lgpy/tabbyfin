//! Spotlight's Favorites: the count of each kind under the title, a shelf per kind with *See
//! all*, which opens that kind's favorites as a grid, and the empty state.

use serde_json::json;

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

fn page(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Favorites);
    h
}

/// A server whose favorites are the fixture's two movies and one show, with no episodes.
fn server_with_favorites() -> FixtureServer {
    let server = FixtureServer::start();
    server.json_value_for_query(
        "GET",
        "/Items",
        "includeItemTypes",
        "Movie",
        &fixture_json::<serde_json::Value>("items_movies"),
    );
    server.json_value_for_query(
        "GET",
        "/Items",
        "includeItemTypes",
        "Series",
        &json!({
            "Items": [{ "Name": "Slow Show", "Id": "series-1", "Type": "Series" }],
            "TotalRecordCount": 1,
            "StartIndex": 0
        }),
    );
    server.json_value_for_query(
        "GET",
        "/Items",
        "includeItemTypes",
        "Episode",
        &json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }),
    );
    server
}

/// A shelf per kind that has favorites, each with its *See all*, and the kinds counted under
/// the title; a click on *See all* opens that kind's grid.
#[test]
fn a_shelf_per_kind_each_with_see_all() {
    let _config = ConfigDir::new("favorites-shelves");
    let server = server_with_favorites();
    let mut h = page(&server);
    h.wait_for_label("Films");

    assert!(
        h.has_label_contains("2 films"),
        "the counts; labels: {:?}",
        h.all_names()
    );
    assert!(h.has_label("Shows"));
    assert!(!h.has_label("Episodes"), "no shelf for what's not favorited");
    assert!(
        h.has_role_label("link", "See all favorite films"),
        "labels: {:?}",
        h.all_names()
    );
    assert!(h.has_role_label("link", "See all favorite shows"));
    assert!(!h.has_label("See all favorite episodes"));

    h.click_role_label("link", "See all favorite shows");
    h.step_until("the shows grid", |h| {
        h.top_title().is_some() && h.has_role_label("button", "Slow Show")
    });
}

/// With nothing marked the page says so.
#[test]
fn nothing_favorited_is_the_empty_state() {
    let _config = ConfigDir::new("favorites-empty");
    let server = FixtureServer::start();
    server.json_value(
        "GET",
        "/Items",
        &json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }),
    );
    let mut h = page(&server);
    h.wait_for_label_contains("Nothing here yet");
    assert!(!h.has_label("Films"));
}
