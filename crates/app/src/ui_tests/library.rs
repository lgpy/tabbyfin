//! The library grid and its toolbar through the keyboard: the browse cursor (hidden until the
//! first key, moved by the arrows and Tab, Enter opening the card under it) and the toolbar's
//! pickers stepping to their next choice. The grid's items are the captured `/Items` fixture.

use egui::accesskit::{Role, Toggled};
use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT as _, Queryable};
use jellyfin::models::{BaseItemDto, CollectionType, QueryResult};

use crate::config::{Config, LibraryView};
use crate::nav::{NavRequest, Route};
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, fixture_json, session};

/// The library id the tests remember their view under, in their own config directory.
const LIBRARY: &str = "ui-test-movies";

/// A library page over the mocked server, on screen and ready to be driven.
fn library_harness(server: &FixtureServer, id: &str) -> PageHarness {
    let session = session(server);
    let id = id.to_owned();
    PageHarness::new(session, move |cx| {
        crate::views::open(
            Route::Library {
                id,
                name: "Movies".into(),
                collection_type: Some(CollectionType::Movies),
                newest_first: false,
            },
            cx,
        )
    })
}

/// A mocked server whose library has the fixture's two movies.
fn fixture_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/Items", "items_movies");
    server.json("GET", "/Items/Filters", "item_filters");
    server
}

/// The fixture's movies, in the grid's order (sorted by name).
fn movies() -> Vec<BaseItemDto> {
    let items: QueryResult<BaseItemDto> = fixture_json("items_movies");
    items.items
}

/// Frames until the grid and the toolbar are both there: the item count comes with the first
/// page, the year pill with the library's filter values.
fn wait_for_page(ui: &mut PageHarness) {
    // The year pill is a combo box, so its text is the node's value rather than its label.
    ui.step_until("the library page", |harness| {
        harness.query_by_label("2 items").is_some() && harness.query_by_value("Year").is_some()
    });
}

/// [`wait_for_page`] for [`many_films_server`]'s longer grid.
fn wait_for_films(ui: &mut PageHarness) {
    ui.step_until("the library page", |harness| {
        harness.query_by_label("40 items").is_some() && harness.query_by_value("Year").is_some()
    });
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
    let mut ui = library_harness(&server, LIBRARY);
    wait_for_page(&mut ui);
    let movies = movies();

    ui.press(Key::Enter);
    assert!(ui.state().nav.is_empty(), "Enter opened a card the cursor wasn't on");
    assert!(ui.state().handled.last().copied().unwrap_or_default());

    ui.press(Key::ArrowRight);
    ui.press(Key::Enter);
    assert_eq!(
        ui.state().nav,
        [NavRequest::Push(Route::for_item(&movies[1]))],
        "Enter on the second card"
    );
}

/// Up from the grid's first row moves to the toolbar's control in the same column (it's one
/// row), where Enter presses it; Up again has nowhere to go on the page, so the key is left to
/// the shell, which moves into the top bar.
#[test]
fn up_from_the_grid_reaches_the_toolbar_and_then_the_top_bar() {
    let _config = ConfigDir::new("library-up");
    let server = fixture_server();
    let mut ui = library_harness(&server, LIBRARY);
    wait_for_page(&mut ui);

    // The first Enter only shows the cursor (on the first card); one step right puts it on the
    // second, one column in from the left.
    ui.press(Key::Enter);
    ui.press(Key::ArrowRight);
    ui.press(Key::ArrowUp);
    assert!(
        ui.state().handled.last().copied().unwrap_or_default(),
        "Up left the page"
    );
    // The toolbar starts with the filters, so the cursor came up to the second of them, the
    // rating pill: Enter steps it to the first rating and the page remembers it.
    ui.press(Key::Enter);
    assert!(
        saved_view().rating.is_some(),
        "Enter on the rating pill picked a rating"
    );
    // Nothing is above the toolbar's only row: Up goes to the top bar.
    ui.press(Key::ArrowUp);
    assert!(
        !ui.state().handled.last().copied().unwrap_or_default(),
        "the page kept Up"
    );
    // The next Down shows the cursor again where it was rather than moving it.
    ui.press(Key::ArrowDown);
    assert!(ui.state().handled.last().copied().unwrap_or_default());
    ui.press(Key::Enter);
    assert!(!saved_view().descending, "the order button was still selected");
}

/// A click on the page puts the cursor away, as for mouse users: the next Enter only shows it
/// again.
#[test]
fn a_click_puts_the_cursor_away() {
    let _config = ConfigDir::new("library-click");
    let server = fixture_server();
    let mut ui = library_harness(&server, LIBRARY);
    wait_for_page(&mut ui);
    let movies = movies();

    ui.press(Key::Enter);
    ui.press(Key::ArrowRight);
    // Below the first row of cards, inside the grid's scroll area.
    ui.click_at(egui::pos2(500., 640.));
    ui.press(Key::Enter);
    assert!(ui.state().nav.is_empty(), "the click left the cursor on the card");
    ui.press(Key::Enter);
    assert_eq!(ui.state().nav, [NavRequest::Push(Route::for_item(&movies[1]))]);
}

/// Frames until the last `/Items` request asked for `wanted`: the page asks on tokio, so a key
/// that changed the view doesn't mean its request has gone out yet.
fn wait_for_sorts(ui: &mut PageHarness, server: &FixtureServer, wanted: &str) {
    let start = std::time::Instant::now();
    while !server
        .sorts_requested()
        .last()
        .is_some_and(|sort| sort.contains(wanted))
    {
        assert!(
            start.elapsed() < crate::ui_tests::TIMEOUT,
            "no request sorted by {wanted}: {:?}",
            server.sorts_requested()
        );
        ui.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The toolbar from the keyboard: Shift+Tab from the grid, Enter stepping a picker through its
/// choices (wrapping round at the end), Left and Right moving between the controls. Each step
/// is remembered in the config and asked of the server.
#[test]
fn the_toolbar_steps_through_its_choices() {
    let _config = ConfigDir::new("library-toolbar");
    let server = fixture_server();
    let mut ui = library_harness(&server, LIBRARY);
    wait_for_page(&mut ui);

    // The first Shift+Tab only shows the cursor on the grid; the second moves it to the
    // toolbar's first control, the progress pill. Enter steps the filter.
    ui.press_modifiers(Modifiers::SHIFT, Key::Tab);
    ui.press_modifiers(Modifiers::SHIFT, Key::Tab);
    ui.press(Key::Enter);
    assert_eq!(saved_view().filter, crate::views::library::FILTERS[1].0);

    // Right to the row's end, the order button, and back one: the sort picker, at the right
    // after the filters.
    for _ in 0..10 {
        ui.press(Key::ArrowRight);
    }
    ui.press(Key::ArrowLeft);
    ui.press(Key::Enter);
    let view = saved_view();
    assert_eq!(view.sort, crate::views::library::SORTS[1].0, "the sort stepped on");
    assert_eq!(
        view.descending,
        crate::views::library::SORTS[1].3,
        "the sort's own order"
    );
    wait_for_sorts(&mut ui, &server, "DateCreated");
    // The picker shows the choice, and five more steps wrap round to the first.
    ui.step_until("the new sort", |harness| harness.query_by_value("Date added").is_some());
    for _ in 0..crate::views::library::SORTS.len() - 1 {
        ui.press(Key::Enter);
    }
    assert_eq!(
        saved_view().sort,
        crate::views::library::SORTS[0].0,
        "stepping wraps round"
    );

    // Right once: the order button, the last control. Enter flips the order.
    ui.press(Key::ArrowRight);
    let descending = saved_view().descending;
    ui.press(Key::Enter);
    assert_eq!(saved_view().descending, !descending);
}

/// The toolbar's controls name themselves: *Genres and tags* is a combo box like the other pills,
/// *Clear filters* is only there while something is filtered, and the order button says what a
/// click does. The jump bar marks the letter of the first row, here the first movie's.
#[test]
fn the_toolbar_and_the_letters_name_themselves() {
    let _config = ConfigDir::new("library-names");
    let server = fixture_server();
    let mut ui = library_harness(&server, LIBRARY);
    wait_for_page(&mut ui);
    let harness = ui.harness();

    let values = harness.get_by_label("Genres and tags");
    assert_eq!(values.accesskit_node().role(), Role::ComboBox);
    assert_eq!(values.accesskit_node().value().as_deref(), Some("Genres and tags"));
    assert!(
        harness.query_by_label("Clear filters").is_none(),
        "nothing to clear yet"
    );
    harness.get_by_label("Sort descending");

    let letter = |letter: char| {
        harness
            .get_by_label(&format!("Jump to {letter}"))
            .accesskit_node()
            .toggled()
    };
    assert_eq!(movies()[0].name.chars().next(), Some('S'));
    assert_eq!(letter('S'), Some(Toggled::True), "the first row's letter");
    assert_eq!(letter('T'), Some(Toggled::False));
}

/// A filter's pill is `brand` (selected, to a screen reader) while its filter is on and says what
/// it's set to; *Clear filters* appears with it and puts every pill back.
#[test]
fn a_filter_pill_is_on_while_its_filter_is_and_clear_resets_it() {
    let _config = ConfigDir::new("library-pill-on");
    let server = fixture_server();
    let mut ui = library_harness(&server, LIBRARY);
    wait_for_page(&mut ui);

    let on = |ui: &PageHarness, name: &str| {
        ui.harness().get_by_label(name).accesskit_node().toggled() == Some(Toggled::True)
    };
    assert!(!on(&ui, "Progress"), "the progress pill starts off");
    assert_eq!(
        ui.harness()
            .get_by_label("Progress")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("Progress")
    );

    // Shift+Tab twice lands on the toolbar's first control, the progress pill. Enter steps it.
    ui.press_modifiers(Modifiers::SHIFT, Key::Tab);
    ui.press_modifiers(Modifiers::SHIFT, Key::Tab);
    ui.press(Key::Enter);
    assert_eq!(saved_view().filter, crate::views::library::FILTERS[1].0);
    ui.step_until("the pill on", |harness| {
        harness.get_by_label("Progress").accesskit_node().toggled() == Some(Toggled::True)
    });
    assert_eq!(
        ui.harness()
            .get_by_label("Progress")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("Unwatched"),
        "the pill says its choice"
    );
    ui.harness().get_by_label("Clear filters");

    ui.harness().get_by_label("Clear filters").click();
    ui.step_until("the filter cleared", |harness| {
        harness.query_by_label("Clear filters").is_none()
    });
    assert_eq!(saved_view().filter, crate::views::library::FILTERS[0].0);
    assert!(!on(&ui, "Progress"), "the pill is off again");
}

/// A mocked library of `count` films named "Film 0", "Film 1", …, for a grid longer than the
/// window.
fn many_films_server(count: usize) -> FixtureServer {
    let server = FixtureServer::start();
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

/// Spotlight's title and pills scroll with the grid: Up from a card deep down the page brings
/// them back (the offset to the page's top) rather than leaving the cursor on a row out of
/// sight, with the pills hidden under the bar.
#[test]
fn up_to_the_toolbar_brings_the_pills_back_into_view() {
    let _config = ConfigDir::new("library-toolbar-back");
    let server = many_films_server(40);
    let mut ui = library_harness(&server, LIBRARY);
    wait_for_films(&mut ui);

    // Down the grid's rows and back up onto the toolbar: the last Up is the one that has to
    // scroll the page back to its start.
    ui.press(Key::Enter);
    for _ in 0..5 {
        ui.press(Key::ArrowDown);
    }
    for _ in 0..6 {
        ui.press(Key::ArrowUp);
    }
    assert!(
        ui.state().handled.last().copied().unwrap_or_default(),
        "Up onto the toolbar"
    );
    let pill = ui.harness().get_by_value("Year").rect();
    assert!(
        pill.top() >= crate::layout::SPOTLIGHT_BAR_H,
        "the pills at {:?} are under the bar",
        pill.top()
    );
    let title = ui
        .harness()
        .query_all_by_label("Movies")
        .find(|node| node.accesskit_node().role() == Role::Label)
        .map(|node| node.rect())
        .expect("the library's title");
    assert!(
        title.top() >= crate::layout::SPOTLIGHT_BAR_H && title.bottom() <= 700.,
        "the title is in view: {title:?}"
    );
}

/// A row the keyboard comes back up to keeps the bar's room above it: the bar returns on any
/// scroll up, and would sit over the card and its focus ring.
#[test]
fn a_row_revealed_from_below_keeps_clear_of_the_bar() {
    let _config = ConfigDir::new("library-row-room");
    let server = many_films_server(40);
    let mut ui = library_harness(&server, LIBRARY);
    wait_for_films(&mut ui);

    // To the grid's last row, then up until a row is out of sight above: that one is revealed
    // again, and keeps the bar's room.
    ui.press(Key::Enter);
    for _ in 0..5 {
        ui.press(Key::ArrowDown);
    }
    for _ in 0..3 {
        ui.press(Key::ArrowUp);
    }
    let card = ui.harness().get_by_role_and_label(Role::Button, "Film 14").rect();
    assert!(
        card.top() >= crate::layout::SPOTLIGHT_BAR_H - 0.5,
        "the card at {:?} is under the bar",
        card.top()
    );
}

/// Spotlight's bar floats over the window's top: the letters start below its room, so `#` and
/// `A` aren't drawn beside it.
#[test]
fn the_letters_start_below_the_bar() {
    let _config = ConfigDir::new("library-letters-room");
    let server = fixture_server();
    let mut ui = library_harness(&server, LIBRARY);
    wait_for_page(&mut ui);
    let letters = ui.harness().get_by_role_and_label(Role::Button, "Jump to #").rect();
    assert!(
        letters.top() >= crate::layout::SPOTLIGHT_BAR_H,
        "the letters start at {:?}",
        letters.top()
    );
}
