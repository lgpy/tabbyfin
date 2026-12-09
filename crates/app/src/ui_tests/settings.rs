//! The Settings page by keyboard and pointer: a switch saves what it's flipped to, a setting
//! off its default has an undo button that puts it back, the appearance pickers step through a
//! list and save the choice, the page's search field filters the rows, and the server's
//! settings load from the user's configuration and save back to it.

use rune::{Key, Mods};

use crate::config::{Config, ThemePreference};
use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

/// The server's side of the page: the user as `authenticate.json` has them, the server's
/// languages, and a configuration update that's accepted.
fn serve_the_users_settings(server: &FixtureServer) {
    let auth: serde_json::Value = fixture_json("authenticate");
    server.json_value("GET", "/Users/Me", &auth["User"]);
    server.json("GET", "/Localization/Cultures", "cultures");
    server.status("POST", "/Users/Configuration", 204);
}

/// Settings open (the page pushes as the account menu's row does), its sections drawn.
fn open_settings(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.push(Route::Settings);
    h.wait_for_role_label("button", "Playback");
    h
}

fn undo_count(h: &AppHarness) -> usize {
    // The undo buttons' names are "Back to the default: <the default's name>".
    h.count_label_contains("Back to the default")
}

/// A setting off its default has an undo button, and the button leaves its key out of the file
/// again, so the default applies; a setting on its default has none. A flag is a switch that
/// saves what it's flipped to.
#[test]
fn a_switch_saves_and_the_undo_button_resets_it() {
    let _config = ConfigDir::new("settings-reset");
    let mut config = Config::load();
    config.theme = ThemePreference::Light;
    config.save().unwrap();
    let server = FixtureServer::start();
    let mut h = open_settings(&server);

    // (The harness config also sets the update check off, which is off its default too,
    // so undo counts are relative from here.)
    let undos = undo_count(&h);
    assert!(undos >= 1, "the theme's undo is there");
    h.click_label_contains("Back to the default");
    assert_eq!(Config::load().theme, ThemePreference::System, "the theme reset saved");
    h.step_until("the theme's undo gone", |h| undo_count(h) == undos - 1);

    // The Animations switch: on by default, flips off and saves, and its undo drops the key.
    assert!(h.has_state("switch", "Animations", "checked"), "on by default");
    let undos_before = undo_count(&h);
    h.click_role_label("switch", "Animations");
    h.frames(3);
    assert_eq!(Config::load().animations, Some(false));
    assert!(h.has_state("switch", "Animations", "unchecked"));
    let undos = undo_count(&h);
    assert_eq!(undos, undos_before + 1, "the switch's undo appeared");
    h.click_label_contains("Back to the default");
    assert_eq!(Config::load().animations, None);
    h.step_until("the switch's undo gone", |h| undo_count(h) == undos - 1);
    assert!(h.has_state("switch", "Animations", "checked"), "on, the default");
}

/// The account is one row naming the user and where they're signed in.
#[test]
fn the_account_row_names_the_user() {
    let _config = ConfigDir::new("settings-account");
    let server = FixtureServer::start();
    let mut h = open_settings(&server);
    h.click_role_label("button", "Account");
    h.step_until("the account row", |h| h.has_label_contains("Signed in as dev on "));
}

/// A picker opens its list to a click, and picking a choice saves it to the config.
#[test]
fn a_picker_opens_its_list_and_the_choice_saves() {
    let _config = ConfigDir::new("settings-picker-pick");
    let server = FixtureServer::start();
    let mut h = open_settings(&server);

    h.click_role_label("combo-box", "Theme");
    h.wait_for_role_label("menu-item", "Dark");
    h.click_role_label("menu-item", "Dark");
    h.step_until("the theme saved", |_| Config::load().theme == ThemePreference::Dark);
    assert_eq!(Config::load().theme, ThemePreference::Dark);
}

/// The page's search field filters the rows it finds: searching "subtitle" hides Theme and
/// shows the subtitle rows from both sides; clearing it shows every section again.
#[test]
fn the_pages_search_field_filters_the_rows() {
    let _config = ConfigDir::new("settings-search-filter");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut h = open_settings(&server);

    h.click_key("settings_search");
    h.step_until("the field focused", |h| h.element_focused("settings_search"));
    h.type_text("subtitle");
    h.step_until("the subtitle rows", |h| {
        h.has_label("Subtitle mode") && !h.has_label("Theme")
    });
    assert!(h.has_label("Colour"), "the device's subtitles");

    for _ in 0.."subtitle".len() {
        h.backspace();
    }
    h.step_until("every row again", |h| {
        h.has_label("Theme") && h.has_label("Subtitle mode")
    });
}

/// A searched server setting saves to the server, with the rest of the user's configuration
/// as it was.
#[test]
fn a_searched_server_setting_saves_to_the_server() {
    let _config = ConfigDir::new("settings-server");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut h = open_settings(&server);

    // "smart" is on the subtitle mode's description only, so its row is the one left.
    h.click_key("settings_search");
    h.step_until("the field focused", |h| h.element_focused("settings_search"));
    h.type_text("smart");
    h.step_until("the subtitle mode", |h| {
        h.has_label("Subtitle mode") && !h.has_label("Theme")
    });

    h.click_role_label("combo-box", "Subtitle mode");
    h.wait_for_role_label("menu-item", "Smart");
    h.click_role_label("menu-item", "Smart");
    h.step_until("the saved configuration", |_| {
        !server.bodies("POST", "/Users/Configuration").is_empty()
    });
    let saved = server.bodies("POST", "/Users/Configuration");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["SubtitleMode"], "Smart");
    // What the page doesn't show goes back as the server had it.
    assert_eq!(saved[0]["CastReceiverId"], "F007D354");
    assert_eq!(saved[0]["HidePlayedInLatest"], true);
    // The device's config is untouched.
    assert_eq!(Config::load().theme, ThemePreference::System);
}

/// Ctrl+F focuses the settings search field from the shell (and opens no results page).
#[test]
fn ctrl_f_focuses_the_settings_search_field() {
    let _config = ConfigDir::new("settings-ctrl-f");
    let server = FixtureServer::start();
    let mut h = open_settings(&server);

    h.press_mods(
        Mods {
            ctrl: true,
            cmd: true,
            ..Mods::default()
        },
        Key::Command('f'),
    );
    h.step_until("the field focused", |h| h.element_focused("settings_search"));
    assert!(h.has_label("Back"), "still on Settings");
}
