//! The page states (`widgets/state.rs`) on real pages: a failed load is a danger notice with a
//! *Retry* that loads again, on a library and on search, and an empty search is the empty
//! state.

use jellyfin::models::CollectionType;

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer};

fn library_harness(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Library {
        id: "ui-test-movies".into(),
        name: "Movies".into(),
        collection_type: Some(CollectionType::Movies),
        newest_first: false,
    });
    h
}

/// A search page that has searched for "dune".
fn search_harness(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Search);
    {
        let (page, services, _nav) = h.state_mut().top_page_mut().expect("the search page");
        page.set_search_term("dune", services);
    }
    h.frames(2);
    h
}

/// Frames until a failed load's *Retry* is up.
fn wait_for_retry(h: &mut AppHarness) {
    h.wait_for_label("Retry");
}

/// Clicks *Retry* and waits for the page to ask the server again.
fn retry(h: &mut AppHarness, server: &FixtureServer) {
    let before = server.sorts_requested().len();
    h.click_role_label("button", "Retry");
    h.step_until("the page to load again", |_| server.sorts_requested().len() > before);
}

/// A library the server can't list shows the error as a danger notice, and *Retry* asks for
/// the items again.
#[test]
fn a_failed_library_shows_a_notice_and_retries() {
    let _config = ConfigDir::new("a_failed_library_shows_a_notice_and_retries");
    let server = FixtureServer::start();
    server.status("GET", "/Items", 500);
    server.json("GET", "/Items/Filters", "item_filters");
    let mut h = library_harness(&server);
    wait_for_retry(&mut h);
    assert!(h.has_label("Error"), "no danger notice; labels: {:?}", h.all_names());
    retry(&mut h, &server);
}

/// A failed search has *Retry*, which runs the search again.
#[test]
fn a_failed_search_can_be_retried() {
    let _config = ConfigDir::new("a_failed_search_can_be_retried");
    let server = FixtureServer::start();
    server.status("GET", "/Items", 500);
    let mut h = search_harness(&server);
    wait_for_retry(&mut h);
    assert!(h.has_label("Error"), "no danger notice; labels: {:?}", h.all_names());
    retry(&mut h, &server);
}

/// A search that finds nothing is the empty state, with no Retry.
#[test]
fn an_empty_search_is_the_empty_state() {
    let _config = ConfigDir::new("an_empty_search_is_the_empty_state");
    let server = FixtureServer::start();
    server.json_value(
        "GET",
        "/Items",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }),
    );
    let mut h = search_harness(&server);
    h.wait_for_label("No results.");
    assert!(!h.has_label("Retry"));
    assert!(!h.has_label("Error"));
}
