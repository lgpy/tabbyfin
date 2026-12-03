//! A person's page: a film of theirs washed down at the top with their portrait, their name and
//! when and where they were born, their biography, and what of theirs is in the library.

use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable};

use crate::nav::{NavRequest, Route};
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, fixture_json, session};

/// The person the fixtures give, and the films of theirs.
const PERSON: &str = "390da78b6dc3e04b14278f448a6be5ac";
/// A film the page was opened from that isn't among the person's works.
const FROM: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const FROM_ROUTE: &str = "/Items/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn server() -> FixtureServer {
    let server = FixtureServer::start();
    let person: serde_json::Value = serde_json::json!({
        "Id": PERSON,
        "Name": "Robert De Niro",
        "Type": "Person",
        "PremiereDate": "1943-08-17T00:00:00.0000000Z",
        "ProductionLocations": ["New York, USA"],
        "Overview": "One of the greatest actors of all time.",
        "ImageTags": { "Primary": "portrait" },
    });
    server.json_value("GET", "/Items/390da78b6dc3e04b14278f448a6be5ac", &person);
    let works: serde_json::Value = fixture_json("items_movies");
    server.json_value("GET", "/Items", &works);
    server
}

fn person_page(server: &FixtureServer) -> PageHarness {
    PageHarness::new(session(server), |cx| {
        crate::views::open(
            Route::Person {
                id: PERSON.to_owned(),
                name: "Robert De Niro".to_owned(),
                from: None,
            },
            cx,
        )
    })
}

/// The works' heading starts at 396 points, just above the top's 400, whether the page has a film
/// of theirs with a picture or not: without one the window's own gradient shows, and no flat fill
/// covers it.
#[test]
fn a_persons_works_start_at_396_over_the_gradient() {
    let _config = ConfigDir::new("person-works-flow");
    let server = server();
    let mut ui = person_page(&server);
    ui.step_until("the person's page", |harness| {
        harness.query_by_label("Robert De Niro").is_some()
    });
    for _ in 0..3 {
        ui.step();
    }
    let heading = ui.harness().get_by_label_contains("In your library").rect();
    // The person's name is painted 110 points under the top's own: that's where the page starts.
    let page_top = ui
        .harness()
        .get_by_role_and_label(Role::Label, "Robert De Niro")
        .rect()
        .top()
        - 110.;
    let at = heading.top() - page_top;
    assert!(
        (396. ..=410.).contains(&at),
        "the works start at 396, their heading in the title's row: {at}"
    );
}

/// The page reads "Robert De Niro", "Actor · Born 17 August 1943 in New York, USA", the
/// biography, and their films under *In your library · n*; Enter opens the first of them.
#[test]
fn a_persons_page_has_their_born_line_biography_and_works() {
    let _config = ConfigDir::new("person-page");
    let server = server();
    let mut ui = person_page(&server);
    ui.step_until("the person's page", |harness| {
        harness.query_by_label("Robert De Niro").is_some()
    });
    let harness = ui.harness();
    assert!(
        harness
            .query_by_label_contains("Born 17 August 1943 in New York, USA")
            .is_some(),
        "the born line"
    );
    assert!(
        harness.query_by_label_contains("One of the greatest actors").is_some(),
        "the biography"
    );
    let heading = harness
        .get_by_label_contains("In your library")
        .accesskit_node()
        .value();
    assert_eq!(heading.as_deref(), Some("In your library · 2"));
    let works: Vec<String> = harness
        .query_all_by_role(Role::Button)
        .filter_map(|node| node.accesskit_node().label())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    assert!(works.iter().any(|name| name == "Test Movie (2024)"), "{works:?}");

    // The cursor walks the films, and Enter opens the one it lands on.
    ui.press(egui::Key::Tab);
    ui.step();
    ui.press(egui::Key::Enter);
    assert!(matches!(
        ui.state().nav.first(),
        Some(NavRequest::Push(Route::Item { .. }))
    ));
}

/// A long name and born line on a person's page wrap inside the space beside the portrait.
#[test]
fn a_persons_long_name_stays_beside_the_portrait() {
    let _config = ConfigDir::new("person-long-name");
    let server = FixtureServer::start();
    let long = "Maximilian Alexander Constantine The Third Of His Name And Many Others";
    let person: serde_json::Value = serde_json::json!({
        "Id": PERSON,
        "Name": long,
        "Type": "Person",
        "PremiereDate": "1943-08-17T00:00:00.0000000Z",
        "ProductionLocations": ["A Town With A Surprisingly Long Name, Somewhere"],
    });
    server.json_value("GET", "/Items/390da78b6dc3e04b14278f448a6be5ac", &person);
    server.json_value("GET", "/Items", &fixture_json::<serde_json::Value>("items_movies"));
    let mut ui = PageHarness::sized(egui::vec2(620., 700.), session(&server), move |cx| {
        crate::views::open(
            Route::Person {
                id: PERSON.to_owned(),
                name: long.to_owned(),
                from: None,
            },
            cx,
        )
    });
    ui.step_until("the name", |harness| harness.query_by_label(long).is_some());
    let harness = ui.harness();
    let name = harness.get_by_label(long).rect();
    assert!(
        name.right() <= 620. - 40. + 0.5,
        "the name ends inside the margin: {}",
        name.right()
    );
    let facts = harness.get_by_label_contains("Born 17 August 1943").rect();
    assert!(
        facts.right() <= 620. - 40. + 0.5,
        "the born line ends inside the margin: {}",
        facts.right()
    );
}

/// A long biography is cut, and its *More* is the cursor's first stop: Enter opens it, and Tab
/// then reaches the films.
#[test]
fn a_cut_biographys_more_is_a_cursor_stop() {
    let _config = ConfigDir::new("person-more-cursor");
    let server = FixtureServer::start();
    let person: serde_json::Value = serde_json::json!({
        "Id": PERSON,
        "Name": "Robert De Niro",
        "Type": "Person",
        "Overview": "A long life in films. ".repeat(80),
    });
    server.json_value("GET", "/Items/390da78b6dc3e04b14278f448a6be5ac", &person);
    server.json_value("GET", "/Items", &fixture_json::<serde_json::Value>("items_movies"));
    let mut ui = person_page(&server);
    ui.step_until("the biography's More", |harness| {
        harness.query_by_label("More").is_some()
    });
    ui.press(egui::Key::Tab);
    ui.step();
    ui.press(egui::Key::Enter);
    assert!(
        ui.harness().query_by_label("Less").is_some(),
        "Enter on More opened the whole biography"
    );
    assert!(ui.state().nav.is_empty(), "and opened no page");
    ui.press(egui::Key::Tab);
    ui.step();
    ui.press(egui::Key::Enter);
    assert!(matches!(
        ui.state().nav.first(),
        Some(NavRequest::Push(Route::Item { .. }))
    ));
}

/// A phone's band doesn't hold the page up: the film the page was opened from is asked for on
/// its own, so the biography and works draw while that request is still out. The band itself
/// falls back to one of their works until it arrives.
#[test]
fn a_phones_band_does_not_hold_up_the_page() {
    let _config = ConfigDir::new("person-from-async");
    let server = FixtureServer::start();
    server.json_value(
        "GET",
        "/Items/390da78b6dc3e04b14278f448a6be5ac",
        &serde_json::json!({
            "Id": PERSON,
            "Name": "Robert De Niro",
            "Type": "Person",
            "Overview": "One of the greatest actors of all time.",
        }),
    );
    server.json_value("GET", "/Items", &fixture_json::<serde_json::Value>("items_movies"));
    // The film it was opened from isn't among the works: its own request takes seconds.
    server.json_value_after(
        "GET",
        FROM_ROUTE,
        &serde_json::json!({ "Id": FROM, "Name": "Opened From", "Type": "Movie" }),
        Duration::from_secs(3),
    );
    let mut ui = PageHarness::compact(egui::vec2(369., 760.), session(&server), move |cx| {
        crate::views::open(
            Route::Person {
                id: PERSON.to_owned(),
                name: "Robert De Niro".to_owned(),
                from: Some(FROM.to_owned()),
            },
            cx,
        )
    });
    let start = Instant::now();
    ui.step_until("the biography and works", |harness| {
        harness.query_by_label_contains("One of the greatest actors").is_some()
            && harness.query_by_label_contains("In your library").is_some()
    });
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "the page waited for the band's film: {:?}",
        start.elapsed()
    );
    assert_eq!(server.requests("GET", FROM_ROUTE), 1, "the band's film is asked for");
}

/// The desktop's layouts have no band, so they never ask for the film a person was opened from.
#[test]
fn a_desktop_person_does_not_ask_for_the_film_it_was_opened_from() {
    let _config = ConfigDir::new("person-from-desktop");
    let server = server();
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Person {
                id: PERSON.to_owned(),
                name: "Robert De Niro".to_owned(),
                from: Some(FROM.to_owned()),
            },
            cx,
        )
    });
    ui.step_until("the person's page", |harness| {
        harness.query_by_label("Robert De Niro").is_some()
    });
    for _ in 0..3 {
        ui.step();
    }
    assert_eq!(
        server.requests("GET", FROM_ROUTE),
        0,
        "no band on the desktop, so no request for its film"
    );
}
