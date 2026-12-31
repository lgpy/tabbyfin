//! The Search page's behaviour over a fixture server: its field, debounce, keys, kinds, recents
//! and failures.

use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::{Key, KeyEvent};
use serde_json::{Value, json};
use wiremock::Request;
use wiremock::ResponseTemplate;

use super::test_support::{Browsing, browsing, common, empty, ok, query};
use super::*;

fn item(id: &str, name: &str, kind: &str) -> Value {
    json!({ "Id": id, "Name": name, "Type": kind })
}

fn answer(request: &Request) -> ResponseTemplate {
    let path = request.url.path();
    if path == "/Items" {
        if query(request, "searchTerm").as_deref() == Some("dune") {
            let items = json!([
                item("m1", "Dune", "Movie"),
                item("s1", "Dune Show", "Series"),
                item("e1", "Dune Episode", "Episode"),
            ]);
            return ok(json!({ "Items": items, "TotalRecordCount": 3, "StartIndex": 0 }));
        }
        if query(request, "searchTerm").as_deref() == Some("solo") {
            let items = json!([item("solo-1", "Solo Show", "Series")]);
            return ok(json!({ "Items": items, "TotalRecordCount": 1, "StartIndex": 0 }));
        }
        if query(request, "searchTerm").is_some() {
            return ok(empty());
        }
        if query(request, "sortBy").as_deref() == Some("DateCreated") {
            return ok(json!({
                "Items": [item("l1", "Latest Film", "Movie")],
                "TotalRecordCount": 1,
                "StartIndex": 0,
            }));
        }
    }
    if path == "/Persons" {
        if query(request, "searchTerm").as_deref() == Some("dune") {
            return ok(json!({
                "Items": [item("p1", "Denis Villeneuve", "Person")],
                "TotalRecordCount": 1,
                "StartIndex": 0,
            }));
        }
        return ok(empty());
    }
    common(request).unwrap_or_else(|| ResponseTemplate::new(404))
}

async fn opened(name: &str) -> Browsing {
    let mut app = browsing(name, 500, false, answer).await;
    app.wait_for("shelf-movies");
    app.open_search();
    app.wait_for("search-field");
    app.settle();
    app
}

#[test]
fn the_kinds_count_what_they_hold() {
    let item = |kind| BaseItemDto {
        kind,
        ..Default::default()
    };
    let found = Found {
        items: vec![
            item(BaseItemKind::Movie),
            item(BaseItemKind::Series),
            item(BaseItemKind::Episode),
        ],
        people: vec![item(BaseItemKind::Person), item(BaseItemKind::Person)],
    };
    assert_eq!(Kind::All.count(&found), 5);
    assert_eq!(Kind::Titles.count(&found), 2);
    assert_eq!(Kind::Episodes.count(&found), 1);
    assert_eq!(Kind::People.count(&found), 2);
}

#[test]
fn a_row_fits_as_many_cards_as_the_width_holds() {
    assert_eq!(columns(0., 150., 16.), 1);
    assert_eq!(columns(2. * 150. + 16., 150., 16.), 2);
    assert_eq!(columns(2. * 150. + 15., 150., 16.), 1);
}

#[tokio::test]
async fn the_field_takes_the_keyboard_and_searches_once_after_the_pause() {
    let mut app = opened("search-debounce").await;
    assert_eq!(app.focused().as_deref(), Some("search-field"));
    app.wait_for("at-0-0");
    assert_eq!(app.rt.state.page::<SearchPage>().expect("the search").field.text, "");

    for ch in "dune".chars() {
        app.rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        app.rt.step_headless(0.05);
    }
    app.settle();
    app.wait_for("at-1-0");
    assert!(app.shows("search-group-titles"));
    assert_eq!(app.text("search-group-titles").as_deref(), Some("Films & shows"));
    let requests = app.requests().await;
    let searches: Vec<_> = requests
        .iter()
        .filter(|request| request.url.path() == "/Items")
        .filter(|request| query(request, "searchTerm").as_deref() == Some("dune"))
        .collect();
    assert_eq!(searches.len(), 1, "four quick keystrokes cost one request");
    assert_eq!(
        query(searches[0], "includeItemTypes").as_deref(),
        Some("Movie,Series,Episode")
    );
    let people: Vec<_> = requests
        .iter()
        .filter(|request| request.url.path() == "/Persons")
        .filter(|request| query(request, "searchTerm").as_deref() == Some("dune"))
        .collect();
    assert_eq!(people.len(), 1);
    assert_eq!(query(people[0], "limit").as_deref(), Some("24"));
}

#[tokio::test]
async fn down_enters_the_results_and_up_comes_back_to_the_field() {
    let mut app = opened("search-keys").await;
    app.type_text("dune");
    app.settle();
    app.wait_for("at-1-0");

    app.key(Key::Down);
    assert_eq!(app.focused().as_deref(), Some("at-1-0"), "first result");
    app.key(Key::Up);
    assert_eq!(app.focused().as_deref(), Some("at-0-0"), "the kinds");
    app.key(Key::Up);
    assert_eq!(app.focused().as_deref(), Some("search-field"), "back in the box");

    app.key(Key::Down);
    app.key(Key::Up);
    app.press("at-0-2");
    app.settle();
    assert!(app.shows("search-group-episodes"));
    assert!(!app.shows("search-group-titles"), "only the chosen kind");
    assert!(app.shows("at-1-0"));

    app.press("at-0-3");
    app.settle();
    assert!(app.shows("search-group-people"));
    assert_eq!(app.label("at-1-0").as_deref(), Some("Denis Villeneuve"));
}

#[tokio::test]
async fn enter_remembers_the_term_and_opening_a_result_remembers_it_too() {
    let mut app = opened("search-remember").await;
    app.type_text("dune");
    app.settle();
    app.wait_for("at-1-0");

    app.key(Key::Enter);
    assert_eq!(app.focused().as_deref(), Some("at-1-0"));
    Config::flush_stores();
    assert_eq!(Config::load().recent_searches.first().map(String::as_str), Some("dune"));

    // Opening a result also remembers the term.
    Config::update_store(|config| config.recent_searches.clear());
    Config::flush_stores();
    app.press("at-1-0");
    app.wait_for("hero-name");
    Config::flush_stores();
    assert_eq!(Config::load().recent_searches, ["dune"]);
    // Esc leaves the result page, back to the search page with the field focused.
    app.key(Key::Escape);
    app.settle();
    assert_eq!(app.focused().as_deref(), Some("search-field"));
    // Esc again leaves the search page.
    app.key(Key::Escape);
    app.wait_for("shelf-movies");
}

#[tokio::test]
async fn recent_searches_run_and_clear_and_the_term_is_remembered_on_open() {
    let mut app = browsing("search-recent", 500, false, answer).await;
    app.wait_for("shelf-movies");
    Config::update_store(|config| config.recent_searches = vec!["Arrival".into()]);
    Config::flush_stores();
    app.open_search();
    app.wait_for("search-field");
    app.settle();
    assert!(app.shows("at-0-0"), "Clear recent searches");
    assert_eq!(app.label("at-0-0").as_deref(), Some("Clear recent searches"));
    assert_eq!(app.label("at-0-1").as_deref(), Some("Arrival"));

    app.press("at-0-1");
    app.settle();
    assert_eq!(
        app.rt.state.page::<SearchPage>().expect("the search").field.text,
        "Arrival"
    );
    // Running a recent pill focuses the field with the caret at the end of the term.
    app.type_text("x");
    app.rt.step_headless(0.016);
    assert_eq!(
        app.rt.state.page::<SearchPage>().expect("the search").field.text,
        "Arrivalx"
    );
    app.wait_for("search-no-results");
    assert!(app.shows("search-field-clear"));
    app.press("search-field-clear");
    app.settle();
    assert_eq!(app.rt.state.page::<SearchPage>().expect("the search").field.text, "");
    assert!(!app.shows("search-field-clear"));

    // Down moves to Clear recent searches when the field is empty; Enter clears them.
    Config::update_store(|config| config.recent_searches = vec!["Dune".into()]);
    app.key(Key::Down);
    assert_eq!(app.focused().as_deref(), Some("at-0-0"), "Clear recent searches");
    app.key(Key::Enter);
    app.settle();
    Config::flush_stores();
    assert!(Config::load().recent_searches.is_empty());
    assert!(!app.shows("at-0-1"));
}

#[tokio::test]
async fn a_kind_with_no_results_is_disabled_and_a_new_answer_falls_back_to_all() {
    let mut app = opened("search-zero-kind").await;
    app.type_text("dune");
    app.settle();
    app.wait_for("at-1-0");
    app.press("at-0-3");
    app.settle();
    assert!(app.shows("search-group-people"));
    assert!(!app.shows("search-group-titles"));

    app.press("search-field-clear");
    app.settle();
    app.type_text("solo");
    app.settle();
    app.wait("the solo answer", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("Solo Show"))
    });
    assert_eq!(app.label("at-0-0").as_deref(), Some("All 1"));
    assert_eq!(app.label("at-0-3").as_deref(), Some("People 0"));
    assert_eq!(app.disabled("at-0-3"), Some(true));
    assert!(app.shows("search-group-titles"));
    assert!(!app.shows("search-group-people"));
    app.press("at-0-3");
    app.settle();
    assert!(!app.shows("search-group-people"), "an empty kind can't be chosen");
}

#[tokio::test]
async fn a_failed_search_says_why_and_retries() {
    let mut app = opened("search-retry").await;
    app.broken.store(true, std::sync::atomic::Ordering::Relaxed);
    app.type_text("dune");
    app.settle();
    app.wait_for("page-error");
    app.broken.store(false, std::sync::atomic::Ordering::Relaxed);
    app.press("page-retry");
    app.wait_for("at-1-0");
    assert!(!app.shows("page-error"));
}
