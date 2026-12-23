//! The Favorites page over a fixture server: its shelves, See all, the empty state and Retry.

use rune::Key;
use serde_json::{Value, json};
use wiremock::Request;
use wiremock::ResponseTemplate;

use super::super::search::test_support::{Browsing, browsing, common, empty, ok, query};
use super::*;

fn item(id: &str, name: &str, kind: &str) -> Value {
    json!({ "Id": id, "Name": name, "Type": kind })
}

fn favorites_page(include: &str, start: usize) -> Value {
    match include {
        "Movie" => {
            let items: Vec<_> = (0..2)
                .skip(start)
                .map(|index| item(&format!("film-{index}"), &format!("Film {index}"), "Movie"))
                .collect();
            let total = 2;
            json!({ "Items": items, "TotalRecordCount": total, "StartIndex": start })
        }
        "Series" => json!({
            "Items": [item("show-0", "Show 0", "Series")],
            "TotalRecordCount": 1,
            "StartIndex": 0,
        }),
        _ => empty(),
    }
}

fn answer(request: &Request) -> ResponseTemplate {
    let path = request.url.path();
    if path == "/Items" && query(request, "filters").as_deref() == Some("IsFavorite") {
        let include = query(request, "includeItemTypes").unwrap_or_default();
        let start = query(request, "startIndex")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        return ok(favorites_page(&include, start));
    }
    common(request).unwrap_or_else(|| ResponseTemplate::new(404))
}

async fn opened(name: &str) -> Browsing {
    let mut app = browsing(name, 500, false, answer).await;
    app.wait_for("shelf-movies");
    app.open_favorites();
    app.wait_for("favorites-title");
    app.settle();
    app
}

#[tokio::test]
async fn the_shelves_lead_to_every_kind_and_see_all_opens_the_grid() {
    let mut app = opened("favorites-shelves").await;
    assert_eq!(app.text("favorites-title").as_deref(), Some("Favorites"));
    assert_eq!(app.text("favorites-summary").as_deref(), Some("2 films · 1 show"));
    assert_eq!(app.label("at-0-0").as_deref(), Some("See all favorite films"));
    assert!(app.has_text("Film 0") && app.has_text("Film 1"));
    assert_eq!(app.label("at-1-0").as_deref(), Some("See all favorite shows"));
    assert!(app.has_text("Show 0"));
    assert!(!app.shows("at-1-2"), "episodes have nothing marked");

    let before = app.requests().await.len();
    app.press("at-0-0");
    app.wait_for("favorites-all-title");
    app.settle();
    assert_eq!(app.text("favorites-all-title").as_deref(), Some("Films"));
    assert_eq!(app.text("favorites-all-count").as_deref(), Some("2 movies"));
    app.wait_for("at-0-0");
    assert!(app.has_text("Film 0"));
    let requests = app.requests().await;
    let all: Vec<_> = requests[before..]
        .iter()
        .filter(|request| request.url.path() == "/Items")
        .collect();
    assert!(
        all.iter()
            .all(|request| query(request, "filters").as_deref() == Some("IsFavorite"))
    );
    assert!(all.iter().any(|request| {
        query(request, "includeItemTypes").as_deref() == Some("Movie")
            && query(request, "startIndex").as_deref() == Some("0")
            && query(request, "limit").as_deref() == Some("100")
    }));

    // Enter on a card opens its item page.
    app.press("at-0-0");
    app.wait_for("hero-name");
}

#[tokio::test]
async fn the_arrows_walk_the_shelves_from_see_all_to_the_cards() {
    let mut app = opened("favorites-keys").await;
    app.key(Key::Down);
    assert_eq!(app.focused().as_deref(), Some("at-0-0"));
    app.key(Key::Right);
    assert_eq!(app.focused().as_deref(), Some("at-0-1"));
    app.key(Key::Down);
    assert_eq!(app.focused().as_deref(), Some("at-1-1"), "the shorter shelf clamps");
}

#[tokio::test]
async fn nothing_marked_says_so() {
    let mut app = browsing("favorites-empty", 500, false, |request| {
        if request.url.path() == "/Items" && query(request, "filters").as_deref() == Some("IsFavorite") {
            return ok(empty());
        }
        common(request).unwrap_or_else(|| ResponseTemplate::new(404))
    })
    .await;
    app.wait_for("shelf-movies");
    app.open_favorites();
    app.wait_for("page-empty");
    assert_eq!(app.text("page-empty").as_deref(), Some(tr!("favorites-empty").as_str()));
    assert!(!app.shows("favorites-title"));
}

#[tokio::test]
async fn a_failed_page_says_why_and_retries() {
    let mut app = browsing("favorites-retry", 500, false, answer).await;
    app.wait_for("shelf-movies");
    app.broken.store(true, std::sync::atomic::Ordering::Relaxed);
    app.open_favorites();
    app.wait_for("page-error");
    app.broken.store(false, std::sync::atomic::Ordering::Relaxed);
    app.press("page-retry");
    app.wait_for("favorites-title");
    assert!(!app.shows("page-error"));
    assert_eq!(app.text("favorites-summary").as_deref(), Some("2 films · 1 show"));
}
