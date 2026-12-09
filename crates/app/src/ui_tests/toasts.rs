//! Toasts over the real app: a toast the services raise shows its text over the page, and its
//! close button drops it. (The old suite also drove `Toasts` alone for animation timing and
//! pile-up geometry; those are wall-clock animations of the widget, covered here only through
//! what a user sees.)

use crate::services::AppEvent;
use crate::toasts::Toast;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer};

/// Raises `toast` the way the services do (an event the app drains into its toasts).
fn raise(h: &mut AppHarness, toast: Toast) {
    h.services_mut().events.push(AppEvent::Toast(toast));
    h.frame();
}

#[test]
fn a_toast_shows_its_text_and_the_close_button_drops_it() {
    let _config = ConfigDir::new("toasts-close");
    let server = FixtureServer::start();
    let mut h = AppHarness::signed_in(&server);

    raise(&mut h, Toast::info("A test toast"));
    h.wait_for_label("A test toast");

    h.click_key("close");
    h.step_until("the toast gone", |h| !h.has_label("A test toast"));
}

/// The oldest toast makes way for the newest when too many pile up.
#[test]
fn the_oldest_go_when_too_many_pile_up() {
    let _config = ConfigDir::new("toasts-pile-up");
    let server = FixtureServer::start();
    let mut h = AppHarness::signed_in(&server);

    for index in 0..5 {
        raise(&mut h, Toast::info(format!("Toast number {index}")));
    }
    h.wait_for_label("Toast number 4");
    h.step_until("the oldest leaving", |h| !h.has_label("Toast number 0"));
    assert!(h.has_label("Toast number 4"));
}
