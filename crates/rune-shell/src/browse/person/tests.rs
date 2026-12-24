//! The Person page over a fixture server: its hero words, biography More, paged works shelf,
//! part failures with Retry and a whole failure with Retry.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use jellyfin::models::{BaseItemDto, BaseItemKind};
use serde_json::{Value, json};
use wiremock::Request;
use wiremock::ResponseTemplate;

use super::super::search::test_support::{Browsing, browsing, common, ok, query};
use super::*;
use crate::screens::State;

const LONG_BIO: &str = "Ada was a mathematician and a writer, chiefly known for her work on Charles Babbage's proposed mechanical general-purpose computer, the Analytical Engine. She was the first to recognise that the machine had applications beyond pure calculation, and she published the first algorithm intended to be carried out by such a machine. She spent much of her life in London and wrote extensively about the engine's possible uses, describing how it might compose elaborate pieces of music and produce graphics. Her notes are still read by historians of computing today.";

fn work(id: &str, backdrop: bool) -> Value {
    let mut value = json!({ "Id": id, "Name": id, "Type": "Movie" });
    if backdrop {
        value["BackdropImageTags"] = json!([format!("{id}-tag")]);
    }
    value
}

fn works_page(start: usize, total: usize) -> Value {
    let limit = WORKS_LIMIT as usize;
    let items: Vec<_> = (start..(start + limit).min(total))
        .map(|index| work(&format!("work-{index}"), index == 0))
        .collect();
    json!({ "Items": items, "TotalRecordCount": total, "StartIndex": start })
}

fn person_json(id: &str, long: bool) -> Value {
    json!({
        "Id": id,
        "Name": "Ada Lovelace",
        "Type": "Person",
        "Overview": if long { LONG_BIO } else { "A short life." },
        "PremiereDate": "1815-12-10T00:00:00",
        "ProductionLocations": ["London, UK"],
    })
}

fn answer(request: &Request) -> ResponseTemplate {
    let path = request.url.path();
    if path == "/Items/person-1" || path == "/Items/person-2" {
        return ok(person_json(&path["/Items/".len()..], path == "/Items/person-1"));
    }
    if path == "/Items"
        && let Some(person) = query(request, "personIds")
    {
        let start = query(request, "startIndex")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let total = if person == "person-1" { 25 } else { 2 };
        return ok(works_page(start, total));
    }
    common(request).unwrap_or_else(|| ResponseTemplate::new(404))
}

fn open_person(app: &mut Browsing, id: &str) {
    let person = BaseItemDto {
        id: id.to_owned(),
        kind: BaseItemKind::Person,
        name: "Person".into(),
        ..Default::default()
    };
    app.rt
        .update(move |state: &mut State, tx: &mut rune::Tx| state.open_item(&person, tx));
}

fn has_text(app: &Browsing, words: &str) -> bool {
    app.rt
        .elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words))
}

#[test]
fn a_persons_top_takes_the_first_film_with_a_picture() {
    let film = |id: &str, backdrop: bool| BaseItemDto {
        id: id.into(),
        name: id.into(),
        kind: BaseItemKind::Movie,
        backdrop_image_tags: if backdrop {
            vec![format!("{id}-tag")]
        } else {
            Vec::new()
        },
        ..Default::default()
    };
    let works = [film("one", false), film("two", true), film("three", true)];
    assert_eq!(film_with_a_picture(&works).map(|film| film.id.as_str()), Some("two"));
    assert!(film_with_a_picture(&[film("one", false)]).is_none());
    assert!(film_with_a_picture(&[]).is_none());
}

#[test]
fn the_works_shelf_knows_when_it_has_more() {
    let person = BaseItemDto {
        id: "person".into(),
        name: "Someone".into(),
        kind: BaseItemKind::Person,
        ..Default::default()
    };
    let mut data = PersonData {
        person,
        works: vec![BaseItemDto::default()],
        works_total: 2,
    };
    assert!(data.has_more(), "one of two shown");
    data.works.push(BaseItemDto::default());
    assert!(!data.has_more(), "the whole library is up");
    data.works_total = 1;
    assert!(!data.has_more());
}

#[test]
fn the_works_shelf_asks_for_a_page_at_a_time() {
    let first = works_query("person", 0);
    assert_eq!(first.person_ids, vec!["person".to_owned()]);
    assert!(first.recursive);
    assert_eq!(first.start_index, None);
    assert_eq!(first.limit, Some(WORKS_LIMIT));
    let next = works_query("person", WORKS_LIMIT as usize);
    assert_eq!(next.start_index, Some(WORKS_LIMIT));
    assert_eq!(next.limit, Some(WORKS_LIMIT));
    assert_eq!(next.person_ids, vec!["person".to_owned()]);
}

#[tokio::test]
async fn the_hero_says_who_they_are_and_the_biography_opens_and_the_shelf_pages() {
    let mut app = browsing("person-page", 500, false, answer).await;
    app.wait_for("shelf-movies");
    open_person(&mut app, "person-1");
    app.wait_for("person-name");
    app.settle();
    assert_eq!(app.text("person-name").as_deref(), Some("Ada Lovelace"));
    assert_eq!(
        app.text("person-facts").as_deref(),
        Some("Actor · Born 10 December 1815 in London, UK")
    );
    assert!(app.shows("person-biography"));
    assert_eq!(app.label("at-0-0").as_deref(), Some("More"));
    assert!(has_text(&app, "In your library · 24 of 25"));
    assert!(app.shows("at-1-0"));
    assert!(app.shows("at-1-24"), "the Show more tile");
    let closed = app.rect("person-top").expect("the person top")[3];

    app.press("at-0-0");
    app.settle();
    assert_eq!(app.label("at-0-0").as_deref(), Some("Less"));
    let opened = app.rect("person-top").expect("the person top")[3];
    assert!(
        opened > closed,
        "the opened biography grows the top: {opened} <= {closed}"
    );
    app.press("at-0-0");
    app.settle();
    assert_eq!(app.label("at-0-0").as_deref(), Some("More"));

    // Its arrow glides a page along, and a second press on the way goes on to the next page.
    let x = |app: &Browsing| app.rect("at-1-0").expect("the first work")[0];
    let start = x(&app);
    app.press("shelf-works-forward");
    app.rt.step_headless(1. / 60.);
    app.rt.step_headless(1. / 60.);
    let under_way = x(&app);
    app.settle();
    let page = start - x(&app);
    assert!(
        start > under_way && start - under_way < page,
        "{start} {under_way} {page}"
    );
    app.rt
        .update(|_state: &mut State, tx: &mut rune::Tx| tx.scroll_to_x("shelf-works", 0.));
    app.press("shelf-works-forward");
    let (at_x, at_y) = app.at("shelf-works-forward");
    app.rt.pointer_down(at_x, at_y);
    app.rt.pointer_up(at_x, at_y);
    app.settle();
    let max = start - x(&app);
    assert!(max > page * 1.5, "{max} is past {page}");

    // The works shelf scrolls sideways: bring its Show more tile into view before pressing it.
    app.rt
        .update(|_state: &mut State, tx: &mut rune::Tx| tx.scroll_to_x("shelf-works", 100_000.));
    app.settle();
    let before = app.requests().await.len();
    app.press("at-1-24");
    app.wait("the next works page", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("work-24"))
    });
    app.settle();
    assert!(has_text(&app, "In your library · 25"));
    let requests = app.requests().await;
    let next: Vec<_> = requests[before..]
        .iter()
        .filter(|request| request.url.path() == "/Items")
        .collect();
    assert_eq!(next.len(), 1);
    assert_eq!(query(next[0], "personIds").as_deref(), Some("person-1"));
    assert_eq!(query(next[0], "startIndex").as_deref(), Some("24"));
    assert_eq!(query(next[0], "limit").as_deref(), Some("24"));
    assert_eq!(query(next[0], "sortBy").as_deref(), Some("PremiereDate,SortName"));
    assert_eq!(query(next[0], "sortOrder").as_deref(), Some("Descending"));

    app.rt
        .update(|_state: &mut State, tx: &mut rune::Tx| tx.scroll_to_x("shelf-works", 0.));
    app.settle();
    app.press("at-1-0");
    app.wait_for("hero-name");
}

#[tokio::test]
async fn a_works_only_failure_keeps_the_person_and_retries_from_the_notice() {
    let works_broken = Arc::new(AtomicBool::new(true));
    let flag = works_broken.clone();
    let mut app = browsing("person-parts", 500, false, move |request| {
        if request.url.path() == "/Items" && query(request, "personIds").is_some() && flag.load(Ordering::Relaxed) {
            return ResponseTemplate::new(500);
        }
        answer(request)
    })
    .await;
    app.wait_for("shelf-movies");
    open_person(&mut app, "person-2");
    app.wait_for("person-name");
    app.wait_for("person-notice");
    app.settle();
    assert_eq!(app.text("person-name").as_deref(), Some("Ada Lovelace"));
    assert!(!has_text(&app, "In your library"));

    works_broken.store(false, Ordering::Relaxed);
    app.press("person-notice-retry");
    app.wait_for("at-0-0");
    app.settle();
    assert!(!app.shows("person-notice"));
    assert!(has_text(&app, "In your library · 2"));
    assert!(app.shows("at-0-1"));
}

#[tokio::test]
async fn a_person_that_did_not_load_says_why_and_retries() {
    let mut app = browsing("person-retry", 500, false, answer).await;
    app.wait_for("shelf-movies");
    app.broken.store(true, Ordering::Relaxed);
    open_person(&mut app, "person-2");
    app.wait_for("page-error");
    app.broken.store(false, Ordering::Relaxed);
    app.press("page-retry");
    app.wait_for("person-name");
    assert!(!app.shows("page-error"));
}
