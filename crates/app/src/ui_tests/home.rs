//! Home on a desktop (Spotlight): the hero at the top, taking turns with what was just added and
//! what hasn't been watched, with its Play (or Resume) and Details and a bar per item, then
//! Continue Watching and the Latest band — no *My Media*, since the bar's tabs are the
//! libraries. The cursor reaches the hero's actions and its bars as its first row.

use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT as _, Queryable};
use jellyfin::models::{BaseItemDto, QueryResult};

use crate::nav::{NavRequest, Route};
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, fixture_json, session};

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
    server
}

/// The fixtures' films: the second, *Test Movie (2024)*, has a backdrop and is the hero.
fn films() -> Vec<BaseItemDto> {
    let films: QueryResult<BaseItemDto> = fixture_json("items_movies");
    films.items
}

fn home(server: &FixtureServer) -> PageHarness {
    let mut ui = PageHarness::new(session(server), |cx| crate::views::open(Route::Home, cx));
    ui.step_until("Home's hero", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    ui
}

/// The hero shows an unwatched film with a backdrop, with Play and Details, rather than the
/// Continue Watching episode, which keeps its row; the page has no *My Media*.
#[test]
fn home_opens_on_the_hero_and_has_no_my_media() {
    let _config = ConfigDir::new("home-hero");
    let server = fixture_server();
    let ui = home(&server);
    assert!(ui.harness().query_by_label("My Media").is_none(), "no My Media");
    assert!(
        ui.harness().query_by_role_and_label(Role::Button, "Play").is_some(),
        "the hero's main action"
    );
    assert!(
        ui.harness().query_by_role_and_label(Role::Button, "Resume").is_none(),
        "not the episode under way"
    );
}

/// Details opens the hero's item.
#[test]
fn details_opens_the_heros_item() {
    let _config = ConfigDir::new("home-hero-details");
    let server = fixture_server();
    let mut ui = home(&server);
    ui.harness().get_by_role_and_label(Role::Button, "Details").click();
    for _ in 0..3 {
        ui.step();
    }
    assert_eq!(ui.state().nav, [NavRequest::Push(Route::for_item(&films()[1]))]);
}

/// At 150 % text the hero's words and its progress bar can grow past the hero's own flow: the
/// page goes on below them, so *Continue Watching*'s heading never runs into the bar.
#[test]
fn the_heros_progress_keeps_clear_of_continue_watching_at_a_large_text_size() {
    let _config = ConfigDir::new("home-hero-large-text");
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    // A title, a tagline and a synopsis long enough for the hero's two lines: at 150 % they take
    // more room than the hero's 394-point flow leaves.
    let mut resume: serde_json::Value = fixture_json("resume");
    resume["Items"][0]["Name"] = "A Long Episode Name For The Hero To Say".into();
    resume["Items"][0]["Taglines"] = serde_json::json!(["A tagline under the meta line."]);
    resume["Items"][0]["Overview"] = serde_json::json!(
        "A synopsis long enough to take the hero's two lines of text: it goes on and on, \
         past the first line and into the second, and there it ends."
    );
    resume["Items"][0]["BackdropImageTags"] = serde_json::json!(["backdrop"]);
    // A second item in the row, so *Continue Watching* has its heading under the hero.
    let mut second = resume["Items"][0].clone();
    second["Id"] = serde_json::json!("second-resume");
    second["Name"] = serde_json::json!("Another Episode");
    resume["Items"].as_array_mut().expect("items").push(second);
    resume["TotalRecordCount"] = serde_json::json!(2);
    server.json_value("GET", "/UserItems/Resume", &resume);
    server.json("GET", "/Shows/NextUp", "next_up");
    // The episode, part watched, is all `/Items` has: the hero shows it with its progress.
    let latest = serde_json::json!({ "Items": [resume["Items"][0].clone()], "TotalRecordCount": 1 });
    server.json_value("GET", "/Items", &latest);
    let mut ui = home(&server);
    let config = crate::config::Config {
        text_size: Some(150),
        ..crate::config::Config::default()
    };
    crate::theme::apply(&ui.harness().ctx, &config);
    for _ in 0..4 {
        ui.step();
    }
    let resume = ui.harness().get_by_role_and_label(Role::Button, "Resume").rect();
    let heading = ui
        .harness()
        .query_all_by_label("Continue Watching")
        .map(|node| node.rect())
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the Continue Watching heading");
    // The bar hangs under the actions, 14 points down and 4 tall.
    let bar = resume.bottom() + 14. + 4.;
    assert!(
        heading.top() >= bar,
        "the heading at {} is under the bar's {bar}",
        heading.top()
    );
}

/// The cursor starts on the hero's Play, and Enter plays it.
#[test]
fn enter_on_the_cursor_plays_the_heros_item() {
    let _config = ConfigDir::new("home-hero-cursor");
    let server = fixture_server();
    let hero = films()[1].id.clone();
    let mut ui = home(&server);
    ui.press(Key::Enter);
    assert!(ui.state().nav.is_empty(), "the first Enter only shows the cursor");
    ui.press(Key::Enter);
    // Playing negotiates with the server: the hero's item is the one it asked about.
    ui.step_until("the negotiation", |_| {
        server.requests("POST", &format!("/Items/{hero}/PlaybackInfo")) == 1
    });
}

/// Right from Play is Details, which Enter opens.
#[test]
fn the_cursor_walks_from_play_to_details() {
    let _config = ConfigDir::new("home-hero-right");
    let server = fixture_server();
    let mut ui = home(&server);
    ui.press(Key::Enter);
    ui.press(Key::ArrowRight);
    ui.press(Key::Enter);
    assert_eq!(ui.state().nav, [NavRequest::Push(Route::for_item(&films()[1]))]);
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
    let mut films: serde_json::Value = fixture_json("items_movies");
    films["Items"][0]["BackdropImageTags"] = serde_json::json!(["backdrop"]);
    server.json_value("GET", "/Items", &films);
    server
}

/// Whether the hero's bar for `name` is the shown one.
fn shown(ui: &PageHarness, name: &str) -> bool {
    ui.harness()
        .get_by_role_and_label(Role::Button, &format!("Show {name}"))
        .accesskit_node()
        .toggled()
        == Some(Toggled::True)
}

/// Clicking a bar shows its item, whose bar is then the selected one.
#[test]
fn a_bar_shows_its_item() {
    let _config = ConfigDir::new("home-hero-bar");
    let server = rotating_server();
    let mut ui = home(&server);
    assert!(
        shown(&ui, "Second Movie (2025)"),
        "the hero starts on what was just added"
    );
    ui.harness()
        .get_by_role_and_label(Role::Button, "Show Test Movie (2024)")
        .click();
    ui.step_until("the other film in the hero", |harness| {
        harness
            .get_by_role_and_label(Role::Button, "Show Test Movie (2024)")
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    });
    assert!(shown(&ui, "Test Movie (2024)"));
    assert!(!shown(&ui, "Second Movie (2025)"));
}

/// The cursor goes on from Details to the bars, and Enter on one shows its item, whose Details
/// then opens it.
#[test]
fn the_cursor_picks_an_item_by_its_bar() {
    let _config = ConfigDir::new("home-hero-bar-keys");
    let server = rotating_server();
    let mut ui = home(&server);
    ui.press(Key::Enter);
    // Play, Details, the first bar, the second.
    for _ in 0..3 {
        ui.press(Key::ArrowRight);
    }
    ui.press(Key::Enter);
    ui.step_until("the other film in the hero", |harness| {
        harness
            .get_by_role_and_label(Role::Button, "Show Test Movie (2024)")
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    });
    ui.harness().get_by_role_and_label(Role::Button, "Details").click();
    for _ in 0..3 {
        ui.step();
    }
    assert_eq!(ui.state().nav, [NavRequest::Push(Route::for_item(&films()[1]))]);
}

/// The items waiting for their turn have their pictures asked for while the first is shown, so a
/// turn doesn't show a blurhash while its backdrop loads.
#[test]
fn the_heros_next_pictures_load_ahead() {
    let _config = ConfigDir::new("home-hero-preload");
    let server = rotating_server();
    let mut ui = home(&server);
    assert!(shown(&ui, "Second Movie (2025)"));
    let next = films()[1].id.clone();
    ui.step_until("the next backdrop", |_| {
        server.requests("GET", &format!("/Items/{next}/Images/Backdrop")) > 0
    });
}

/// A home with a Continue Watching row long enough (eight Next Up episodes after the resume
/// one) that the page scrolls past it in a short window.
fn shelved_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    let mut next: serde_json::Value = fixture_json("resume");
    let first = next["Items"][0].clone();
    let episodes: Vec<serde_json::Value> = (0..8)
        .map(|index| {
            let mut episode = first.clone();
            episode["Id"] = serde_json::json!(format!("next-{index}"));
            episode["Name"] = serde_json::json!(format!("Another Episode {index}"));
            episode
        })
        .collect();
    next["Items"] = serde_json::json!(episodes);
    next["TotalRecordCount"] = serde_json::json!(8);
    server.json_value("GET", "/Shows/NextUp", &next);
    server.json("GET", "/Items", "items_movies");
    server
}

/// A shelf the keyboard comes back up to keeps the bar's room above it: the bar returns on any
/// scroll up, and would sit over the shelf, its title and its focus ring.
#[test]
fn a_shelf_revealed_from_below_keeps_clear_of_the_bar() {
    let _config = ConfigDir::new("home-shelf-room");
    let server = shelved_server();
    // A short window: the wheel takes the page past a shelf, so coming back up needs a scroll.
    let mut ui = PageHarness::sized(egui::vec2(1000., 500.), session(&server), |cx| {
        crate::views::open(Route::Home, cx)
    });
    ui.step_until("Home's hero", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    ui.press(Key::Enter);
    // Down to the Latest band, then wheel past it.
    for _ in 0..2 {
        ui.press(Key::ArrowDown);
    }
    ui.wheel(-400.);
    ui.wheel(-400.);
    ui.settle();
    // Up: Continue Watching, above the window, is revealed again, with the bar's room over it.
    ui.press(Key::ArrowUp);
    ui.settle();
    let title = ui.harness().get_by_label("Continue Watching").rect();
    assert!(
        title.top() >= crate::layout::SPOTLIGHT_BAR_H - 0.5,
        "the shelf at {:?} is under the bar",
        title.top()
    );
}

/// *Remove from Continue Watching* is on a card with a resume point: it clears the position (and
/// only that, so the item stays unwatched) and offers an undo that puts it back.
#[test]
fn remove_from_continue_watching_clears_the_position_and_can_be_undone() {
    use crate::services::AppEvent;
    use crate::toasts::ToastAction;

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
        .push(second);
    resume["TotalRecordCount"] = serde_json::json!(2);
    server.json_value_now("GET", "/UserItems/Resume", &resume);
    server.json_value(
        "POST",
        "/UserItems/7eb36de4ac7adf33cc892d940ad0f3f5/UserData",
        &serde_json::json!({}),
    );
    let mut ui = home(&server);
    ui.step_until("the resume row", |harness| {
        harness
            .query_by_role_and_label(Role::Button, "Test Show S02E02")
            .is_some()
    });
    ui.harness()
        .get_by_role_and_label(Role::Button, "Test Show S02E02")
        .click_secondary();
    for _ in 0..3 {
        ui.step();
    }
    ui.harness()
        .get_by_role_and_label(Role::MenuItem, "Remove from Continue Watching")
        .click();
    ui.step_until("the position cleared", |_| {
        server.requests("POST", &format!("/UserItems/{CARD}/UserData")) == 1
    });
    assert_eq!(
        server.bodies("POST", &format!("/UserItems/{CARD}/UserData")),
        [serde_json::json!({ "PlaybackPositionTicks": 0 })]
    );
    let mut undo = None;
    ui.step_until("the undo's toast", |harness| {
        undo = harness
            .state()
            .services
            .as_ref()
            .expect("the services")
            .events
            .iter()
            .find_map(|event| match event {
                AppEvent::Toast(toast) => toast.attached_action().cloned(),
                _ => None,
            });
        undo.is_some()
    });
    let Some(ToastAction::RestoreResume {
        item_id,
        name,
        position,
    }) = undo
    else {
        panic!("a toast with an undo");
    };
    ui.harness_mut()
        .state_mut()
        .services_mut()
        .restore_resume(item_id, name, position);
    ui.step_until("the position restored", |_| {
        server.requests("POST", &format!("/UserItems/{CARD}/UserData")) == 2
    });
    assert_eq!(
        server.bodies("POST", &format!("/UserItems/{CARD}/UserData"))[1],
        serde_json::json!({ "PlaybackPositionTicks": 391250000 })
    );
}
