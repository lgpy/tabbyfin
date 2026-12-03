//! The item page's seasons through the keyboard: Enter on a season row opens its episodes under
//! the seasons, which at the app's window sizes start below the fold, so the page scrolls them
//! into view. An episode's series line, which opens the series. And the cozy pieces: the
//! actions' names and toggles, season rows, and a playlist's handles on the active row.

use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use jellyfin::models::BaseItemDto;

use crate::nav::{NavRequest, Route};
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, PageRun, fixture_json, session};

/// The series the fixtures give two seasons and three episodes.
const SERIES: &str = "129db440ee6554a42e5d8f1350516bab";

/// A mocked server with the series, its seasons and its episodes.
fn series_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/Items/129db440ee6554a42e5d8f1350516bab", "item_series");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", "seasons");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes", "episodes");
    server
}

/// The series' page over the mocked server, on screen and ready to be driven.
fn series_harness(server: &FixtureServer) -> PageHarness {
    let session = session(server);
    let series: BaseItemDto = fixture_json("item_series");
    let name = series.name;
    PageHarness::new(session, move |cx| {
        crate::views::open(
            Route::Item {
                id: SERIES.to_owned(),
                name,
            },
            cx,
        )
    })
}

/// Whether an episode card of the open season is drawn inside the window: the band's cards
/// are laid out below the seasons, so only a scroll can bring them up.
fn episode_in_view(harness: &Harness<'static, PageRun>) -> bool {
    let window = harness.ctx.input(|input| input.viewport_rect());
    harness.query_all_by_label_contains("S01E01").any(|card| {
        let rect = card.rect();
        rect.min.y >= window.min.y && rect.max.y <= window.max.y
    })
}

/// Enter on a season poster scrolls its episodes into view: at the app's default window size
/// the grid starts below the fold, so the key would otherwise look like a no-op until the next
/// one.
#[test]
fn enter_on_a_season_brings_its_episodes_into_view() {
    let _config = ConfigDir::new("item-season-band");
    let server = series_server();
    let mut ui = series_harness(&server);
    ui.step_until("the series' season line", |harness| {
        harness.query_by_role_and_label(Role::Button, "Season 1").is_some()
    });

    // The first Tab shows the cursor on the actions row; the second moves it to the season line.
    ui.press(Key::Tab);
    ui.press(Key::Tab);
    assert!(!episode_in_view(ui.harness()), "the grid starts below the fold");

    ui.press(Key::Enter);
    ui.step_until("the grid's first card in view", episode_in_view);
}

/// The series' first episode, whose page is opened by its id.
const EPISODE: &str = "14401f7e4f9a2da047069ad4a3124f9c";

/// Clicking the series' name above an episode's title opens the series' page.
#[test]
fn an_episodes_series_line_opens_the_series() {
    let _config = ConfigDir::new("item-series-link");
    let server = FixtureServer::start();
    let episodes: serde_json::Value = fixture_json("episodes");
    let episode = episodes["Items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["Id"] == EPISODE))
        .expect("the episode in the fixture");
    server.json_value("GET", "/Items/14401f7e4f9a2da047069ad4a3124f9c", episode);
    let name = episode["Name"].as_str().unwrap_or_default().to_owned();
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: EPISODE.to_owned(),
                name,
            },
            cx,
        )
    });
    ui.step_until("the episode's series line", |harness| {
        harness.query_by_label("Test Show").is_some()
    });

    let series = ui.harness().get_by_label("Test Show").rect().center();
    ui.click_at(series);
    assert_eq!(
        ui.state().nav,
        [NavRequest::Push(Route::Item {
            id: SERIES.to_owned(),
            name: "Test Show".to_owned(),
        })]
    );
}

/// The movie the fixtures give, whose page has Spotlight's hero and facts panel.
const MOVIE: &str = "d265861eae31cee1d44b13adac305eac";

/// A movie's page in Spotlight: the genres end the meta line, there's no crew line (the faces
/// under Cast & crew name the director and writers), and the tracks are left to More's *Media
/// info*, not drawn on the hero.
#[test]
fn the_film_pages_facts_are_in_the_meta_line() {
    let _config = ConfigDir::new("item-facts");
    let server = FixtureServer::start();
    let mut movie: serde_json::Value = fixture_json("item_movie");
    movie["Genres"] = serde_json::json!(["Comedy", "Drama"]);
    movie["Studios"] = serde_json::json!([{ "Name": "Harbourlight Pictures", "Id": "studio" }]);
    movie["Overview"] = serde_json::json!("A quiet film about tests.");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name,
            },
            cx,
        )
    });
    ui.step_until("the synopsis", |harness| {
        harness.query_by_label_contains("A quiet film about tests.").is_some()
    });

    let harness = ui.harness();
    assert!(
        harness.query_all_by_label_contains("Comedy, Drama").next().is_some(),
        "the genres end the meta line"
    );
    assert!(
        harness.query_by_label("Harbourlight Pictures").is_none(),
        "the studio isn't listed"
    );
    assert!(
        harness.query_all_by_label_contains("Audio").next().is_none(),
        "the tracks are Media info's, not the hero's"
    );
    // Painted text is still read out: the synopsis and the meta line are labels of their own.
    assert!(
        harness.query_by_label_contains("A quiet film about tests.").is_some(),
        "the synopsis is read"
    );
    assert!(
        harness.query_all_by_label_contains("2024 ·").next().is_some(),
        "the meta line is read"
    );
}

/// More's *Media info* opens a dialog on the version the page shows, a line per track.
#[test]
fn more_opens_the_media_info() {
    let _config = ConfigDir::new("item-media-info");
    let server = FixtureServer::start();
    let movie: serde_json::Value = fixture_json("item_movie");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name,
            },
            cx,
        )
    });
    ui.step_until("the More button", |harness| {
        harness.query_by_role_and_label(Role::Button, "More").is_some()
    });
    ui.harness().get_by_role_and_label(Role::Button, "More").click();
    ui.step_until("the menu", |harness| {
        harness.query_by_role_and_label(Role::MenuItem, "Media info").is_some()
    });
    ui.harness().get_by_role_and_label(Role::MenuItem, "Media info").click();
    ui.step_until("the dialog", |harness| {
        harness.query_by_label_contains("Japanese · mono").is_some()
    });
    assert!(
        ui.harness().query_by_label_contains("English · mono").is_some(),
        "each audio track has its line"
    );
}

/// Spotlight's cast: round faces in 108-wide cells, 116 apart, and a face opens its person's page.
#[test]
fn the_cast_are_round_faces_that_open_their_person() {
    let _config = ConfigDir::new("item-cast-faces");
    let server = FixtureServer::start();
    let movie: serde_json::Value = fixture_json("item_movie");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    // Tall enough that the cast is on screen, where a click can reach it.
    let mut ui = PageHarness::sized(egui::vec2(1000., 1600.), session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name,
            },
            cx,
        )
    });
    ui.step_until("the cast", |harness| {
        harness.query_by_label_contains("Ada Lovelace").is_some()
    });

    let harness = ui.harness();
    let first = harness.get_by_role_and_label(Role::Button, "Ada Lovelace").rect();
    let second = harness.get_by_role_and_label(Role::Button, "Grace Hopper").rect();
    assert!(
        (first.width() - 108.).abs() < 1.,
        "a face's cell is 88 + 20 wide: {first:?}"
    );
    assert!(
        (second.left() - first.left() - 116.).abs() < 1.,
        "faces are 116 apart: {first:?}, {second:?}"
    );

    ui.harness().get_by_role_and_label(Role::Button, "Ada Lovelace").click();
    for _ in 0..3 {
        ui.step();
    }
    assert_eq!(
        ui.state().nav,
        [NavRequest::Push(Route::Person {
            id: "95a1149311cb37cc7d064729e0f0af1c".to_owned(),
            name: "Ada Lovelace".to_owned(),
            from: Some(MOVIE.to_owned()),
        })]
    );
}

/// A collection's page is Spotlight's too: its hero has Play all and Shuffle, and no Watched or
/// Favorite, which say nothing about a list.
#[test]
fn a_collection_has_play_all_and_shuffle() {
    let _config = ConfigDir::new("item-collection-actions");
    let server = FixtureServer::start();
    let collection = serde_json::json!({
        "Id": "collection",
        "Name": "Crime Classics",
        "Type": "BoxSet",
        "Overview": "Seven films.",
    });
    server.json_value("GET", "/Items/collection", &collection);
    let films: serde_json::Value = fixture_json("items_movies");
    server.json_value("GET", "/Items", &films);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(
            Route::Item {
                id: "collection".to_owned(),
                name: "Crime Classics".to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the collection's actions", |harness| {
        harness.query_by_label("Shuffle").is_some()
    });

    let harness = ui.harness();
    assert!(harness.query_by_role_and_label(Role::Button, "Play all").is_some());
    assert!(harness.query_by_role_and_label(Role::Button, "Shuffle").is_some());
    assert!(
        harness.query_by_role_and_label(Role::Button, "Watched").is_none(),
        "a list isn't watched or a favorite"
    );
    assert!(harness.query_by_role_and_label(Role::Button, "Favorite").is_none());
}

/// A movie with two versions: the picker is a frosted select in the row under the hero, and the
/// cursor's Left and Right step it without opening a menu.
#[test]
fn the_version_picker_sits_under_the_hero() {
    let _config = ConfigDir::new("item-versions");
    let server = FixtureServer::start();
    let mut movie: serde_json::Value = fixture_json("item_movie");
    let mut second = movie["MediaSources"][0].clone();
    second["Id"] = serde_json::json!("second-source");
    second["Name"] = serde_json::json!("720p");
    movie["MediaSources"] = serde_json::json!([movie["MediaSources"][0].clone(), second]);
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name,
            },
            cx,
        )
    });
    ui.step_until("the version picker", |harness| {
        harness.query_by_role(Role::ComboBox).is_some()
    });
    let harness = ui.harness();
    let picker = harness.get_by_role(Role::ComboBox);
    assert_eq!(picker.accesskit_node().label().as_deref(), Some("Version"));
    let first = picker.accesskit_node().value().unwrap_or_default();
    let actions = harness.get_by_role_and_label(Role::Button, "Play").rect();
    assert!(
        picker.rect().top() > actions.bottom(),
        "the picker is in the row under the hero: {actions:?}, {:?}",
        picker.rect()
    );

    // The first Tab shows the cursor on the actions; the second moves it to the picker.
    ui.press(Key::Tab);
    ui.press(Key::Tab);
    ui.press(Key::ArrowRight);
    ui.step();
    let harness = ui.harness();
    let picker = harness.get_by_role(Role::ComboBox);
    let second = picker.accesskit_node().value().unwrap_or_default();
    assert_ne!(second, first, "Right steps the version");
}

/// A movie's actions: playing it is one button, Watched and Favorite are toggles, and More is a
/// plain button (the frosted round toggles name themselves to AccessKit).
#[test]
fn the_actions_name_themselves_and_the_toggles_say_their_state() {
    let _config = ConfigDir::new("item-actions");
    let server = FixtureServer::start();
    let movie: serde_json::Value = fixture_json("item_movie");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name,
            },
            cx,
        )
    });
    ui.step_until("the movie's actions", |harness| {
        harness.query_by_label("More").is_some()
    });

    let harness = ui.harness();
    for name in ["Watched", "Favorite"] {
        let toggle = harness.get_by_role_and_label(Role::Button, name);
        assert!(
            toggle.accesskit_node().toggled().is_some(),
            "{name:?} reads as a toggle"
        );
    }
    let more = harness.get_by_role_and_label(Role::Button, "More");
    assert_eq!(more.accesskit_node().toggled(), None);
}

/// The series' second season, which the tests below give an episode of its own.
const SEASON_2: &str = "4a64cab37fa47954742340981c2d7064";

/// The series' fixtures, with one episode of Season 2 so the grid can switch seasons.
fn two_seasons_server() -> FixtureServer {
    let server = series_server();
    let mut episodes: serde_json::Value = fixture_json("episodes");
    let mut second: serde_json::Value = episodes["Items"][0].clone();
    second["Id"] = serde_json::json!("season-two-episode");
    second["Name"] = serde_json::json!("Test Show S02E01");
    second["IndexNumber"] = serde_json::json!(1);
    second["ParentIndexNumber"] = serde_json::json!(2);
    second["SeasonId"] = serde_json::json!(SEASON_2);
    second["UserData"] = serde_json::json!({ "Played": false, "PlaybackPositionTicks": 0 });
    episodes["Items"].as_array_mut().expect("the episodes").push(second);
    server.json_value_now("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes", &episodes);
    server
}

/// A show's page lays its episodes out as a grid, three across at the app's 1000-point window,
/// with the episode to play next carrying the play disc. Clicking another season's poster
/// switches the grid to that season, in place rather than to another page.
#[test]
fn a_season_poster_switches_the_grid_in_place() {
    let _config = ConfigDir::new("item-season-line");
    let server = two_seasons_server();
    let mut ui = series_harness(&server);
    ui.step_until("the first season's episodes", |harness| {
        harness.query_all_by_label_contains("S01E02").next().is_some()
    });

    // Three cards share the window's width, so they sit on one row, and the grid starts 24
    // points under the season line (whose poster is 64 wide).
    let harness = ui.harness();
    let poster = harness.get_by_role_and_label(Role::Button, "Season 1").rect();
    let row = ["S01E01", "S01E02", "S01E03"].map(|label| {
        harness
            .query_all_by_label_contains(label)
            .next()
            .unwrap_or_else(|| panic!("{label}"))
            .rect()
    });
    assert!(
        (poster.width() - 64.).abs() < 1.,
        "a season poster is 64 wide: {poster:?}"
    );
    assert!(
        (row[0].top() - (poster.bottom() + 24.)).abs() < 1.,
        "the grid starts under the season line: {poster:?}, {:?}",
        row[0]
    );
    assert!(
        (row[0].top() - row[1].top()).abs() < 1. && (row[1].top() - row[2].top()).abs() < 1.,
        "three cards across: {row:?}"
    );
    // The next episode to play has its disc; the watched first one doesn't.
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Play 2. Test Show S01E02")
            .is_some(),
        "the next episode carries the play disc"
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Play 1. Test Show S01E01")
            .is_none(),
        "a watched episode has no disc"
    );

    let season = ui.harness().get_by_role_and_label(Role::Button, "Season 2");
    assert_eq!(season.accesskit_node().toggled(), Some(Toggled::False));
    let at = season.rect().center();
    ui.click_at(at);
    ui.step_until("the second season's episode", |harness| {
        harness.query_all_by_label_contains("S02E01").next().is_some()
    });
    let harness = ui.harness();
    assert!(
        harness.query_all_by_label_contains("S01E01").next().is_none(),
        "the first season's cards are gone"
    );
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Button, "Season 2")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True),
        "the open season is marked"
    );
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Button, "Season 1")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
    assert!(
        ui.state().nav.is_empty(),
        "a season opens in place: {:?}",
        ui.state().nav
    );
}

/// A season's own page is the show's layout with that season open: it leads with the series'
/// name, ringed season and episodes, and its Play is that season's next episode.
#[test]
fn a_seasons_own_page_is_the_show_layout_with_it_open() {
    let _config = ConfigDir::new("item-season-page");
    let server = series_server();
    let seasons: serde_json::Value = fixture_json("seasons");
    let season = seasons["Items"][0].clone();
    server.json_value("GET", "/Items/0173092548b085805d91ffea12e3fb36", &season);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(
            Route::Item {
                id: "0173092548b085805d91ffea12e3fb36".into(),
                name: "Season 1".into(),
            },
            cx,
        )
    });
    ui.step_until("the season's episodes", |harness| {
        harness.query_all_by_label_contains("S01E02").next().is_some()
    });
    let harness = ui.harness();
    // The hero is the series': its name, and Play of the season's next episode.
    assert!(harness.query_by_label("Test Show").is_some(), "the show's name leads");
    assert!(
        harness.query_by_role_and_label(Role::Button, "Play S1:E2").is_some(),
        "Play is the season's next episode"
    );
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Button, "Season 1")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True),
        "the page's own season is open"
    );
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Button, "Season 2")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
}

/// The season line's *Mark watched* marks the open season watched on the server.
#[test]
fn mark_watched_marks_the_open_season() {
    let _config = ConfigDir::new("item-season-mark");
    let server = series_server();
    server.status("POST", "/UserPlayedItems/0173092548b085805d91ffea12e3fb36", 204);
    let mut ui = series_harness(&server);
    ui.step_until("the season line", |harness| {
        harness.query_by_role_and_label(Role::Button, "Mark watched").is_some()
    });
    let mark = ui.harness().get_by_role_and_label(Role::Button, "Mark watched");
    assert!(mark.rect().is_positive());
    let at = mark.rect().center();
    ui.click_at(at);
    ui.step_until("the season marked watched", |_| {
        server.requests("POST", "/UserPlayedItems/0173092548b085805d91ffea12e3fb36") == 1
    });
}

/// The playlist the tests make up from the fixtures' episodes.
const PLAYLIST: &str = "5a1e7c0ffee0000000000000000000aa";

/// A playlist's ↑ ↓ ✕ show only on the row the cursor (or the pointer) is on, and Up is
/// disabled on the first row.
#[test]
fn a_playlists_handles_show_on_the_active_row() {
    let _config = ConfigDir::new("item-playlist-handles");
    let server = FixtureServer::start();
    let playlist = serde_json::json!({ "Id": PLAYLIST, "Name": "Watchlist", "Type": "Playlist" });
    server.json_value("GET", "/Items/5a1e7c0ffee0000000000000000000aa", &playlist);
    let mut entries: serde_json::Value = fixture_json("episodes");
    for entry in entries["Items"].as_array_mut().expect("episodes") {
        entry["PlaylistItemId"] = entry["Id"].clone();
    }
    server.json_value("GET", "/Playlists/5a1e7c0ffee0000000000000000000aa/Items", &entries);
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: PLAYLIST.to_owned(),
                name: "Watchlist".to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the playlist's rows", |harness| {
        harness.query_by_label("Playlist").is_some()
    });
    let removes =
        |harness: &Harness<'static, PageRun>| harness.query_all_by_label("Remove from playlist (Delete)").count();
    assert_eq!(removes(ui.harness()), 0, "no handles before a row is active");

    // The first Tab shows the cursor on the actions; the second moves it to the first entry.
    ui.press(Key::Tab);
    ui.press(Key::Tab);
    ui.step();
    assert_eq!(removes(ui.harness()), 1, "the cursor's row has its handles");
    let up = ui.harness().get_by_label("Move up (Alt+Up)");
    assert!(up.accesskit_node().is_disabled(), "the first entry can't move up");

    ui.press(Key::ArrowDown);
    ui.step();
    assert_eq!(removes(ui.harness()), 1, "the handles moved with the cursor");
    let up = ui.harness().get_by_label("Move up (Alt+Up)");
    assert!(!up.accesskit_node().is_disabled());
}

/// A second movie, opened from the first's "More like this".
const SIMILAR: &str = "18ddcc3c7d2f6d5ba8a24b0e8a0e5c11";
const SIMILAR_ROUTE: &str = "/Items/18ddcc3c7d2f6d5ba8a24b0e8a0e5c11";

/// A mocked server with a movie, one similar movie and that movie's own page.
fn similar_server() -> FixtureServer {
    let server = FixtureServer::start();
    let movie: serde_json::Value = fixture_json("item_movie");
    let mut similar = movie.clone();
    similar["Id"] = SIMILAR.into();
    similar["Name"] = "The Similar One".into();
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    server.json_value(
        "GET",
        "/Items/d265861eae31cee1d44b13adac305eac/Similar",
        &serde_json::json!({ "Items": [similar], "TotalRecordCount": 1, "StartIndex": 0 }),
    );
    server.json_value("GET", SIMILAR_ROUTE, &similar);
    server
}

/// The movie's page with its similar card in view, the keyboard's cursor having scrolled it there
/// (the shelf starts below the fold), and where that card is.
fn page_with_similar_card(server: &FixtureServer) -> (PageHarness, egui::Pos2) {
    let mut ui = PageHarness::new(session(server), |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name: "Movie".to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the similar card", |harness| {
        harness
            .query_by_role_and_label(Role::Button, "The Similar One")
            .is_some()
    });
    for _ in 0..16 {
        ui.press(Key::Tab);
    }
    for _ in 0..60 {
        ui.step();
    }
    let window = ui.harness().ctx.input(|input| input.viewport_rect());
    let card = ui
        .harness()
        .get_by_role_and_label(Role::Button, "The Similar One")
        .rect();
    assert!(window.contains_rect(card), "{card:?} is outside {window:?}");
    (ui, card.center())
}

/// A film's page on a desktop has its chapters, then its cast and More like this (the spec's
/// order); a phone has the chapters first too. The window is tall enough to show every shelf,
/// since an off-screen label's rectangle says nothing about where it was laid out.
#[test]
fn a_films_shelves_follow_the_layouts_order() {
    let _config = ConfigDir::new("item-shelf-order");
    let server = similar_server();
    let open = |cx: &mut crate::views::PageCx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name: "Movie".to_owned(),
            },
            cx,
        )
    };
    let order = |harness: &Harness<'static, PageRun>| -> Vec<f32> {
        ["Cast & crew", "More like this", "Chapters"]
            .iter()
            .map(|label| harness.get_by_role_and_label(Role::Label, label).rect().top())
            .collect()
    };

    let mut desktop = PageHarness::sized(egui::vec2(1000., 1600.), session(&server), open);
    desktop.step_until("the film's shelves", |harness| {
        harness.query_by_role_and_label(Role::Label, "More like this").is_some()
    });
    let [cast, similar, chapters] = order(desktop.harness())[..] else {
        panic!("three shelves");
    };
    assert!(chapters < cast, "the chapters above the cast: {chapters} and {cast}");
    assert!(cast < similar, "the cast above More like this: {cast} and {similar}");

    let mut phone = PageHarness::compact(egui::vec2(369., 760.), session(&server), open);
    phone.step_until("the film's shelves", |harness| {
        harness.query_by_role_and_label(Role::Label, "Chapters").is_some()
    });
    let [cast, similar, chapters] = order(phone.harness())[..] else {
        panic!("three shelves");
    };
    assert!(
        chapters < similar,
        "a phone has the chapters first: {chapters} and {similar}"
    );
    assert!(chapters < cast, "and above the cast: {chapters} and {cast}");
}

/// A page for [`SIMILAR`], whose load was already started from its card.
fn page_after_hover(server: &FixtureServer) -> PageHarness {
    PageHarness::new(session(server), |cx| {
        let client = cx.services.session.client.clone();
        let user_data = cx.services.user_data;
        cx.services.prefetch.start_now(SIMILAR, cx.ctx, &client, user_data);
        crate::views::open(
            Route::Item {
                id: SIMILAR.to_owned(),
                name: "The Similar One".to_owned(),
            },
            cx,
        )
    })
}

/// Resting on a card loads its page ahead of the click.
#[test]
fn resting_on_a_card_loads_its_page() {
    let _config = ConfigDir::new("item-hover-load");
    let server = similar_server();
    let (mut ui, card) = page_with_similar_card(&server);
    ui.harness_mut().hover_at(card);
    ui.step_until("the card's page to start loading", |_| {
        server.requests("GET", SIMILAR_ROUTE) == 1
    });
}

/// A pointer that only crosses a card costs the server nothing.
#[test]
fn crossing_a_card_loads_nothing() {
    let _config = ConfigDir::new("item-hover-cross");
    let server = similar_server();
    let (mut ui, card) = page_with_similar_card(&server);
    ui.harness_mut().hover_at(card);
    ui.step();
    ui.harness_mut().hover_at(egui::pos2(1., 1.));
    ui.step();
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_millis(300) {
        ui.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(server.requests("GET", SIMILAR_ROUTE), 0);
}

/// A page opened while its load is held takes it over rather than asking again.
#[test]
fn a_page_takes_over_the_load_its_card_started() {
    let _config = ConfigDir::new("item-hover-open");
    let server = similar_server();
    let mut ui = page_after_hover(&server);
    ui.step_until("the page", |harness| {
        harness.query_by_label_contains("The Similar One").is_some()
    });
    assert_eq!(server.requests("GET", SIMILAR_ROUTE), 1);
}

/// A held load that failed isn't the page's answer: it asks once more before showing the error.
#[test]
fn a_failed_load_is_asked_again_by_the_page() {
    let _config = ConfigDir::new("item-hover-failed");
    let server = FixtureServer::start();
    server.status("GET", SIMILAR_ROUTE, 500);
    let mut ui = page_after_hover(&server);
    ui.step_until("the failure shown", |harness| {
        harness.query_by_label_contains("Retry").is_some()
    });
    assert_eq!(server.requests("GET", SIMILAR_ROUTE), 2);
}

/// *Play from here* on a playlist's entry plays it and queues the entries after it.
#[test]
fn play_from_here_queues_the_rest_of_the_playlist() {
    let _config = ConfigDir::new("item-play-from-here");
    let server = FixtureServer::start();
    let playlist = serde_json::json!({ "Id": PLAYLIST, "Name": "Watchlist", "Type": "Playlist" });
    server.json_value("GET", "/Items/5a1e7c0ffee0000000000000000000aa", &playlist);
    let mut entries: serde_json::Value = fixture_json("episodes");
    for entry in entries["Items"].as_array_mut().expect("episodes") {
        entry["PlaylistItemId"] = entry["Id"].clone();
    }
    let ids: Vec<String> = entries["Items"]
        .as_array()
        .expect("episodes")
        .iter()
        .map(|entry| entry["Id"].as_str().expect("an id").to_owned())
        .collect();
    server.json_value("GET", "/Playlists/5a1e7c0ffee0000000000000000000aa/Items", &entries);
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: PLAYLIST.to_owned(),
                name: "Watchlist".to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the playlist's rows", |harness| {
        harness.query_by_label("Playlist").is_some()
    });

    // The second entry's menu has it; the queue is what comes after.
    ui.harness()
        .query_all_by_label_contains("Test Show S01E02")
        .next()
        .expect("the second entry")
        .click_secondary();
    for _ in 0..3 {
        ui.step();
    }
    let rows: Vec<String> = ui
        .harness()
        .query_all_by_role(Role::MenuItem)
        .filter_map(|node| node.accesskit_node().label())
        .collect();
    assert!(rows.iter().any(|row| row == "Play from here"), "{rows:?}");
    ui.harness()
        .get_by_role_and_label(Role::MenuItem, "Play from here")
        .click();
    for _ in 0..3 {
        ui.step();
    }
    let queued: Vec<&str> = ui
        .state()
        .services()
        .playback
        .queued()
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(queued, [ids[2].as_str()]);
}

/// A season's own page opens its series' season line with that season open. Choosing another
/// season there fetches *that* season's episodes (under the series' id, not the season's) and
/// keeps it open, rather than the page resetting to its own each frame.
#[test]
fn switching_seasons_on_a_seasons_page_shows_that_seasons_episodes() {
    let _config = ConfigDir::new("item-season-switch");
    const SEASON_1: &str = "0173092548b085805d91ffea12e3fb36";
    const SEASON_2: &str = "4a64cab37fa47954742340981c2d7064";
    let server = FixtureServer::start();
    let seasons: serde_json::Value = fixture_json("seasons");
    let season1 = seasons["Items"][0].clone();
    let season2 = seasons["Items"][1].clone();
    server.json_value(
        "GET",
        "/Items/129db440ee6554a42e5d8f1350516bab",
        &fixture_json::<serde_json::Value>("item_series"),
    );
    server.json_value("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", &seasons);
    let episodes: serde_json::Value = fixture_json("episodes");
    server.json_value_for_query(
        "GET",
        "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes",
        "seasonId",
        SEASON_1,
        &episodes,
    );
    let mut second = episodes["Items"][0].clone();
    second["Id"] = serde_json::json!("second-season-episode");
    second["SeasonId"] = serde_json::json!(SEASON_2);
    second["Name"] = serde_json::json!("Test Show S02E01");
    second["IndexNumber"] = serde_json::json!(1);
    second["ParentIndexNumber"] = serde_json::json!(2);
    let second_season = serde_json::json!({
        "Items": [second],
        "TotalRecordCount": 1,
        "StartIndex": 0
    });
    server.json_value_for_query(
        "GET",
        "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes",
        "seasonId",
        SEASON_2,
        &second_season,
    );
    server.json_value("GET", "/Items", &fixture_json::<serde_json::Value>("items_movies"));
    server.json_value("GET", "/Items/0173092548b085805d91ffea12e3fb36", &season1);
    server.json_value("GET", "/Items/4a64cab37fa47954742340981c2d7064", &season2);

    let name = season1["Name"].as_str().unwrap_or_default().to_owned();
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: SEASON_1.to_owned(),
                name,
            },
            cx,
        )
    });
    ui.step_until("the season line", |harness| {
        harness.query_by_label_contains("S01E01").is_some()
    });

    ui.harness().get_by_role_and_label(Role::Button, "Season 2").click();
    ui.step_until("the second season's episode", |harness| {
        harness.query_by_label_contains("S02E01").is_some()
    });
    let harness = ui.harness();
    assert!(
        harness.query_by_label_contains("S01E01").is_none(),
        "the first season's episodes are gone"
    );
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Button, "Season 2")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True),
        "the chosen season stays open"
    );
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Button, "Season 1")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
    assert!(
        server
            .queries("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes")
            .iter()
            .any(|query| query.contains(&format!("seasonId={SEASON_2}"))),
        "the second season's request used the series' id"
    );
}

/// Returning to the page's own season drops the sibling's request and the answer it was still
/// waiting for: the page keeps showing its own episodes, however late the other season's arrive.
#[test]
fn returning_to_the_pages_own_season_drops_the_siblings_answer() {
    let _config = ConfigDir::new("item-season-return");
    const SEASON_1: &str = "0173092548b085805d91ffea12e3fb36";
    const SEASON_2: &str = "4a64cab37fa47954742340981c2d7064";
    let server = FixtureServer::start();
    let seasons: serde_json::Value = fixture_json("seasons");
    let season1 = seasons["Items"][0].clone();
    let season2 = seasons["Items"][1].clone();
    server.json_value(
        "GET",
        "/Items/129db440ee6554a42e5d8f1350516bab",
        &fixture_json::<serde_json::Value>("item_series"),
    );
    server.json_value("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", &seasons);
    let episodes: serde_json::Value = fixture_json("episodes");
    server.json_value_for_query(
        "GET",
        "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes",
        "seasonId",
        SEASON_1,
        &episodes,
    );
    let mut second = episodes["Items"][0].clone();
    second["Id"] = serde_json::json!("second-season-episode");
    second["Name"] = serde_json::json!("Test Show S02E01");
    second["IndexNumber"] = serde_json::json!(1);
    second["ParentIndexNumber"] = serde_json::json!(2);
    second["SeasonId"] = serde_json::json!(SEASON_2);
    // Still on its way as the reader goes back to the page's own season.
    server.json_value_for_query_after(
        "GET",
        "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes",
        "seasonId",
        SEASON_2,
        &serde_json::json!({ "Items": [second], "TotalRecordCount": 1, "StartIndex": 0 }),
        std::time::Duration::from_millis(400),
    );
    server.json_value("GET", "/Items/0173092548b085805d91ffea12e3fb36", &season1);
    server.json_value("GET", "/Items/4a64cab37fa47954742340981c2d7064", &season2);

    let name = season1["Name"].as_str().unwrap_or_default().to_owned();
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: SEASON_1.to_owned(),
                name,
            },
            cx,
        )
    });
    ui.step_until("the page's own episodes", |harness| {
        harness.query_by_label_contains("S01E01").is_some()
    });

    ui.harness().get_by_role_and_label(Role::Button, "Season 2").click();
    ui.step();
    // Back to its own season before the other season's episodes arrive.
    ui.harness().get_by_role_and_label(Role::Button, "Season 1").click();
    for _ in 0..40 {
        ui.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        ui.harness().query_by_label_contains("S01E01").is_some(),
        "the page's own episodes are still there"
    );
    assert!(
        ui.harness().query_by_label_contains("S02E01").is_none(),
        "the late answer didn't take over the page"
    );
}

/// A long name wraps or ends in an ellipsis inside a narrow window rather than running past it:
/// the hero's name keeps inside the page's 40-point margin either side.
#[test]
fn a_long_name_stays_inside_a_narrow_window() {
    let _config = ConfigDir::new("item-long-name");
    let server = FixtureServer::start();
    let mut movie: serde_json::Value = fixture_json("item_movie");
    let long = "A Very Long Film Title That Keeps Going And Going And Going Without End";
    movie["Name"] = serde_json::json!(long);
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let mut ui = PageHarness::sized(egui::vec2(620., 700.), session(&server), |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name: long.to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the hero's name", |harness| harness.query_by_label(long).is_some());
    let name = ui.harness().get_by_label(long).rect();
    assert!(
        name.right() <= 620. - 40. + 0.5,
        "the name ends inside the margin: {}",
        name.right()
    );
}

/// A music video's page in Spotlight: every item kind heads with the hero, its genres in the meta
/// line, rather than the classic desktop header.
#[test]
fn a_music_videos_page_heads_with_spotlights_hero() {
    let _config = ConfigDir::new("item-music-video");
    let server = FixtureServer::start();
    let video = serde_json::json!({
        "Id": "music-video-1",
        "Name": "Thriller",
        "Type": "MusicVideo",
        "ProductionYear": 1983,
        "RunTimeTicks": 7800000000_i64,
        "Genres": ["Pop"],
        "MediaSources": [{ "Id": "source", "Container": "mkv", "MediaStreams": [] }],
    });
    server.json_value("GET", "/Items/music-video-1", &video);
    server.json_value(
        "GET",
        "/Items",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(
            Route::Item {
                id: "music-video-1".to_owned(),
                name: "Thriller".to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the hero's meta line", |harness| {
        harness.query_all_by_label_contains("Pop").next().is_some()
    });
    assert!(
        ui.harness().query_by_role_and_label(Role::Label, "Thriller").is_some(),
        "the hero's name, as the classic header had it"
    );
}

/// A season whose episodes come back empty says none, not the season DTO's stale counts.
#[test]
fn an_empty_season_says_no_episodes_rather_than_its_stale_count() {
    let _config = ConfigDir::new("item-season-empty");
    const SEASON: &str = "0173092548b085805d91ffea12e3fb36";
    let server = FixtureServer::start();
    let seasons: serde_json::Value = fixture_json("seasons");
    let mut season = seasons["Items"][0].clone();
    season["ChildCount"] = serde_json::json!(19);
    season["RunTimeTicks"] = serde_json::json!(28_080_000_000_i64);
    season["UserData"] = serde_json::json!({ "UnplayedItemCount": 18, "PlayedPercentage": 5.0 });
    server.json_value("GET", "/Items/0173092548b085805d91ffea12e3fb36", &season);
    server.json_value(
        "GET",
        "/Items/129db440ee6554a42e5d8f1350516bab",
        &fixture_json::<serde_json::Value>("item_series"),
    );
    server.json_value("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", &seasons);
    server.json_value_for_query(
        "GET",
        "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes",
        "seasonId",
        SEASON,
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }),
    );
    server.json_value(
        "GET",
        "/Items",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(
            Route::Item {
                id: SEASON.to_owned(),
                name: "Season 1".to_owned(),
            },
            cx,
        )
    });
    ui.step_until("the season's facts", |harness| {
        harness.query_by_label_contains("0 episodes").is_some()
    });
    let facts = ui
        .harness()
        .get_by_label_contains("0 episodes")
        .accesskit_node()
        .value()
        .unwrap_or_default();
    assert!(facts.contains("0 episodes"), "{facts}");
    assert!(!facts.contains("19 episodes"), "{facts}");
    assert!(!facts.contains("18 to watch"), "{facts}");
    // Nothing was watched and nothing is left to watch, so the line says neither.
    assert!(!facts.contains("Watched"), "{facts}");
    assert!(!facts.contains("to watch"), "{facts}");
}

/// A season's page leads with its series on both layouts: its name and its seasons' shelf are
/// the same whether the window is a phone's or a desktop's.
#[test]
fn a_seasons_page_leads_with_its_series_on_both_layouts() {
    const SEASON: &str = "0173092548b085805d91ffea12e3fb36";
    let _config = ConfigDir::new("item-season-rotate");
    let server = series_server();
    let seasons: serde_json::Value = fixture_json("seasons");
    let season = seasons["Items"][0].clone();
    server.json_value("GET", "/Items/0173092548b085805d91ffea12e3fb36", &season);
    let mut ui = PageHarness::compact(egui::vec2(400., 700.), session(&server), |cx| {
        crate::views::open(
            Route::Item {
                id: SEASON.into(),
                name: "Season 1".into(),
            },
            cx,
        )
    });
    ui.step_until("the season's shelf", |harness| {
        harness.query_by_role_and_label(Role::Button, "Season 2").is_some()
    });
    assert!(
        ui.harness().query_by_label("Test Show").is_some(),
        "a phone's season page leads with its series too"
    );

    crate::layout::set_touch(&ui.harness().ctx, false);
    ui.step();
    ui.step_until("the season line", |harness| {
        harness.query_by_role_and_label(Role::Button, "Season 2").is_some()
    });
    assert!(
        ui.harness().query_by_label("Test Show").is_some(),
        "the hero is the series'"
    );
}

/// The desktop's Download uses the version the page shows: the request names that media source
/// rather than leaving the server to negotiate.
#[test]
fn the_desktop_download_takes_the_version_the_page_shows() {
    let _config = ConfigDir::new("item-download-version");
    let server = FixtureServer::start();
    let movie: serde_json::Value = fixture_json("item_movie");
    let shown = movie["MediaSources"][0]["Id"].clone();
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    server.json_value(
        "POST",
        "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo",
        &serde_json::json!({ "MediaSources": [movie["MediaSources"][0].clone()] }),
    );
    let name = movie["Name"].as_str().unwrap_or_default().to_owned();
    let mut ui = PageHarness::new(session(&server), move |cx| {
        crate::views::open(
            Route::Item {
                id: MOVIE.to_owned(),
                name,
            },
            cx,
        )
    });
    ui.step_until("the Download action", |harness| {
        harness.query_by_role_and_label(Role::Button, "Download").is_some()
    });
    ui.harness().get_by_role_and_label(Role::Button, "Download").click();
    ui.step_until("the download's negotiation", |_| {
        server.requests("POST", "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo") == 1
    });
    let bodies = server.bodies("POST", "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo");
    assert!(
        bodies.iter().any(|body| body["MediaSourceId"] == shown),
        "the version the page shows is the one downloaded: {bodies:?}"
    );
}
