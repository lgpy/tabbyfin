//! The components' behaviour, driven through the gallery page: the pointer, the keyboard, and what
//! the layers do with the focus.

use std::sync::Arc;

use rune::{Env, Key, KeyEvent};
use tabbyfin_core::config::Config;
use tabbyfin_core::credentials::Credentials;

use super::*;
use crate::credentials::{FileOnlyStore, KeyringFileStore};
use crate::screens::spec;

pub struct Gallery {
    pub rt: rune::Runtime<State>,
    dir: std::path::PathBuf,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl Drop for Gallery {
    fn drop(&mut self) {
        Config::flush_stores();
        // SAFETY: the guard is still held, see `gallery`.
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn gallery(name: &str) -> Gallery {
    let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
    let dir = std::env::temp_dir().join(format!("tabbyfin-rune-gallery-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary config directory");
    // SAFETY: every test that touches the config holds the crate-wide guard while it's set.
    unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
    let store = KeyringFileStore::with_platform(Arc::new(FileOnlyStore), dir.clone());
    let state = State::new(Config::default(), Credentials::new(Arc::new(store)));
    let mut rt = spec()
        .with_state(state)
        .headless_runtime((1280., 1600.), Env::new(true, 1.));
    rt.step_headless(0.);
    rt.state.open_gallery();
    let mut gallery = Gallery {
        rt,
        dir,
        _serial: serial,
    };
    gallery.settle();
    gallery
}

impl Gallery {
    pub fn settle(&mut self) {
        for _ in 0..60 {
            self.rt.step_headless(1. / 60.);
        }
    }

    pub fn at(&self, key: &str) -> (f32, f32) {
        self.rt.find(key).unwrap_or_else(|| panic!("the {key} element"))
    }

    pub fn press(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.rt.pointer_move(x, y);
        self.rt.step_headless(1. / 60.);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.settle();
    }

    pub fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent::from(key));
        self.settle();
    }

    pub fn focused(&self) -> Option<String> {
        let focused = self.rt.elements().into_iter().find(|element| element.focused);
        focused.and_then(|element| element.key)
    }

    pub fn shows(&self, key: &str) -> bool {
        self.rt.find(key).is_some()
    }

    fn page(&self) -> &GalleryPage {
        self.rt.state.page().expect("the gallery")
    }
}

#[test]
fn a_menu_is_walked_with_the_arrows_and_gives_the_focus_back() {
    let mut on = gallery("menu-keys");
    on.press("sort");
    assert!(on.shows("popup"));
    on.key(Key::Down);
    on.key(Key::Down);
    let row = on.focused().expect("a row has the keyboard");
    assert!(row.starts_with("sort-"), "{row}");
    on.key(Key::Enter);
    assert!(!on.shows("popup"), "picking closes it");
    assert_eq!(format!("sort-{}", on.page().sort), row);
    assert_eq!(on.focused().as_deref(), Some("sort"), "back where it was opened from");

    on.press("sort");
    on.key(Key::Escape);
    assert!(!on.shows("popup"));
    assert!(on.shows("brand"), "Escape closed the menu, not the page");
}

#[test]
fn a_list_that_ticks_several_stays_open() {
    let mut on = gallery("menu-ticks");
    on.press("menu");
    on.press("tick-1");
    on.press("tick-0");
    assert!(on.shows("popup"));
    assert_eq!(on.page().ticked, [false, true, false]);
    on.press("queue");
    assert!(on.shows("popup"), "a row that can't be used does nothing");
    on.rt.pointer_down(1200., 1500.);
    on.rt.pointer_up(1200., 1500.);
    on.settle();
    assert!(!on.shows("popup"), "a press outside closes it");
}

#[test]
fn a_menu_opens_a_dialog_that_has_the_keyboard() {
    let mut on = gallery("dialog");
    on.press("menu");
    on.press("delete");
    assert!(on.shows("dialog") && !on.shows("popup"));
    on.key(Key::Escape);
    assert!(!on.shows("dialog"));
    assert!(on.shows("brand"), "still on the page");

    on.press("menu");
    on.press("delete");
    on.press("dialog-main");
    assert!(!on.shows("dialog"));
    assert!(on.shows("toast-0"), "the answer was carried out");
}

#[test]
fn a_toast_goes_when_its_time_is_up_or_when_it_is_closed() {
    let mut on = gallery("toasts");
    on.press("toast");
    assert!(on.shows("toast-0") && on.shows("toast-1"));
    // The same words again only stay longer.
    on.press("toast");
    assert!(on.shows("toast-0") && on.shows("toast-1") && !on.shows("toast-2"));
    on.press("toast-1-close");
    assert!(!on.shows("toast-1"));
    for _ in 0..70 {
        on.rt.step_headless(0.1);
    }
    on.settle();
    assert!(!on.shows("toast-0"));
}

#[test]
fn a_toast_slides_in_and_out_by_itself() {
    let mut on = gallery("toast-motion");
    let toast = |on: &Gallery| {
        let elements = on.rt.elements().into_iter();
        elements
            .filter(|element| element.key.as_deref() == Some("toast-0"))
            .map(|element| (element.rect[0], element.opacity, element.exiting))
            .next()
    };
    // From the engine rather than a press, as most are.
    let browser = on.rt.state.browser_mut().expect("signed in");
    browser.services.toast(Toast::info("Saved"));
    on.rt.state.redraw();
    let mut coming = Vec::new();
    for _ in 0..40 {
        on.rt.step_headless(1. / 60.);
        coming.extend(toast(&on));
    }
    let (rest, whole, _) = *coming.last().expect("the toast");
    assert_eq!(whole, 1.);
    assert!(
        coming.iter().any(|(_, opacity, _)| *opacity > 0. && *opacity < 1.),
        "{coming:?}"
    );
    let mut going = false;
    for _ in 0..500 {
        on.rt.step_headless(1. / 60.);
        going |= toast(&on).is_some_and(|(_, opacity, exiting)| exiting && opacity > 0. && opacity < 1.);
    }
    assert!(going, "it fades when its time is up");
    assert!(toast(&on).is_none(), "and is gone: {rest}");
}

#[test]
fn values_change_with_the_pointer_and_the_keyboard() {
    let mut on = gallery("values");
    on.press("delay-up");
    on.press("delay-up");
    assert_eq!(on.page().delay, 2);
    on.press("delay-reset");
    assert_eq!(on.page().delay, 0);
    assert!(!on.shows("delay-reset"), "nothing to undo at rest");
    on.press("theme-2");
    assert_eq!(on.page().choice, 2);
    on.press("tabs-1");
    assert_eq!(on.page().tab, 1);
    on.press("filter");
    on.press("filter");
    assert_eq!(on.page().mark, Mark::Excluded);
}

#[test]
fn a_slider_follows_the_pointer_and_takes_steps() {
    let mut on = gallery("slider");
    let (x, y) = on.at("volume");
    on.rt.pointer_down(x, y);
    on.rt.step_headless(1. / 60.);
    assert!(
        (on.page().volume - 0.5).abs() < 0.02,
        "the middle: {}",
        on.page().volume
    );
    on.rt.pointer_move(x + 400., y);
    on.rt.step_headless(1. / 60.);
    assert_eq!(on.page().volume, 1., "past the end is the end");
    on.rt.pointer_up(x + 400., y);
    on.settle();
    on.rt.key(KeyEvent::from(Key::Left));
    on.settle();
    assert!((on.page().volume - 0.95).abs() < 0.001, "{}", on.page().volume);
}

#[test]
fn a_rows_handles_move_and_remove_it() {
    let mut on = gallery("handles");
    on.press("entry-0-up");
    assert_eq!(on.page().order[0], "First Movie", "the first can't go up");
    on.press("entry-0-down");
    assert_eq!(on.page().order, ["Second Movie", "First Movie", "Pilot"]);
    on.press("entry-2-remove");
    assert_eq!(on.page().order, ["Second Movie", "First Movie"]);
}
