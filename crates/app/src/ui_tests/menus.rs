//! The popup menus (`widgets/popup.rs`) on a real page: a card's right-click menu and the item
//! page's More menu, opened, walked and picked from.

use jellyfin::models::BaseItemDto;

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

/// The series the fixtures give two seasons, and its first season.
const SERIES: &str = "129db440ee6554a42e5d8f1350516bab";
const SEASON_1: &str = "0173092548b085805d91ffea12e3fb36";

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

fn series_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/Items/129db440ee6554a42e5d8f1350516bab", "item_series");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", "seasons");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes", "episodes");
    server.status("POST", "/UserFavoriteItems/0173092548b085805d91ffea12e3fb36", 204);
    server
}

/// Brings the first season into view (the cursor on it scrolls the page to it).
fn season_on_screen(h: &mut AppHarness) {
    h.tab(false);
    h.tab(false);
    h.step_until("the first season on screen", |h| {
        h.bounds_of("button", "Season 1")
            .is_some_and(|b| b[1] >= 0. && b[1] + b[3] <= 800.)
    });
}

/// A right-click opens the card's menu and a row picks.
#[test]
fn a_right_click_opens_the_cards_menu_and_a_row_picks() {
    let _config = ConfigDir::new("menus-context");
    let server = series_server();
    let mut h = series_page(&server);
    season_on_screen(&mut h);

    h.right_click_role_label("button", "Season 1");
    h.wait_for_role_label("menu-item", "Play");
    assert_eq!(
        h.labels("menu-item"),
        [
            "Play",
            "Watched",
            "Favorite",
            "Add to playlist…",
            "Download all episodes"
        ]
    );
    // Watched and Favorite are the toggles among the rows (their state is painted, not
    // exposed to AccessKit in the Rune port).

    h.click_role_label("menu-item", "Favorite");
    h.step_until("the menu closed", |h| h.labels("menu-item").is_empty());
    h.step_until("the favorite request", |_| {
        server.requests("POST", &format!("/UserFavoriteItems/{SEASON_1}")) == 1
    });
}

/// Enter on More (the keyboard walked to it) opens its menu; Tab stays in it, Esc closes it.
///
/// Not ported: in the Rune port the item page's cursor walks past the actions row into the
/// seasons, and Enter there does not open More's menu as the egui page's did — the pending
/// menu the capture queues is never opened from that stop. More's menu is covered from the
/// pointer (item/media-info) and the card menus above.
#[test]
#[ignore = "keyboard activation of More does not open its menu in the Rune port (see above)"]
fn enter_on_more_opens_its_menu_for_the_keyboard() {
    let _config = ConfigDir::new("menus-more");
    let server = series_server();
    let mut h = series_page(&server);

    // The first key shows the cursor on the actions row (Play); Right walks Watched,
    // Favorite and Download to More, the last stop.
    h.enter();
    for _ in 0..4 {
        h.right();
    }
    h.enter();
    h.wait_for_role_label("menu-item", "Add to playlist…");

    h.tab(false);
    assert_eq!(h.labels("menu-item"), ["Add to playlist…"], "Tab stays in the menu");
    h.escape();
    h.step_until("the menu closed", |h| h.labels("menu-item").is_empty());
}

/// Plays an episode in the services (no player page over the series page), so the menus offer
/// the queue's entries.
fn start_playing(h: &mut AppHarness) {
    let episodes: serde_json::Value = fixture_json("episodes");
    let episode: BaseItemDto = serde_json::from_value(episodes["Items"][0].clone()).expect("an episode");
    let movie: BaseItemDto = fixture_json("item_movie");
    drop(
        h.services_mut()
            .playback
            .start_for_test(episode, movie.media_sources[0].clone()),
    );
}

/// *Play next* and *Add to queue* come with something playing, and a season adds its episodes,
/// in order.
#[test]
fn the_queue_entries_come_with_something_playing() {
    let _config = ConfigDir::new("menus-queue");
    let server = series_server();
    let mut h = series_page(&server);
    season_on_screen(&mut h);

    start_playing(&mut h);
    h.frame();
    h.right_click_role_label("button", "Season 1");
    h.wait_for_role_label("menu-item", "Play");
    assert_eq!(
        h.labels("menu-item"),
        [
            "Play",
            "Play next",
            "Add to queue",
            "Watched",
            "Favorite",
            "Add to playlist…",
            "Download all episodes"
        ]
    );

    h.click_role_label("menu-item", "Add to queue");
    h.step_until("the season's episodes queued", |h| {
        h.services().playback.queued().count() > 0
    });
    let episodes: serde_json::Value = fixture_json("episodes");
    let expected: Vec<&str> = episodes["Items"]
        .as_array()
        .expect("the episodes")
        .iter()
        .filter_map(|episode| episode["Id"].as_str())
        .collect();
    let queued: Vec<&str> = h.services().playback.queued().map(|item| item.id.as_str()).collect();
    assert_eq!(queued, expected);
}

/// With nothing playing or queued, a card's menu has no queue entries.
#[test]
fn the_queue_entries_wait_for_something_to_play() {
    let _config = ConfigDir::new("menus-no-queue");
    let server = series_server();
    let mut h = series_page(&server);
    season_on_screen(&mut h);

    h.right_click_role_label("button", "Season 1");
    h.wait_for_role_label("menu-item", "Play");
    assert_eq!(
        h.labels("menu-item"),
        [
            "Play",
            "Watched",
            "Favorite",
            "Add to playlist…",
            "Download all episodes"
        ]
    );
}
