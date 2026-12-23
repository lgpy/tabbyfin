//! The Favorites page over a fixture server: its shelves, See all, the empty state and Retry.

use rune::Key;
use serde_json::{Value, json};
use tabbyfin_core::config::Config;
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
    let filters = query(request, "filters").unwrap_or_default();
    let filters: Vec<&str> = filters.split(',').collect();
    if path == "/Items" && filters.contains(&"IsFavorite") {
        let include = query(request, "includeItemTypes").unwrap_or_default();
        if include == "Movie" && filters.contains(&"IsUnplayed") {
            return ok(json!({
                "Items": [item("film-1", "Film 1", "Movie")],
                "TotalRecordCount": 1,
                "StartIndex": 0,
            }));
        }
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
    assert_eq!(app.role("at-0-0"), Some("link"));
    assert!(app.has_text("Film 0") && app.has_text("Film 1"));
    assert_eq!(app.label("at-1-0").as_deref(), Some("See all favorite shows"));
    assert!(app.has_text("Show 0"));
    assert!(!app.shows("at-1-2"), "episodes have nothing marked");

    let before = app.requests().await.len();
    app.press("at-0-0");
    app.wait_for("favorites-all-title");
    app.settle();
    assert_eq!(app.text("favorites-all-title").as_deref(), Some("Films"));
    assert_eq!(app.text("favorites-all-count").as_deref(), Some("2 items"));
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
async fn the_grid_sorts_and_filters_by_progress_and_remembers_the_view() {
    let mut app = opened("favorites-grid-tools").await;
    app.press("at-0-0");
    app.wait_for("favorites-all-title");
    app.settle();
    assert_eq!(app.text("favorites-all-count").as_deref(), Some("2 items"));

    let before = app.requests().await.len();
    app.press("progress");
    app.wait_for("progress-unwatched");
    app.press("progress-unwatched");
    app.settle();
    app.wait("the filtered count", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("1 item"))
    });
    let requests = app.requests().await;
    assert!(
        requests[before..]
            .iter()
            .filter(|request| request.url.path() == "/Items")
            .any(|request| {
                query(request, "filters")
                    .as_deref()
                    .is_some_and(|filters| filters.contains("IsFavorite") && filters.contains("IsUnplayed"))
            }),
        "the progress filter adds to the fixed favorites filter"
    );
    Config::flush_stores();
    assert_eq!(Config::load().library_views["favorites-Movie"].filter, "unwatched");

    let before = app.requests().await.len();
    app.press("sort");
    app.wait_for("sort-rating");
    app.press("sort-rating");
    app.settle();
    let requests = app.requests().await;
    assert!(
        requests[before..]
            .iter()
            .filter(|request| request.url.path() == "/Items")
            .any(|request| query(request, "sortBy").as_deref() == Some("CommunityRating,SortName")),
        "the sort applies to the favorites query"
    );
    Config::flush_stores();
    let saved = Config::load();
    let view = &saved.library_views["favorites-Movie"];
    assert_eq!(view.sort, "rating");
    assert!(view.descending);

    // Watch data changing elsewhere asks for the grid again, keeping it on screen.
    let before = app.requests().await.len();
    app.bump_user_data();
    app.settle();
    let requests = app.requests().await;
    assert!(requests[before..].iter().any(|request| {
        request.url.path() == "/Items" && query(request, "filters").is_some_and(|f| f.contains("IsFavorite"))
    }));
    assert_eq!(app.text("favorites-all-title").as_deref(), Some("Films"));
}

#[tokio::test]
async fn watch_data_changes_refresh_the_favorites_in_place() {
    let mut app = opened("favorites-refresh").await;
    let before = app
        .requests()
        .await
        .iter()
        .filter(|request| request.url.path() == "/Items" && query(request, "filters").as_deref() == Some("IsFavorite"))
        .count();
    app.bump_user_data();
    app.settle();
    let after = app
        .requests()
        .await
        .iter()
        .filter(|request| request.url.path() == "/Items" && query(request, "filters").as_deref() == Some("IsFavorite"))
        .count();
    assert!(after > before, "the shelves were asked for again");
    assert_eq!(app.text("favorites-title").as_deref(), Some("Favorites"));
    assert_eq!(app.text("favorites-summary").as_deref(), Some("2 films · 1 show"));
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
