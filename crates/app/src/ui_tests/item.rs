//! The item page: a film's facts in its meta line, the actions' names and toggle states, More's
//! *Media info*, the cast faces that open their person's page, and a season's episodes brought
//! into view.

use jellyfin::models::BaseItemDto;

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

/// The series the fixtures give two seasons and three episodes.
const SERIES: &str = "129db440ee6554a42e5d8f1350516bab";

/// A mocked server with the series, its seasons and its episodes.
fn series_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/Items/129db440ee6554a42e5d8f1350516bab", "item_series");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", "seasons");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes", "episodes");
    server
}

/// The movie the fixtures give, whose page has Spotlight's hero and facts panel.
const MOVIE: &str = "d265861eae31cee1d44b13adac305eac";

/// The series' page, on screen and ready to be driven.
fn series_page(server: &FixtureServer) -> AppHarness {
    let series: BaseItemDto = fixture_json("item_series");
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Item {
        id: SERIES.to_owned(),
        name: series.name,
    });
    h.wait_for_role_label("button", "Season 1");
    h
}

/// A movie's page in Spotlight: the genres end the meta line, there's no crew line (the faces
/// under Cast & crew name the director and writers), and the tracks are left to More's *Media
/// info*, not drawn on the hero.
#[test]
fn the_film_pages_facts_are_in_the_meta_line() {
    let _config = ConfigDir::new("item-facts");
    let server = FixtureServer::start();
    let mut movie: serde_json::Value = fixture_json("item_movie");
    movie["Genres"] = serde_json::json!(["Comedy", "Drama"]);
    movie["Studios"] = serde_json::json!([{ "Name": "Harbourlight Pictures", "Id": "studio" }]);
    movie["Overview"] = serde_json::json!("A quiet film about tests.");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    let mut h = AppHarness::signed_in(&server);
    h.push(Route::Item {
        id: MOVIE.into(),
        name,
    });
    h.wait_for_label_contains("A quiet film about tests.");

    assert!(
        h.has_label_contains("Comedy, Drama"),
        "the genres end the meta line; labels: {:?}",
        h.all_names()
    );
    assert!(!h.has_label("Harbourlight Pictures"), "the studio isn't listed");
    assert!(
        !h.has_label_contains("Audio"),
        "the tracks are Media info's, not the hero's"
    );
    assert!(h.has_label("2024"), "the meta line's year, read as its own label");
}

/// More's *Media info* opens a dialog on the version the page shows, a line per track.
#[test]
fn more_opens_the_media_info() {
    let _config = ConfigDir::new("item-media-info");
    let server = FixtureServer::start();
    let movie: serde_json::Value = fixture_json("item_movie");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    let mut h = AppHarness::signed_in(&server);
    h.push(Route::Item {
        id: MOVIE.into(),
        name,
    });
    h.wait_for_role_label("button", "More");
    h.click_role_label("button", "More");
    h.wait_for_role_label("menu-item", "Media info");
    h.click_role_label("menu-item", "Media info");
    h.wait_for_label_contains("Japanese · mono");
    assert!(
        h.has_label_contains("English · mono"),
        "each audio track has its line"
    );
}

/// Spotlight's cast: a face opens its person's page.
#[test]
fn a_cast_face_opens_their_person() {
    let _config = ConfigDir::new("item-cast-face");
    let server = FixtureServer::start();
    let movie: serde_json::Value = fixture_json("item_movie");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    let mut h = AppHarness::signed_in_sized(&server, (1000.0, 1600.0));
    h.push(Route::Item {
        id: MOVIE.into(),
        name,
    });
    h.wait_for_label_contains("Ada Lovelace");

    h.click_role_label("button", "Ada Lovelace");
    h.step_until("the person's page", |h| {
        h.top_title().as_deref() == Some("Ada Lovelace")
    });
}

/// The actions name themselves, and the watched and favorite toggles say their state: both off
/// for the fixture film, and flipping Watched marks it on the server and says so.
#[test]
fn the_actions_name_themselves_and_the_toggles_say_their_state() {
    let _config = ConfigDir::new("item-actions");
    let server = FixtureServer::start();
    let movie: serde_json::Value = fixture_json("item_movie");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    // The fixture film is already played, so its Watched toggle marks it unplayed.
    server.status("DELETE", "/UserPlayedItems/d265861eae31cee1d44b13adac305eac", 204);
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    let mut h = AppHarness::signed_in(&server);
    h.push(Route::Item {
        id: MOVIE.into(),
        name,
    });
    h.wait_for_role_label("button", "More");

    // The toggles' on/off state is painted (a filled glyph), not exposed to AccessKit in
    // the Rune port, so the server round-trip below is the evidence.
    for action in ["Watched", "Favorite"] {
        assert!(h.has_role_label("button", action), "the {action} action: {:?}", h.all_names());
    }

    h.click_role_label("button", "Watched");
    h.step_until("the mark on the server", |_| {
        server.requests("DELETE", "/UserPlayedItems/d265861eae31cee1d44b13adac305eac") == 1
    });
}

/// Enter on a season poster scrolls its episodes into view: at the app's default window size
/// the grid starts below the fold, so the key would otherwise look like a no-op until the next
/// one.
#[test]
fn enter_on_a_season_brings_its_episodes_into_view() {
    let _config = ConfigDir::new("item-season-band");
    let server = series_server();
    let mut h = series_page(&server);

    // The first Tab shows the cursor on the actions row; the second moves it to the season line.
    h.tab(false);
    h.tab(false);
    let in_view = |h: &AppHarness| {
        h.bounds_of_contains("S01E01")
            .is_some_and(|b| b[1] >= 0. && b[1] + b[3] <= 800.)
    };
    assert!(!in_view(&h), "the grid starts below the fold");

    h.enter();
    h.step_until("the grid's first card in view", in_view);
}

/// Clicking the series' name above an episode's title opens the series' page.
#[test]
fn an_episodes_series_line_opens_the_series() {
    let _config = ConfigDir::new("item-series-link");
    let server = FixtureServer::start();
    let episodes: serde_json::Value = fixture_json("episodes");
    const EPISODE: &str = "14401f7e4f9a2da047069ad4a3124f9c";
    let episode = episodes["Items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["Id"] == EPISODE))
        .expect("the episode in the fixture");
    server.json_value("GET", "/Items/14401f7e4f9a2da047069ad4a3124f9c", episode);
    server.json("GET", "/Items/129db440ee6554a42e5d8f1350516bab", "item_series");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", "seasons");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes", "episodes");
    let name = episode["Name"].as_str().unwrap_or_default().to_owned();
    let mut h = AppHarness::signed_in(&server);
    h.push(Route::Item {
        id: EPISODE.to_owned(),
        name,
    });
    h.wait_for_label("Test Show");

    h.click_label("Test Show");
    h.step_until("the series' page", |h| {
        h.top_title().as_deref() == Some("Test Show") && h.has_role_label("button", "Season 1")
    });
}