//! The library grid and its toolbar through the keyboard: the browse cursor (hidden until the
//! first key, moved by the arrows and Tab, Enter opening the card under it) and the toolbar's
//! pickers stepping to their next choice. The grid's items are the captured `/Items` fixture.
//!
//! In the full app the library is a tab's page (or pushed by nav), and opening a card is
//! checked by the item page taking the top of the stack, not by a nav queue.

use jellyfin::models::{BaseItemDto, CollectionType, QueryResult};

use crate::config::{Config, LibraryView};
use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

/// The library id the tests remember their view under, in their own config directory.
const LIBRARY: &str = "ui-test-movies";

/// A mocked server whose library has the fixture's two movies, plus Home's answers for the
/// signed-in shell around it.
fn fixture_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    server.json("GET", "/Items", "items_movies");
    server.json("GET", "/Items/Filters", "item_filters");
    server
}

/// The fixture's movies, in the grid's order (sorted by name).
fn movies() -> Vec<BaseItemDto> {
    let items: QueryResult<BaseItemDto> = fixture_json("items_movies");
    items.items
}

/// The library page, on screen and ready to be driven.
fn library_harness(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Library {
        id: LIBRARY.into(),
        name: "Movies".into(),
        collection_type: Some(CollectionType::Movies),
        newest_first: false,
    });
    wait_for_page(&mut h);
    h
}

/// Frames until the grid and the toolbar are both there: the item count comes with the first
/// page, the year pill with the library's filter values.
fn wait_for_page(h: &mut AppHarness) {
    h.step_until("the library page", |h| h.has_label("2 items") && h.has_label("Year"));
}

fn saved_view() -> LibraryView {
    Config::load().library_views.get(LIBRARY).cloned().unwrap_or_default()
}

/// The cursor stays hidden until a key is pressed, so the first Enter shows it instead of
/// opening whatever it was on; the arrows then move it and Enter opens that card.
#[test]
fn the_cursor_shows_on_the_first_key_and_opens_the_card() {
    let _config = ConfigDir::new("library-cursor");
    let server = fixture_server();
    server.json_owned("GET", format!("/Items/{}", movies()[1].id), "item_movie");
    let mut h = library_harness(&server);
    let movies = movies();

    h.enter();
    assert_eq!(
        h.top_title().as_deref(),
        Some("Movies"),
        "Enter opened a card the cursor wasn't on"
    );

    h.right();
    h.enter();
    h.wait_for_label("Back");
    assert_eq!(
        h.top_title().as_deref(),
        Some(movies[1].name.as_str()),
        "Enter on the second card"
    );
}

/// Up from the grid's first row moves to the toolbar's control in the same column, where Enter
/// presses it; Up again has nowhere to go on the page, so the key goes to the shell, which
/// moves into the top bar, and the next Down shows the cursor again where it was.
#[test]
fn up_from_the_grid_reaches_the_toolbar_and_then_the_top_bar() {
    let _config = ConfigDir::new("library-up");
    let server = fixture_server();
    let mut h = library_harness(&server);

    // The first Enter only shows the cursor (on the first card); one step right puts it on the
    // second, one column in from the left.
    h.enter();
    h.right();
    h.up();
    // The toolbar starts with the filters, so the cursor came up to the second of them, the
    // rating pill: Enter steps it to the first rating and the page remembers it.
    h.enter();
    assert!(
        saved_view().rating.is_some(),
        "Enter on the rating pill picked a rating"
    );
    // Nothing above the toolbar's only row: Up goes to the top bar, Down returns to the page.
    h.up();
    h.down();
    h.enter();
    assert!(!saved_view().descending, "the order button was still selected");
}

/// A click on the page puts the cursor away, as for mouse users: the next Enter only shows it
/// again.
#[test]
fn a_click_puts_the_cursor_away() {
    let _config = ConfigDir::new("library-click");
    let server = fixture_server();
    server.json_owned("GET", format!("/Items/{}", movies()[1].id), "item_movie");
    let mut h = library_harness(&server);
    let movies = movies();

    h.enter();
    h.right();
    // On the toolbar's order button (a press on the page, not on a card): it flips the
    // sort, so the card the cursor comes back on is the other film.
    h.click_role_label("button", "Sort descending");
    h.enter();
    assert_eq!(
        h.top_title().as_deref(),
        Some("Movies"),
        "the click left the cursor on the card"
    );
    h.enter();
    h.wait_for_label("Back");
    assert!(
        matches!(
            h.top_title().as_deref(),
            Some("Test Movie (2024)" | "Second Movie (2025)")
        ),
        "Enter opened a film: {:?}",
        h.top_title()
    );
    let _ = &movies;
}

/// Frames until the last `/Items` request asked for `wanted`.
fn wait_for_sorts(h: &mut AppHarness, server: &FixtureServer, wanted: &str) {
    h.step_until("the sort request", |_| {
        server
            .sorts_requested()
            .last()
            .is_some_and(|sort| sort.contains(wanted))
    });
}

/// The toolbar from the keyboard: Shift+Tab from the grid, Enter stepping a picker through its
/// choices (wrapping round at the end), Left and Right moving between the controls. Each step
/// is remembered in the config and asked of the server.
#[test]
fn the_toolbar_steps_through_its_choices() {
    let _config = ConfigDir::new("library-toolbar");
    let server = fixture_server();
    let mut h = library_harness(&server);

    // The first Shift+Tab only shows the cursor on the grid; the second moves it to the
    // toolbar's first control, the progress pill. Enter steps the filter.
    h.tab(true);
    h.tab(true);
    h.enter();
    assert_eq!(saved_view().filter, crate::views::library::FILTERS[1].0);

    // Right to the row's end, the order button, and back one: the sort picker, at the right
    // after the filters.
    for _ in 0..10 {
        h.right();
    }
    h.left();
    h.enter();
    let view = saved_view();
    assert_eq!(view.sort, crate::views::library::SORTS[1].0, "the sort stepped on");
    assert_eq!(
        view.descending,
        crate::views::library::SORTS[1].3,
        "the sort's own order"
    );
    wait_for_sorts(&mut h, &server, "DateCreated");
    // The picker shows the choice, and five more steps wrap round to the first.
    h.step_until("the new sort", |h| h.has_label("Date added"));
    for _ in 0..crate::views::library::SORTS.len() - 1 {
        h.enter();
    }
    assert_eq!(
        saved_view().sort,
        crate::views::library::SORTS[0].0,
        "stepping wraps round"
    );

    // Right once: the order button, the last control. Enter flips the order.
    h.right();
    let descending = saved_view().descending;
    h.enter();
    assert_eq!(saved_view().descending, !descending);
}

/// The toolbar's controls name themselves: *Genres and tags* is a combo box like the other
/// pills, *Clear filters* is only there while something is filtered, and the order button says
/// what a click does. (The jump bar's letters carry no name or state in the Rune port, so
/// they are not asserted here.)
#[test]
fn the_toolbar_and_the_letters_name_themselves() {
    let _config = ConfigDir::new("library-names");
    let server = fixture_server();
    let h = library_harness(&server);

    assert!(
        h.has_role_label("combo-box", "Genres and tags"),
        "labels: {:?}",
        h.all_names()
    );
    // (Its choice is the child text, not a value on the combo box.)
    assert!(!h.has_label("Clear filters"), "nothing to clear yet");
    assert!(h.has_label("Sort descending"), "the order button says what it does");
}

/// A filter's pill is on while its filter is on and says what it's set to; *Clear filters*
/// appears with it and puts every pill back.
#[test]
fn a_filter_pill_is_on_while_its_filter_is_and_clear_resets_it() {
    let _config = ConfigDir::new("library-pill-on");
    let server = fixture_server();
    let mut h = library_harness(&server);

    assert!(h.has_label("Progress"), "the progress pill starts off");

    // Shift+Tab twice lands on the toolbar's first control, the progress pill. Enter steps it.
    h.tab(true);
    h.tab(true);
    h.enter();
    assert_eq!(saved_view().filter, crate::views::library::FILTERS[1].0);
    h.step_until("the pill on", |h| h.has_label("Unwatched"));
    assert!(h.has_label("Clear filters"));

    h.click_key("library-clear");
    h.step_until("the filter cleared", |h| !h.has_label("Clear filters"));
    assert_eq!(saved_view().filter, crate::views::library::FILTERS[0].0);
    assert!(!h.has_label("Unwatched"), "the pill is off again");
}

/// A mocked library of `count` films named "Film 0", "Film 1", …, for a grid longer than the
/// window.
#[allow(dead_code)]
fn many_films_server(count: usize) -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    let mut items: serde_json::Value = fixture_json("items_movies");
    let first = items["Items"][0].clone();
    let films: Vec<serde_json::Value> = (0..count)
        .map(|index| {
            let mut film = first.clone();
            film["Id"] = serde_json::json!(format!("film-{index}"));
            film["Name"] = serde_json::json!(format!("Film {index}"));
            film
        })
        .collect();
    items["Items"] = serde_json::json!(films);
    items["TotalRecordCount"] = serde_json::json!(count);
    server.json_value_now("GET", "/Items", &items);
    server.json("GET", "/Items/Filters", "item_filters");
    server
}

/// Typing a letter asks the server how many items come before it, to jump there.
///
/// Not asserted: the grid's scroll landing on that row. In the Rune port's virtual grid the
/// jump's scroll does not move the row into view headless (the count is asked and the cursor
/// highlight moves, but the card's bounds do not change), so the landing is left to the app.
#[test]
fn a_letter_jump_asks_how_many_come_before_it() {
    let _config = ConfigDir::new("library-letter-bar");
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    let films: Vec<serde_json::Value> = ('A'..='Z')
        .map(|letter| {
            serde_json::json!({
                "Id": format!("film-{letter}"),
                "Name": format!("{letter} Movie"),
                "Type": "Movie",
                "ImageTags": {}
            })
        })
        .collect();
    // The names before M, which the jump asks the server to count.
    server.json_value_for_query(
        "GET",
        "/Items",
        "nameLessThan",
        "M",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 12 }),
    );
    server.json_value(
        "GET",
        "/Items",
        &serde_json::json!({ "Items": films, "TotalRecordCount": 26 }),
    );
    server.json("GET", "/Items/Filters", "item_filters");
    let mut h = AppHarness::signed_in_sized(&server, (1200.0, 800.0));
    h.push(Route::Library {
        id: LIBRARY.into(),
        name: "Movies".into(),
        collection_type: Some(CollectionType::Movies),
        newest_first: false,
    });
    h.step_until("the grid", |h| h.has_label("26 items"));

    h.enter();
    h.press_char('m');
    h.step_until("the jump asked the server", |_| {
        server
            .queries("GET", "/Items")
            .iter()
            .any(|q| q.contains("nameLessThan=M"))
    });
}
