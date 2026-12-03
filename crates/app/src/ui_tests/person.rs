//! A person's page: a film of theirs washed down at the top with their portrait, their name and
//! when and where they were born, their biography, and what of theirs is in the library.

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable};

use crate::nav::{NavRequest, Route};
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, fixture_json, session};

/// The person the fixtures give, and the films of theirs.
const PERSON: &str = "390da78b6dc3e04b14278f448a6be5ac";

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
