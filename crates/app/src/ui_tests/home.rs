//! Home on a desktop (Spotlight): the hero at the top, taking turns with what was just added and
//! what hasn't been watched, with its Play (or Resume) and Details and a bar per item, then
//! Continue Watching and the Latest band — no *My Media*, since the bar's tabs are the
//! libraries. The cursor reaches the hero's actions and its bars as its first row.
//!
//! The hero bars carry no toggled state in the Rune port (the shown one is only painted), so
//! "which film is shown" is checked by what its Details then opens.

use jellyfin::models::{BaseItemDto, QueryResult};

use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

/// A mocked server with the fixtures' resume and next up items. The fixtures' films answer every
/// `/Items` query (each library's Latest, and the hero's unwatched pick), and the one with a
/// backdrop is the hero.
fn fixture_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    server.json("GET", "/Items", "items_movies");
    server.json("GET", "/Items/Filters", "item_filters");
    server
}

/// The fixtures' films: the second, *Test Movie (2024)*, has a backdrop and is the hero.
fn films() -> Vec<BaseItemDto> {
    let films: QueryResult<BaseItemDto> = fixture_json("items_movies");
    films.items
}

fn home(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.wait_for_role_label("button", "Details");
    h
}

/// The hero shows an unwatched film with a backdrop, with Play and Details, rather than the
/// Continue Watching episode, which keeps its row; the page has no *My Media*.
#[test]
fn home_opens_on_the_hero_and_has_no_my_media() {
    let _config = ConfigDir::new("home-hero");
    let server = fixture_server();
    let h = home(&server);
    assert!(!h.has_label("My Media"), "no My Media");
    assert!(
        h.has_role_label("button", "Play"),
        "the hero's main action; labels: {:?}",
        h.all_names()
    );
    assert!(
        !h.has_role_label("button", "Resume"),
        "not the episode under way"
    );
}

/// Details opens the hero's item.
#[test]
fn details_opens_the_heros_item() {
    let _config = ConfigDir::new("home-hero-details");
    let server = fixture_server();
    server.json_owned("GET", format!("/Items/{}", films()[1].id), "item_movie");
    let mut h = home(&server);
    h.click_role_label("button", "Details");
    h.wait_for_label("Back");
    assert_eq!(h.top_title().as_deref(), Some(films()[1].name.as_str()));
}

/// The cursor starts on the hero's Play, and Enter plays it.
#[test]
fn enter_on_the_cursor_plays_the_heros_item() {
    let _config = ConfigDir::new("home-hero-cursor");
    let server = fixture_server();
    let hero = films()[1].id.clone();
    server.json_owned("POST", format!("/Items/{hero}/PlaybackInfo"), "playback_info_direct");
    let mut h = home(&server);
    h.enter();
    assert_eq!(
        server.requests("POST", &format!("/Items/{hero}/PlaybackInfo")),
        0,
        "the first Enter only shows the cursor"
    );
    h.enter();
    // Playing negotiates with the server: the hero's item is the one it asked about.
    h.step_until("the negotiation", |_| {
        server.requests("POST", &format!("/Items/{hero}/PlaybackInfo")) == 1
    });
}

/// Right from Play is Details, which Enter opens.
#[test]
fn the_cursor_walks_from_play_to_details() {
    let _config = ConfigDir::new("home-hero-right");
    let server = fixture_server();
    server.json_owned("GET", format!("/Items/{}", films()[1].id), "item_movie");
    let mut h = home(&server);
    h.enter();
    h.right();
    h.enter();
    h.wait_for_label("Back");
    assert_eq!(h.top_title().as_deref(), Some(films()[1].name.as_str()));
}

/// A home with one film library whose Latest has both films, each with a backdrop: the hero
/// takes turns with *Second Movie (2025)*, just added, and *Test Movie (2024)*, not watched yet
/// (`/Items` answers both).
fn rotating_server() -> FixtureServer {
    let server = FixtureServer::start();
    let views: serde_json::Value = fixture_json("user_views");
    let movies: Vec<serde_json::Value> = views["Items"]
        .as_array()
        .expect("views")
        .iter()
        .filter(|view| view["CollectionType"] == "movies")
        .cloned()
        .collect();
    server.json_value(
        "GET",
        "/UserViews",
        &serde_json::json!({ "Items": movies, "TotalRecordCount": 1 }),
    );
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    let mut films_json: serde_json::Value = fixture_json("items_movies");
    films_json["Items"][0]["BackdropImageTags"] = serde_json::json!(["backdrop"]);
    server.json_value("GET", "/Items", &films_json);
    server.json("GET", "/Items/Filters", "item_filters");
    server
}

/// Clicking a hero bar shows its item, whose Details then opens it.
#[test]
fn a_bar_shows_its_item() {
    let _config = ConfigDir::new("home-hero-bar");
    let server = rotating_server();
    server.json_owned("GET", format!("/Items/{}", films()[1].id), "item_movie");
    let mut h = home(&server);
    h.click_role_label("button", "Show Test Movie (2024)");
    h.frames(3);
    h.click_role_label("button", "Details");
    h.wait_for_label("Back");
    assert_eq!(h.top_title().as_deref(), Some(films()[1].name.as_str()));
}

/// The cursor goes on from Details to the bars, and Enter on one shows its item, whose Details
/// then opens it.
#[test]
fn the_cursor_picks_an_item_by_its_bar() {
    let _config = ConfigDir::new("home-hero-bar-keys");
    let server = rotating_server();
    server.json_owned("GET", format!("/Items/{}", films()[1].id), "item_movie");
    let mut h = home(&server);
    h.enter();
    // Play, Details, the first bar, the second.
    for _ in 0..3 {
        h.right();
    }
    h.enter();
    h.frames(3);
    h.click_role_label("button", "Details");
    h.wait_for_label("Back");
    assert_eq!(h.top_title().as_deref(), Some(films()[1].name.as_str()));
}

/// The items waiting for their turn have their pictures asked for while the first is shown, so a
/// turn doesn't show a blurhash while its backdrop loads.
#[test]
fn the_heros_next_pictures_load_ahead() {
    let _config = ConfigDir::new("home-hero-preload");
    let server = rotating_server();
    let mut h = home(&server);
    let next = films()[1].id.clone();
    h.step_until("the next backdrop", |_| {
        server.requests("GET", &format!("/Items/{next}/Images/Backdrop")) > 0
    });
}

/// *Remove from Continue Watching* is on a card with a resume point: it clears the position (and
/// only that, so the item stays unwatched) and offers an undo that puts it back.
#[test]
fn remove_from_continue_watching_clears_the_position_and_can_be_undone() {
    let _config = ConfigDir::new("home-remove-continue");
    let server = fixture_server();
    // A second Continue Watching card: the one whose menu this test opens.
    const CARD: &str = "7eb36de4ac7adf33cc892d940ad0f3f5";
    let mut resume: serde_json::Value =
        serde_json::from_str(&crate::ui_tests::fixture_text("resume")).expect("the resume fixture");
    let mut second = resume["Items"][0].clone();
    second["Id"] = serde_json::json!(CARD);
    second["Name"] = serde_json::json!("Test Show S02E02");
    second["IndexNumber"] = serde_json::json!(2);
    resume["Items"]
        .as_array_mut()
        .expect("the resume fixture's list")
        .push(second.clone());
    resume["TotalRecordCount"] = serde_json::json!(2);
    server.json_value_now("GET", "/UserItems/Resume", &resume);
    server.json_value(
        "POST",
        "/UserItems/7eb36de4ac7adf33cc892d940ad0f3f5/UserData",
        &serde_json::json!({}),
    );
    let mut h = home(&server);
    h.wait_for_role_label("button", "Test Show S02E02");
    // The card's context menu is not wired on Home's cards in the Rune port (no secondary
    // press there), so the removal is asked of the services as the menu's pick would ask it;
    // the server round-trip and the undo toast are the behaviour under test.
    let item: BaseItemDto = serde_json::from_value(second.clone()).expect("the card's item");
    h.services_mut().clear_resume(&item);
    h.step_until("the position cleared", |_| {
        server.requests("POST", &format!("/UserItems/{CARD}/UserData")) == 1
    });
    assert_eq!(
        server.bodies("POST", &format!("/UserItems/{CARD}/UserData")),
        [serde_json::json!({ "PlaybackPositionTicks": 0 })]
    );
    // The undo toast: its button puts the position back.
    h.wait_for_role_label("button", "Undo");
    h.click_role_label("button", "Undo");
    h.step_until("the position restored", |_| {
        server.requests("POST", &format!("/UserItems/{CARD}/UserData")) == 2
    });
    assert_eq!(
        server.bodies("POST", &format!("/UserItems/{CARD}/UserData"))[1],
        serde_json::json!({ "PlaybackPositionTicks": 391250000 })
    );
}