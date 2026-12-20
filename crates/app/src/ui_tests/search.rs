//! Spotlight's search page: its own field (focused as the page opens), the recent searches as
//! pills that run again, and, once there's a term, a pill per kind with its count that narrows what
//! the results show. The server is the mocked fixtures; people come from `/Persons`.

use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;

use crate::config::Config;
use crate::nav::Route;
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, fixture_json, session};

/// A server with two movies, a show's episode and a person to find.
fn search_server() -> FixtureServer {
    let server = FixtureServer::start();
    let mut items: serde_json::Value = fixture_json("items_movies");
    let episode = json!({
        "Name": "The Pilot", "Id": "episode-1", "Type": "Episode",
        "SeriesName": "Slow Show", "ParentIndexNumber": 1, "IndexNumber": 1
    });
    items["Items"].as_array_mut().expect("items").push(episode);
    items["TotalRecordCount"] = json!(3);
    server.json_value("GET", "/Items", &items);
    server.json_value(
        "GET",
        "/Persons",
        &json!({
            "Items": [{ "Name": "Pat Person", "Id": "person-1", "Type": "Person" }],
            "TotalRecordCount": 1,
            "StartIndex": 0
        }),
    );
    server
}

fn search_page(server: &FixtureServer) -> PageHarness {
    PageHarness::new(session(server), |cx| crate::views::open(Route::Search, cx))
}

/// Types `text` into whatever has the keyboard and draws a frame.
fn type_text(ui: &mut PageHarness, text: &str) {
    ui.harness_mut()
        .input_mut()
        .events
        .push(egui::Event::Text(text.to_owned()));
    ui.step();
}

/// Frames until the pills of kinds are up, each with its count.
fn wait_for_kinds(ui: &mut PageHarness) {
    ui.step_until("the kind pills", |harness| harness.query_by_label("All 4").is_some());
}

/// The page opens with the keyboard in its own field; typing there shows a pill per kind with its
/// count (All chosen), then the results.
#[test]
fn the_field_has_the_keyboard_and_typing_shows_the_kinds_with_their_counts() {
    let _config = ConfigDir::new("search-kinds");
    let server = search_server();
    let mut ui = search_page(&server);
    ui.step();
    assert_eq!(
        ui.harness().ctx.memory(|memory| memory.focused()),
        Some(crate::views::search::field_id()),
        "the field has the keyboard as the page opens"
    );

    type_text(&mut ui, "pat");
    wait_for_kinds(&mut ui);
    let harness = ui.harness();
    for (pill, chosen) in [
        ("All 4", true),
        ("Films & shows 2", false),
        ("Episodes 1", false),
        ("People 1", false),
    ] {
        let node = harness.get_by_label(pill);
        assert_eq!(node.accesskit_node().toggled() == Some(Toggled::True), chosen, "{pill}");
    }
    // The headings and a card of each kind.
    harness.get_by_label("Films & shows");
    harness.get_by_label("Episodes");
    harness.get_by_label("People");
    harness.get_by_role_and_label(Role::Button, "Pat Person");
    // Clear is inside the field while it has text.
    harness.get_by_role_and_label(Role::Button, "Clear search");
}

/// A kind pill narrows the results to its kind and takes the brand colour (selected).
#[test]
fn a_kind_pill_narrows_the_results() {
    let _config = ConfigDir::new("search-narrow");
    let server = search_server();
    let mut ui = search_page(&server);
    ui.step();
    type_text(&mut ui, "pat");
    wait_for_kinds(&mut ui);
    assert!(
        ui.harness()
            .query_by_role_and_label(Role::Button, "Pat Person")
            .is_some()
    );

    ui.harness().get_by_label("Episodes 1").click();
    ui.step_until("the episodes alone", |harness| {
        harness.query_by_role_and_label(Role::Button, "Pat Person").is_none()
    });
    let harness = ui.harness();
    assert_eq!(
        harness.get_by_label("Episodes 1").accesskit_node().toggled(),
        Some(Toggled::True),
        "the chosen pill"
    );
    assert_ne!(
        harness.get_by_label("All 4").accesskit_node().toggled(),
        Some(Toggled::True)
    );
    assert!(harness.query_by_label("People").is_none(), "no people heading");
    assert!(harness.query_by_label("Films & shows").is_none(), "no films heading");
    harness.get_by_label("Episodes");
}

/// With nothing typed the recent searches are pills; a click on one puts it in the field and runs
/// it again.
#[test]
fn a_recent_search_pill_runs_it_again() {
    let _config = ConfigDir::new("search-recent");
    let mut config = Config::load();
    config.remember_search("heat");
    config.remember_search("pat");
    config.save().expect("the config saves");
    let server = search_server();
    let mut ui = search_page(&server);
    ui.step();

    // Newest first.
    ui.harness().get_by_role_and_label(Role::Button, "heat");
    ui.harness().get_by_role_and_label(Role::Button, "pat").click();
    wait_for_kinds(&mut ui);
    assert!(
        ui.harness()
            .query_all_by_value("pat")
            .any(|node| node.accesskit_node().role() == Role::TextInput),
        "the field holds the term"
    );
    assert!(
        server
            .queries("GET", "/Items")
            .iter()
            .any(|query| query.contains("searchTerm=pat")),
        "the search ran: {:?}",
        server.queries("GET", "/Items")
    );
}

/// Enter in the field keeps the term among the recent searches, newest first and once.
#[test]
fn enter_remembers_the_search() {
    let _config = ConfigDir::new("search-remember");
    let server = search_server();
    let mut ui = search_page(&server);
    ui.step();
    type_text(&mut ui, "heat");
    ui.press(Key::Enter);
    // The page saves off the UI thread, so wait for the queued write before reading it back.
    Config::flush_stores();
    assert_eq!(Config::load().recent_searches, ["heat"]);

    // Another term goes first; the same one again, whatever its case, doesn't repeat.
    ui.step_until("the search", |harness| harness.query_by_label("All 4").is_some());
    ui.harness().get_by_label("Clear search").click();
    ui.step();
    type_text(&mut ui, "Pat");
    ui.press(Key::Enter);
    Config::flush_stores();
    assert_eq!(Config::load().recent_searches, ["Pat", "heat"]);
    let mut config = Config::load();
    config.remember_search("HEAT");
    assert_eq!(config.recent_searches, ["HEAT", "Pat"]);
}

/// Asked for (as Ctrl+F and the bar's Search button do), the page puts the keyboard back in its
/// field.
#[test]
fn the_field_is_asked_for() {
    let _config = ConfigDir::new("search-focus");
    let server = search_server();
    let mut ui = search_page(&server);
    ui.step();
    let field = crate::views::search::field_id();
    let focused = |ui: &PageHarness| ui.harness().ctx.memory(|memory| memory.focused());
    assert_eq!(focused(&ui), Some(field));

    let ctx = ui.harness().ctx.clone();
    ctx.memory_mut(|memory| memory.surrender_focus(field));
    ui.step();
    assert_ne!(focused(&ui), Some(field), "the field let go");

    let page = ui.harness_mut().state_mut().page.as_mut().expect("the page is open");
    assert!(page.focus_search_field(&ctx), "the page has a field");
    ui.step();
    assert_eq!(focused(&ui), Some(field), "asked again, it has the keyboard");
}

/// A kind with nothing in it is a dead pill, and a kind chosen before a new answer with none of
/// it goes back to *All*: the pane never goes blank under a chosen pill.
#[test]
fn a_kind_with_no_results_is_disabled_and_falls_back_to_all() {
    let _config = ConfigDir::new("search-zero-kind");
    let server = FixtureServer::start();
    // Asking for "solo" finds a show and no one. Mounted before the general answers: the first
    // matching mock is the one that answers.
    server.json_value_for_query(
        "GET",
        "/Items",
        "searchTerm",
        "solo",
        &json!({
            "Items": [{ "Name": "Solo Show", "Id": "solo-1", "Type": "Series" }],
            "TotalRecordCount": 1,
            "StartIndex": 0
        }),
    );
    server.json_value_for_query(
        "GET",
        "/Persons",
        "searchTerm",
        "solo",
        &json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }),
    );
    let mut items: serde_json::Value = fixture_json("items_movies");
    items["Items"].as_array_mut().expect("items").push(json!({
        "Name": "The Pilot", "Id": "episode-1", "Type": "Episode",
        "SeriesName": "Slow Show", "ParentIndexNumber": 1, "IndexNumber": 1
    }));
    items["TotalRecordCount"] = json!(3);
    server.json_value("GET", "/Items", &items);
    server.json_value(
        "GET",
        "/Persons",
        &json!({
            "Items": [{ "Name": "Pat Person", "Id": "person-1", "Type": "Person" }],
            "TotalRecordCount": 1,
            "StartIndex": 0
        }),
    );
    let mut ui = search_page(&server);
    ui.step();
    type_text(&mut ui, "pat");
    wait_for_kinds(&mut ui);
    ui.harness().get_by_label("People 1").click();
    ui.step();
    ui.step();
    assert_eq!(
        ui.harness().get_by_label("People 1").accesskit_node().toggled(),
        Some(Toggled::True)
    );

    // A new term with no people: the chosen pill has nothing to show, so *All* takes over.
    // *Clear search* empties the field and puts the keyboard back in it.
    ui.harness().get_by_label("Clear search").click();
    ui.step();
    ui.step();
    type_text(&mut ui, "solo");
    ui.step_until("the new answer", |harness| harness.query_by_label("All 1").is_some());
    assert_eq!(
        ui.harness().get_by_label("All 1").accesskit_node().toggled(),
        Some(Toggled::True),
        "the chosen kind fell back to All"
    );
    assert_ne!(
        ui.harness().get_by_label("People 0").accesskit_node().toggled(),
        Some(Toggled::True),
        "the empty kind isn't chosen"
    );
    assert!(
        ui.harness().get_by_label("People 0").accesskit_node().is_disabled(),
        "and can't be chosen"
    );
    assert!(
        ui.harness().query_all_by_label_contains("Solo Show").next().is_some(),
        "its results show"
    );
}

/// *Clear* over the recent searches is the keyboard's first stop there: Enter empties them.
#[test]
fn clear_recent_searches_is_a_cursor_stop() {
    let _config = ConfigDir::new("search-clear-recent-cursor");
    let mut config = Config::load();
    config.recent_searches = vec!["heat".to_owned(), "pat".to_owned()];
    config.save().expect("the test's config saves");
    let server = search_server();
    let mut ui = search_page(&server);
    ui.step_until("the recent searches", |harness| {
        harness.query_by_label("heat").is_some()
    });
    // The field has the keyboard as the page opens; let it go so the page's cursor takes Tab.
    let field = crate::views::search::field_id();
    let ctx = ui.harness().ctx.clone();
    ctx.memory_mut(|memory| memory.surrender_focus(field));
    ui.step();
    ui.press(Key::Tab);
    ui.press(Key::Enter);
    ui.step();
    // The clear saves off the UI thread, so wait for the queued write before reading it back.
    Config::flush_stores();
    assert!(Config::load().recent_searches.is_empty());
    assert!(ui.harness().query_by_label("heat").is_none());
}
