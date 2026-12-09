//! The subtitle search dialog over a real item page: its result rows, language picker,
//! empty and failing searches, a download that hands the item back, and who is offered the
//! search at all (the item page's More menu, only with the subtitle-management permission).
//!
//! Ported from the egui suite's subtitle_search.rs. Two egui-only mechanics do not
//! translate and are replaced, not copied: the dialog is no longer a standalone page the
//! harness can host (it is drawn by the item page, which drives it here), and its language
//! picker is not a Tab stop in Rune (widgets::select is opened by a press and its kit
//! listbox takes Rune's modal keys), so the picker tests assert the click-and-pick path instead of
//! egui focus behaviour. The Finished::Added(sources) hand-back is likewise asserted at
//! its item-page equivalent: the dialog closes, the page reloads and the added toast shows.

use jellyfin::models::UserPolicy;
use serde_json::{Value, json};

use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

const MOVIE: &str = "d265861eae31cee1d44b13adac305eac";
const ITEM: &str = "/Items/d265861eae31cee1d44b13adac305eac";
const CULTURES: &str = "/Localization/Cultures";
const SEARCH_ENG: &str = "/Items/d265861eae31cee1d44b13adac305eac/RemoteSearch/Subtitles/eng";
const SEARCH_POR: &str = "/Items/d265861eae31cee1d44b13adac305eac/RemoteSearch/Subtitles/por";
const DOWNLOAD_EXACT: &str = "/Items/d265861eae31cee1d44b13adac305eac/RemoteSearch/Subtitles/b%2F1";
const EXACT_ROW: &str = "Big.Buck.Bunny.1080p, Exact match \u{b7} Open Subtitles \u{b7} ASS \u{b7} 1,200 downloads";

fn server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", CULTURES, "cultures");
    server
}

/// The fixture movie served at ITEM.
fn with_movie(server: &FixtureServer) {
    let movie: Value = fixture_json("item_movie");
    server.json_value("GET", ITEM, &movie);
}

/// A movie item with externals external subtitle streams: what the download reads back.
fn item_with_externals(externals: usize) -> Value {
    json!({
        "Id": MOVIE, "Name": "Test Movie (2024)", "Type": "Movie",
        "MediaSources": [{
            "Id": "s1",
            // A video stream first, so the page still renders the item as served.
            "MediaStreams": std::iter::once(json!({ "Index": 0, "Type": "Video", "Codec": "h264" }))
                .chain((0..externals).map(|index| json!({
                    "Index": index as i32 + 1, "Type": "Subtitle", "IsExternal": true,
                    "Path": format!("m.{index}.srt"),
                })))
                .collect::<Vec<_>>(),
        }],
    })
}

/// The movie's page, signed in with (allowed) or without the subtitle-management
/// permission. The caller mocks what the page and dialog need first.
fn movie_page(server: &FixtureServer, allowed: bool) -> AppHarness {
    let mut h = if allowed {
        AppHarness::signed_in_as(server, |session| {
            session.user.policy = Some(UserPolicy {
                enable_subtitle_management: true,
            });
        })
    } else {
        AppHarness::signed_in(server)
    };
    h.push(Route::Item {
        id: MOVIE.into(),
        name: "Test Movie (2024)".into(),
    });
    h.wait_for_role_label("button", "More");
    h
}

/// More's search entry picked: the dialog up over the page.
fn open_search(h: &mut AppHarness) {
    h.click_role_label("button", "More");
    h.wait_for_role_label("menu-item", "Search for subtitles\u{2026}");
    h.click_role_label("menu-item", "Search for subtitles\u{2026}");
}

fn results() -> Value {
    json!([
        { "Id": "a", "Name": "Big.Buck.Bunny.720p", "ProviderName": "Open Subtitles", "Format": "srt",
          "DownloadCount": 40, "IsHashMatch": false },
        { "Id": "b/1", "Name": "Big.Buck.Bunny.1080p", "ProviderName": "Open Subtitles", "Format": "ass",
          "DownloadCount": 1200, "IsHashMatch": true },
        { "Id": "c", "Name": "bunny", "ProviderName": null, "Format": null, "CommunityRating": 7.5 },
    ])
}

/// Each result is a row with its provider, format and popularity, and a hash match, which is
/// made for this very file, comes first and says so.
#[test]
fn results_are_rows_with_their_details_and_exact_matches_first() {
    let _config = ConfigDir::new("subtitle-search-rows");
    let server = server();
    with_movie(&server);
    server.json_value("GET", SEARCH_ENG, &results());
    let mut h = movie_page(&server, true);
    open_search(&mut h);
    h.wait_for_label_contains("Big.Buck.Bunny.1080p");

    let rows: Vec<String> = h
        .labels("button")
        .into_iter()
        .filter(|label| label.contains("Bunny") || label.starts_with("bunny"))
        .collect();
    assert_eq!(
        rows,
        [
            EXACT_ROW,
            "Big.Buck.Bunny.720p, Open Subtitles \u{b7} SRT \u{b7} 40 downloads",
            "bunny, Rated 7.5",
        ]
    );
    // The language starts as the interface's, named by the server's list: the combobox is
    // named for the field and carries the language's name as its accessibility value (the
    // kit picker draws that name but hides it from assistive technology).
    assert!(h.has_role_label("combo-box", "Language"), "labels: {:?}", h.all_names());
    h.step_until("English", |h| {
        h.value_of("combo-box", "Language").as_deref() == Some("English")
    });
}

/// Opening the language picker downloads nothing, and picking a language searches in it; a
/// result without details is named by its name alone, not with a trailing comma. (The egui
/// originals drove this by Tab/Enter focus, which Rune's press-opened select has no
/// equivalent for: while the picker's kit listbox is open, Rune's modal keys drive it
/// (the app's key capture stands aside).)
#[test]
fn picking_a_language_searches_in_it() {
    let _config = ConfigDir::new("subtitle-search-language-pick");
    let server = FixtureServer::start();
    with_movie(&server);
    server.json_value(
        "GET",
        CULTURES,
        &json!([
            { "DisplayName": "English", "ThreeLetterISOLanguageName": "eng" },
            { "DisplayName": "Portuguese", "ThreeLetterISOLanguageName": "por" },
        ]),
    );
    server.json_value("GET", SEARCH_ENG, &results());
    server.json_value("GET", SEARCH_POR, &json!([{ "Id": "x", "Name": "Bare.Result" }]));
    let mut h = movie_page(&server, true);
    open_search(&mut h);
    h.wait_for_label_contains("Big.Buck.Bunny.1080p");

    // The cultures answer names the languages; until it lands the picker only
    // carries the code, so wait for the name before opening it.
    h.step_until("English", |h| {
        h.value_of("combo-box", "Language").as_deref() == Some("English")
    });
    h.click_role_label("combo-box", "Language");
    h.wait_for_label("Portuguese");
    assert_eq!(
        server.requests("POST", DOWNLOAD_EXACT),
        0,
        "opening the picker didn't download a result"
    );
    // The kit listbox's rows carry their names for assistive tech, not as tree labels to
    // click, so the choice is made the keyboard way: Downs move the roving highlight to
    // Portuguese (clamped at the last row), Enter picks it.
    h.down();
    h.down();
    h.enter();
    h.step_until("the Portuguese search", |h| h.has_label("Bare.Result"));
    assert_eq!(server.requests("GET", SEARCH_POR), 1);
    assert_eq!(
        h.value_of("combo-box", "Language").as_deref(),
        Some("Portuguese"),
        "the picker shows the new language"
    );
}

/// A search that finds nothing says so in the language searched, and hints at the server
/// having no provider, which it can't tell from an empty answer.
#[test]
fn an_empty_search_says_nothing_was_found() {
    let _config = ConfigDir::new("subtitle-search-empty");
    let server = server();
    with_movie(&server);
    server.json_value("GET", SEARCH_ENG, &json!([]));
    let mut h = movie_page(&server, true);
    open_search(&mut h);
    h.step_until("the answer", |h| h.has_label_contains("No subtitles found in English"));
    assert!(h.has_label_contains("subtitle provider"));
}

/// While the answer is on its way the dialog says it's searching; a refusal and a failing
/// server each get their outcome (the failing one's text comes from the services' error
/// handling, so it is pinned by its absence of results, as in the original).
#[test]
fn the_dialog_shows_that_it_is_searching_and_what_went_wrong() {
    let _config = ConfigDir::new("subtitle-search-errors");
    {
        let server = server();
        with_movie(&server);
        server.json_delayed("GET", SEARCH_ENG, &json!([]), std::time::Duration::from_millis(1500));
        let mut h = movie_page(&server, true);
        open_search(&mut h);
        h.wait_for_label_contains("Searching");
        h.step_until("the answer", |h| !h.has_label_contains("Searching"));
    }

    {
        let server = server();
        with_movie(&server);
        server.status("GET", SEARCH_ENG, 403);
        let mut h = movie_page(&server, true);
        open_search(&mut h);
        h.wait_for_label_contains("Your account isn't allowed to search for subtitles.");
    }
    {
        let server = server();
        with_movie(&server);
        server.status("GET", SEARCH_ENG, 500);
        let mut h = movie_page(&server, true);
        open_search(&mut h);
        h.step_until("the failure", |h| !h.has_label_contains("Searching"));
        assert!(h.has_role_label("combo-box", "Language"), "the dialog stays");
        assert!(!h.has_label_contains("No subtitles found"));
        assert!(!h.has_label_contains("Big.Buck"));
    }
}

/// A click on a result has the server download it, then reads the item again until the new
/// stream is in it; the dialog then closes and the page announces the addition. (The egui
/// original read the Finished::Added(sources) hand-back directly; here the sources reach
/// the page, which reloads the item and toasts.)
#[test]
fn picking_a_result_downloads_it_and_hands_back_the_new_streams() {
    let _config = ConfigDir::new("subtitle-search-download");
    let server = server();
    server.json_value("GET", SEARCH_ENG, &results());
    server.status("POST", DOWNLOAD_EXACT, 204);
    // Read by the page load, then by the download (before, and on a poll before the stream
    // shows up: the page may read the item more than once, so the spare one-answers absorb
    // that); the general answer carries the downloaded stream.
    server.json_once("GET", ITEM, &item_with_externals(0));
    server.json_once("GET", ITEM, &item_with_externals(0));
    server.json_once("GET", ITEM, &item_with_externals(0));
    server.json_value("GET", ITEM, &item_with_externals(1));
    let mut h = movie_page(&server, true);
    open_search(&mut h);
    h.wait_for_label_contains("Big.Buck.Bunny.1080p");

    h.click_role_label("button", EXACT_ROW);
    h.step_until("the download to finish", |h| {
        !h.has_label_contains("Big.Buck.Bunny.1080p")
    });
    assert_eq!(server.requests("POST", DOWNLOAD_EXACT), 1);
    assert!(
        server.requests("GET", ITEM) >= 3,
        "the item was read again for the new stream ({} reads)",
        server.requests("GET", ITEM)
    );
    h.wait_for_label_contains("Subtitle added");
}

/// The item page's More menu lists its search entry for a movie, for users who may manage
/// subtitles only.
#[test]
fn the_item_menu_offers_the_search_only_with_the_permission() {
    let _config = ConfigDir::new("subtitle-search-item-entry");
    let server = server();
    for allowed in [false, true] {
        with_movie(&server);
        let mut h = movie_page(&server, allowed);
        h.click_role_label("button", "More");
        h.wait_for_role_label("menu-item", "Add to playlist\u{2026}");
        assert_eq!(
            h.has_role_label("menu-item", "Search for subtitles\u{2026}"),
            allowed,
            "allowed: {allowed}; labels: {:?}",
            h.labels("menu-item")
        );
    }
}
