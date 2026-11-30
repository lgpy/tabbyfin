//! Spotlight's Favorites: the count of each kind under the title, a shelf per kind with *See all*,
//! which opens that kind's favorites as a grid, and the empty state.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use jellyfin::models::BaseItemKind;
use serde_json::json;

use crate::nav::{NavRequest, Route};
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, fixture_json, session};

fn page(server: &FixtureServer) -> PageHarness {
    PageHarness::new(session(server), |cx| crate::views::open(Route::Favorites, cx))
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

/// A shelf per kind that has favorites, each with its *See all*, and the kinds counted under the
/// title; a click on *See all* opens that kind's grid.
#[test]
fn a_shelf_per_kind_each_with_see_all() {
    let _config = ConfigDir::new("favorites-shelves");
    let server = server_with_favorites();
    let mut ui = page(&server);
    ui.step_until("the shelves", |harness| harness.query_by_label("Films").is_some());
    let harness = ui.harness();

    harness.get_by_label("2 films · 1 show");
    harness.get_by_label("Films");
    harness.get_by_label("Shows");
    assert!(
        harness.query_by_label("Episodes").is_none(),
        "no shelf for what's not favorited"
    );
    harness.get_by_role_and_label(Role::Link, "See all favorite films");
    harness.get_by_role_and_label(Role::Link, "See all favorite shows");
    assert!(harness.query_by_label("See all favorite episodes").is_none());

    ui.harness().get_by_label("See all favorite shows").click();
    ui.step();
    assert_eq!(
        ui.state().nav,
        [NavRequest::Push(Route::FavoritesOf(BaseItemKind::Series))]
    );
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
    let mut ui = page(&server);
    ui.step_until("the empty state", |harness| {
        harness.query_by_label_contains("Nothing here yet").is_some()
    });
    assert!(ui.harness().query_by_label("Films").is_none());
}

/// The keyboard's first stop on each shelf is its *See all*: Enter opens that kind's grid.
#[test]
fn see_all_is_a_cursor_stop() {
    let _config = ConfigDir::new("favorites-see-all-cursor");
    let server = server_with_favorites();
    let mut ui = page(&server);
    ui.step_until("the shelves", |harness| harness.query_by_label("Films").is_some());
    ui.press(egui::Key::Tab);
    ui.press(egui::Key::Enter);
    assert_eq!(
        ui.state().nav,
        [NavRequest::Push(Route::FavoritesOf(BaseItemKind::Movie))]
    );
}

/// *See all* is the library's grid over one kind's favorites: it asks the server for the favorites
/// of that kind alone and is titled by it.
#[test]
fn see_all_is_a_grid_of_that_kinds_favorites() {
    let _config = ConfigDir::new("favorites-grid");
    let server = FixtureServer::start();
    server.json("GET", "/Items", "items_movies");
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::FavoritesOf(BaseItemKind::Movie), cx)
    });
    ui.step_until("the grid", |harness| harness.query_by_label("2 items").is_some());
    ui.harness().get_by_label("Films");
    let query = server.queries("GET", "/Items").join("\n");
    assert!(query.contains("filters=IsFavorite"), "{query}");
    assert!(query.contains("includeItemTypes=Movie"), "{query}");
    // No genre, year or resolution filters for a favorites grid.
    assert!(ui.harness().query_by_label("Genres and tags").is_none());
}
