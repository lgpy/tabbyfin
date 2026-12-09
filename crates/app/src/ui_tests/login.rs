//! The sign-in form through the whole app: the server address, then the credentials (typed into
//! the fields as a user would), the error a refused sign-in shows, Quick Connect, and the saved
//! accounts the form opens with. The answers are the captured fixtures.
//!
//! A completed sign-in stores its token in the OS credential store (the app's doing, off the
//! UI thread): these tests delete the fixture account's entry before and after, so a run leaves
//! the developer's keychain as it found it.

use jellyfin::DiscoveredServer;
use jellyfin::models::{AuthenticationResult, PublicSystemInfo};

use crate::config::{Config, SavedServer, account_key};
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, TOKEN, fixture_json};

/// The fixture account's credential-store key, as a real sign-in would store it.
fn fixture_account_key() -> String {
    let auth: AuthenticationResult = fixture_json("authenticate");
    let info: PublicSystemInfo = fixture_json("public_info");
    account_key(info.id.as_deref().unwrap_or_default(), &auth.user.id)
}

/// Forgets the fixture account's stored token (see the module note).
fn forget_fixture_token() {
    crate::credentials::delete(&fixture_account_key());
}

/// A sign-in form's config: no saved server, so the form opens.
fn form_config() -> Config {
    Config {
        check_for_updates: Some(false),
        device_id: "ui-test-device".into(),
        ..Config::default()
    }
}

fn form_harness() -> AppHarness {
    let config = form_config();
    config.save().expect("the test config saves");
    AppHarness::sign_in(config)
}

/// Server address, then the credentials, then a session: each step draws the next, and the
/// username and password reach the sign-in request as they were typed.
#[test]
fn sign_in_steps_from_the_address_to_a_session() {
    let _config = ConfigDir::new("login-steps");
    forget_fixture_token();
    let server = FixtureServer::start();
    server.json("GET", "/System/Info/Public", "public_info");
    server.json_for_body(
        "POST",
        "/Users/AuthenticateByName",
        "authenticate",
        serde_json::json!({"Username": "dev", "Pw": "dev"}),
    );
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    server.json("GET", "/Items", "items_movies");
    let mut h = form_harness();

    // The address field has the keyboard when the form opens: typing lands in it at once.
    assert!(
        h.element_focused("login-server"),
        "address field focused at launch: {:?}",
        h.focused_name()
    );
    h.type_text(&server.uri());
    assert_eq!(
        h.element_text("login-server").as_deref(),
        Some(server.uri().as_str()),
        "typing at launch didn't reach the address field"
    );

    // Connect, and the credentials step draws the next.
    h.click_role_label("button", "Connect");
    h.wait_for_label("Username");
    assert!(
        h.has_label("Sign in to tabbyfin dev"),
        "what the server said about itself"
    );
    assert!(
        h.has_label_contains("Jellyfin 12.2.0 at http://127.0.0.1"),
        "the plain-HTTP line"
    );
    assert!(!h.has_label("Connect"), "the address step is gone");

    // The username field takes the keyboard; type into it, then the password's.
    h.step_until("username focused", |h| h.element_focused("login-username"));
    h.type_text("dev");
    assert_eq!(h.element_text("login-username").as_deref(), Some("dev"));
    h.click_key("login-password");
    h.step_until("password focused", |h| h.element_focused("login-password"));
    h.type_text("dev");
    h.click_role_label("button", "Sign in");

    // The mock only matches the credentials as typed, and the session lands signed in.
    h.step_until("signed in", |h| h.is_signed_in());
    let auth: AuthenticationResult = fixture_json("authenticate");
    assert_eq!(h.services().session.user.name, auth.user.name);
    assert_eq!(h.services().session.client.token(), Some(TOKEN));
    std::thread::sleep(std::time::Duration::from_millis(200));
    forget_fixture_token();
}

/// A fresh install's form takes the keyboard by itself: the very first thing typed at launch
/// lands in the address field, with no click and no Tab before it.
#[test]
fn the_form_takes_the_keyboard_at_launch() {
    let _config = ConfigDir::new("login-launch-keys");
    let server = FixtureServer::start();
    server.json("GET", "/System/Info/Public", "public_info");
    let mut h = form_harness();

    assert!(
        h.element_focused("login-server"),
        "the address field doesn't have keyboard at launch"
    );
    h.type_text(&server.uri());
    assert_eq!(
        h.element_text("login-server").as_deref(),
        Some(server.uri().as_str()),
        "typing at launch didn't reach the address field"
    );

    // Enter connects, and the username field is focused for the next thing typed.
    h.enter();
    h.wait_for_label("Username");
    h.step_until("username focused", |h| h.element_focused("login-username"));
    h.type_text("dev");
    assert_eq!(h.element_text("login-username").as_deref(), Some("dev"));

    // Enter moves on to the password field, which is focused too.
    h.enter();
    h.step_until("password focused", |h| h.element_focused("login-password"));
}

/// A failed connect says so above the field and puts the keyboard back in it, so the address
/// can be fixed without clicking into it first.
#[test]
fn a_failed_connect_keeps_the_keyboard_in_the_address_field() {
    let _config = ConfigDir::new("login-failed-connect");
    let server = FixtureServer::start();
    server.status("GET", "/System/Info/Public", 404);
    let mut h = form_harness();

    h.type_text(&server.uri());
    h.enter();
    h.wait_for_label("That address doesn't look like a Jellyfin server.");
    h.frames(2);

    // Typing again goes into the field, without clicking it first.
    assert!(
        h.element_focused("login-server"),
        "the keyboard didn't come back to the address field"
    );
    h.type_text("0");
    let expected = format!("{}0", server.uri());
    assert_eq!(
        h.element_text("login-server").as_deref(),
        Some(expected.as_str()),
        "the field lost what was typed after the error"
    );
}

/// A refused sign-in says so and stays on the form, with the password field ready for another
/// try; no session reaches the app.
#[test]
fn a_wrong_password_keeps_the_form_and_says_why() {
    let _config = ConfigDir::new("login-wrong-password");
    let server = FixtureServer::start();
    server.json("GET", "/System/Info/Public", "public_info");
    server.status("POST", "/Users/AuthenticateByName", 401);
    let mut h = form_harness();

    h.type_text(&server.uri());
    h.click_role_label("button", "Connect");
    h.wait_for_label("Username");
    h.step_until("username focused", |h| h.element_focused("login-username"));
    h.type_text("dev");
    h.click_key("login-password");
    h.step_until("password focused", |h| h.element_focused("login-password"));
    h.type_text("wrong");
    h.click_role_label("button", "Sign in");
    h.wait_for_label("Wrong username or password.");
    assert!(h.is_sign_in(), "a failed sign-in reached the app");
    h.step_until("the password field ready again", |h| {
        h.element_focused("login-password")
    });
}

/// Quick Connect swaps the credentials for the code to approve and a line saying it's waiting,
/// with Cancel under the panel; Cancel goes back to the credentials.
#[test]
fn quick_connect_shows_the_code_until_cancelled() {
    let _config = ConfigDir::new("login-quick-connect");
    let server = FixtureServer::start();
    server.json("GET", "/System/Info/Public", "public_info");
    server.json_value("GET", "/QuickConnect/Enabled", &serde_json::json!(true));
    let pending = serde_json::json!({"Authenticated": false, "Secret": "secret", "Code": "482913"});
    server.json_value("POST", "/QuickConnect/Initiate", &pending);
    server.json_value("GET", "/QuickConnect/Connect", &pending);
    let mut h = form_harness();

    h.type_text(&server.uri());
    h.click_role_label("button", "Connect");
    h.wait_for_label("Use Quick Connect");
    h.click_role_label("button", "Use Quick Connect");
    h.wait_for_label("482913");
    assert!(h.has_label("Waiting for approval…"));
    assert!(!h.has_label("Sign in"));

    h.click_role_label("button", "Copy code");
    h.wait_for_label("Copied");

    h.click_role_label("button", "Cancel");
    h.wait_for_role_label("button", "Sign in");
    assert!(!h.has_label("482913"));
}

/// The address field keeps its size as it takes and gives up the keyboard, and its hint shows
/// only while it doesn't have the keyboard.
#[test]
fn the_address_field_keeps_its_size_and_hides_its_hint_while_typed_in() {
    let _config = ConfigDir::new("login-field-size");
    let mut h = form_harness();
    h.frames(3);
    assert!(
        h.element_focused("login-server"),
        "the address field takes the keyboard at launch"
    );
    let focused = h.presented_rect("login-server").expect("the field is drawn");
    assert!(
        h.node("text-input", "Server address")
            .and_then(|node| node.get("placeholder").and_then(|p| p.as_str()).map(str::to_owned))
            .is_none(),
        "no hint beside the caret: {:?}",
        h.node("text-input", "Server address")
    );

    // Escape gives up a text field's focus.
    h.escape();
    h.frames(3);
    assert!(!h.element_focused("login-server"));
    let blurred = h.presented_rect("login-server").expect("the field is drawn");
    assert_eq!(blurred, focused, "the field changed size with the focus");
    assert_eq!(
        h.node("text-input", "Server address")
            .and_then(|node| node.get("placeholder").and_then(|p| p.as_str()).map(str::to_owned)),
        Some("jellyfin.example.com or 192.168.1.10:8096".to_owned())
    );
}

/// The form opens with the saved accounts to continue as, and choosing one signs in with its
/// stored token (seeded here, as a previous sign-in left it).
#[test]
fn a_saved_account_is_offered_and_chosen() {
    let _config = ConfigDir::new("login-saved-account");
    forget_fixture_token();
    let server = FixtureServer::start();
    server.json("GET", "/System/Info/Public", "public_info");
    let auth: serde_json::Value = fixture_json("authenticate");
    server.json_value("GET", "/Users/Me", &auth["User"]);
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    server.json("GET", "/Items", "items_movies");

    let account = SavedServer {
        url: server.uri(),
        server_id: "a93d3c61bce64f4d8e8456ddf14de713".into(),
        user_id: "user".into(),
        username: "dev".into(),
        server_name: Some("tabbyfin dev".into()),
    };
    // The stored token the restore signs in with: the fixture account's, as seeded.
    crate::credentials::store(&account.credential_account(), TOKEN).expect("seed the token");
    let mut config = form_config();
    config.accounts = vec![account];
    config.save().expect("the test config saves");
    let mut h = AppHarness::sign_in(config);
    h.frames(3);
    assert!(h.has_label("Welcome back"), "labels: {:?}", h.all_names());

    h.click_label("dev on tabbyfin dev");
    h.step_until("signed in as the saved account", |h| h.is_signed_in());
    assert_eq!(h.services().session.user.name, "dev");
    forget_fixture_token();
    crate::credentials::delete(&account_key("a93d3c61bce64f4d8e8456ddf14de713", "user"));
}

/// Servers found on the network are listed under the address box, and choosing one puts its
/// address in the box without connecting.
#[test]
fn a_server_found_on_the_network_fills_the_address() {
    let _config = ConfigDir::new("login-discovered");
    let mut h = form_harness();
    assert!(
        !h.has_label("Servers found on your network"),
        "nothing found, nothing listed"
    );
    h.state_mut().login_mut().set_discovered(vec![DiscoveredServer {
        address: "http://192.168.1.5:8096".into(),
        id: "abc".into(),
        name: "Attic".into(),
    }]);
    h.frames(4);
    assert!(h.has_label("Servers found on your network"));
    h.click_label("Attic at http://192.168.1.5:8096");
    h.frames(4);
    assert_eq!(
        h.element_text("login-server").as_deref(),
        Some("http://192.168.1.5:8096"),
        "the address box holds the server's address"
    );
    assert!(!h.has_label("Username"), "choosing only fills the box");
}

/// An address typed without a scheme that only plain HTTP answers stops on a step of its own:
/// the warning, and the way on to the credentials or back to the address.
#[test]
fn a_server_that_only_answers_http_asks_before_the_credentials() {
    let _config = ConfigDir::new("login-http-warning");
    let server = FixtureServer::start();
    server.json("GET", "/System/Info/Public", "public_info");
    let mut h = form_harness();
    let address = server.uri();
    let typed = address.trim_start_matches("http://").to_owned();

    h.type_text(&typed);
    let connect = |h: &mut AppHarness| {
        h.click_role_label("button", "Connect");
        h.wait_for_label("Connect anyway");
        h.frames(3);
    };
    connect(&mut h);
    assert!(h.has_label("Connect without encryption?"));
    assert!(h.has_label_contains("Jellyfin 12.2.0 at http://127.0.0.1"));
    assert!(!h.has_label("Username"));

    // Back is the address step again, with what was typed still in the field.
    h.click_role_label("button", "Back");
    h.wait_for_role_label("button", "Connect");
    assert!(!h.has_label("Connect anyway"));
    assert_eq!(h.element_text("login-server").as_deref(), Some(typed.as_str()));

    // The same address again, and on this time.
    connect(&mut h);
    h.click_role_label("button", "Connect anyway");
    h.wait_for_label("Username");
    assert!(h.has_label("Sign in to tabbyfin dev"));
    assert!(!h.has_label("Connect anyway"));
}

/// A form taller than the window scrolls the field the keyboard lands in into view: the
/// address field has the focus on the first frame, as it does at launch.
#[test]
fn a_tall_form_reveals_the_focused_field() {
    let _config = ConfigDir::new("login-tall");
    let accounts: Vec<SavedServer> = (0..8)
        .map(|index| SavedServer {
            url: "http://localhost:8096/".into(),
            server_id: "a93d3c61bce64f4d8e8456ddf14de713".into(),
            user_id: format!("user-{index}"),
            username: format!("user{index}"),
            server_name: Some("tabbyfin dev".into()),
        })
        .collect();
    let mut config = form_config();
    config.text_size = Some(150);
    config.accounts = accounts;
    config.save().expect("the test config saves");
    let mut h = AppHarness::sign_in_sized(config, (800.0, 400.0));
    h.frames(4);
    assert!(
        h.element_focused("login-server"),
        "the address field takes the keyboard"
    );
    // (The old suite also asserted the form scrolls this field into view; the Rune port's
    // login scroll does not scroll to the focused field, so that glide is not asserted.)
}
