//! A person's page: a film of theirs washed down at the top with their portrait, their name and
//! when and where they were born, their biography, and what of theirs is in the library.
//!
//! The geometry tests of the old suite (the works heading at 396 points, a long name wrapping
//! beside the portrait) asserted egui layout coordinates; the Rune page's layout is its own,
//! so they are not ported — the page's words are.

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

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

fn person_page(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Person {
        id: PERSON.to_owned(),
        name: "Robert De Niro".to_owned(),
        from: None,
    });
    h.wait_for_label("Robert De Niro");
    h
}

/// The page reads "Robert De Niro", "Actor · Born 17 August 1943 in New York, USA", the
/// biography, and their films under *In your library · n*; Enter opens one of them.
#[test]
fn a_persons_page_has_their_born_line_biography_and_works() {
    let _config = ConfigDir::new("person-page");
    let server = server();
    let mut h = person_page(&server);

    assert!(
        h.has_label_contains("Born 17 August 1943 in New York, USA"),
        "the born line; labels: {:?}",
        h.all_names()
    );
    assert!(h.has_label_contains("One of the greatest actors"), "the biography");
    assert!(
        h.has_label("In your library · 2"),
        "the works heading; labels: {:?}",
        h.all_names()
    );
    let works = h.labels("button");
    assert!(works.iter().any(|name| name == "Test Movie (2024)"), "{works:?}");

    // The cursor walks the films, and Enter opens the one it lands on.
    h.tab(false);
    h.enter();
    h.step_until("a work's page", |h| {
        matches!(
            h.top_title().as_deref(),
            Some("Test Movie (2024)" | "Second Movie (2025)")
        )
    });
}
