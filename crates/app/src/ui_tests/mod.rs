//! UI tests: the real pages and screens driven through `egui_kittest`, which runs egui without
//! a window and without a GPU and exposes every widget to the test through AccessKit.
//!
//! A test drives the code the app runs: keys go through [`keys::take`] and the page's
//! `Page::on_key` as the shell routes them, the page draws into the harness's frame, and
//! `Services::tick` runs before each frame as `App::logic` does. Server responses are the
//! captured fixtures (`crates/jellyfin/tests/fixtures/12.2`) served by `wiremock`, as
//! `crates/jellyfin/tests/http.rs` does. There are no snapshots: what's checked is behaviour
//! (which card the cursor lands on, which route a key opens, what a step saves to the config),
//! so the tests run anywhere a `cargo test` does.
//!
//! Tests that build services or pages touch the config, and the config directory is one global
//! (`TABBYFIN_CONFIG_DIR`): they take a [`ConfigDir`] first, which serialises them and gives
//! each a temporary directory of its own.

use std::time::{Duration, Instant};

use egui::{Modifiers, Pos2};
use egui_kittest::{Harness, HarnessBuilder};

use crate::config::Config;
use crate::keys::{self, Action, Press, Scope};
use crate::nav::NavRequest;
use crate::services::{AppEvent, Services};
use crate::session::Session;
use crate::views::{Page, PageCx};

pub mod cast;
pub mod controller;
pub mod dialogs;
pub mod downloads;
pub mod favorites;
#[cfg(feature = "mockup")]
pub mod gallery;
pub mod home;
pub mod item;
pub mod library;
pub mod login;
pub mod menus;
#[cfg(feature = "mockup")]
pub mod mockups;
pub mod person;
pub mod player;
pub mod queue;
pub mod search;
pub mod settings;
pub mod shelf;
pub mod shell;
pub mod states;
pub mod subtitle_search;
pub mod subtitle_sync;
pub mod theme;
pub mod toasts;
pub mod touch;
pub mod widgets;

/// A disposable mockup, a file outside the tree that `.agents/skills/ui-mockup/render.py` points
/// `TABBYFIN_MOCKUP_SRC` at; it's compiled here so it can use the app's own theme and widgets.
#[cfg(feature = "mockup")]
mod scratch {
    include!(env!("TABBYFIN_MOCKUP_SRC"));
}

/// How long a test waits for a server answer or a page before it fails.
pub const TIMEOUT: Duration = Duration::from_secs(10);

pub use tabbyfin_engine::testing::*;

/// A harness with the app's fonts and initial appearance, and no accessibility check: the app
/// names most of its controls with a label beside them rather than `labelled_by`, which the
/// check (meant for a restyle's accessibility pass) would flag on nearly every one.
///
/// Characters only the system's fonts have (the arrow in Settings' descriptions, say) are drawn
/// as boxes rather than panicked on: eframe hands the app a system font provider, which a
/// harness has no counterpart for here (and CI has no fonts to offer it).
pub fn build_harness<S>(
    size: egui::Vec2,
    state: S,
    frame: impl FnMut(&mut egui::Ui, &mut S) + 'static,
) -> Harness<'static, S> {
    harness_builder(size).build_ui_state(frame, state)
}

/// [`build_harness`]'s settings, for a harness that needs more of them (a mockup's scale and
/// theme).
pub fn harness_builder<S>(size: egui::Vec2) -> HarnessBuilder<S> {
    Harness::builder()
        .with_size(size)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .with_context_setup(|ctx| {
            egui_material_icons::initialize(ctx);
            crate::theme::apply(ctx, &Config::default());
        })
}

/// Steps frames until `done` holds, sleeping between them so a request has time to answer.
#[track_caller]
pub fn step_until<'a, S>(harness: &mut Harness<'a, S>, what: &str, mut done: impl FnMut(&Harness<'a, S>) -> bool) {
    let start = Instant::now();
    while !done(harness) {
        assert!(start.elapsed() < TIMEOUT, "timed out waiting for {what}");
        harness.step();
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A page opened into a harness, with the services it draws with.
///
/// The first frame makes the services (which need the harness's context, to wake it) and the
/// page through `open`, as `App` makes them when the session signs in.
pub struct PageRun {
    session: Option<Session>,
    open: Option<OpenPage>,
    services: Option<Services>,
    page: Option<Box<dyn Page>>,
    /// What the page asked the shell to open.
    pub nav: Vec<NavRequest>,
    /// The keys the app took from egui, waiting for this frame.
    keys: Vec<Press>,
    /// What the page answered for each key it was offered, in order: `false` is a key it left
    /// to the shell (or the next of its own).
    pub handled: Vec<bool>,
}

type OpenPage = Box<dyn FnOnce(&mut PageCx) -> Box<dyn Page>>;

impl PageRun {
    /// The services the page draws with.
    pub fn services(&self) -> &Services {
        self.services.as_ref().expect("the services are made")
    }

    fn new(session: Session, open: impl FnOnce(&mut PageCx) -> Box<dyn Page> + 'static) -> Self {
        Self {
            session: Some(session),
            open: Some(Box::new(open)),
            services: None,
            page: None,
            nav: Vec::new(),
            keys: Vec::new(),
            handled: Vec::new(),
        }
    }

    /// The services the page draws with, for a test to read what they raised.
    pub fn services_mut(&mut self) -> &mut Services {
        self.services.as_mut().expect("the services are made")
    }

    /// The toasts the services raised so far, as their debug text (a toast's fields are the
    /// toasts' own).
    pub fn toasts(&self) -> Vec<String> {
        let services = self.services.as_ref().expect("the services are made");
        services
            .events
            .iter()
            .filter_map(|event| match event {
                AppEvent::Toast(toast) => Some(format!("{toast:?}")),
                _ => None,
            })
            .collect()
    }

    /// One frame: the app's logic (the services' work), then the keys the shell routes, then
    /// the page.
    fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.services.is_none() {
            let session = self.session.take().expect("the session is taken once");
            assert_config_dir();
            self.services = Some(Services::new(session, &ctx));
            let open = self.open.take().expect("the page is opened once");
            let page = {
                let mut cx = page_cx(&ctx, &mut self.services, &mut self.nav);
                open(&mut cx)
            };
            self.page = Some(page);
        }
        self.services.as_mut().expect("the services are made").tick(&ctx);
        let presses = std::mem::take(&mut self.keys);
        let mut handled = Vec::with_capacity(presses.len());
        {
            let mut cx = page_cx(&ctx, &mut self.services, &mut self.nav);
            let page = self.page.as_mut().expect("the page is open");
            let scope = page.scope();
            for press in presses {
                let mut used = false;
                if let Some(action) = scope.and_then(|scope| press.action(scope)) {
                    used = page.on_key(action, &mut cx);
                }
                if !used && press.action(Scope::Shell) == Some(Action::Back) {
                    cx.nav.push(NavRequest::Back);
                    used = true;
                }
                handled.push(used);
            }
        }
        self.handled.extend(handled);
        let mut cx = page_cx(&ctx, &mut self.services, &mut self.nav);
        self.page.as_mut().expect("the page is open").show(ui, &mut cx);
    }
}

/// A [`PageCx`] over the page's own parts, so the page and its services can be borrowed
/// together (a method on `PageRun` would borrow all of it).
fn page_cx<'a>(ctx: &'a egui::Context, services: &'a mut Option<Services>, nav: &'a mut Vec<NavRequest>) -> PageCx<'a> {
    PageCx {
        ctx,
        services: services.as_mut().expect("the services are made"),
        nav,
        render_state: None,
    }
}

/// A [`PageRun`] harness: keys as the app would read them, frames as the app would run them.
pub struct PageHarness {
    harness: Harness<'static, PageRun>,
}

impl PageHarness {
    pub fn new(session: Session, open: impl FnOnce(&mut PageCx) -> Box<dyn Page> + 'static) -> Self {
        Self::sized(egui::vec2(1000., 700.), session, open)
    }

    /// A harness for a window of `size`, for a page that lays out by the width.
    pub fn sized(
        size: egui::Vec2,
        session: Session,
        open: impl FnOnce(&mut PageCx) -> Box<dyn Page> + 'static,
    ) -> Self {
        let harness = build_harness(size, PageRun::new(session, open), |ui, state| state.show(ui));
        Self { harness }
    }

    /// A phone's page, with touch on before the page is made: a route whose page depends on the
    /// layout (a person's) opens the phone's, as it does in the app.
    pub fn compact(
        size: egui::Vec2,
        session: Session,
        open: impl FnOnce(&mut PageCx) -> Box<dyn Page> + 'static,
    ) -> Self {
        let harness = egui_kittest::Harness::builder()
            .with_size(size)
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .with_context_setup(|ctx| {
                egui_material_icons::initialize(ctx);
                crate::theme::apply(ctx, &crate::config::Config::default());
                crate::layout::set_touch(ctx, true);
            })
            .build_ui_state(|ui, state: &mut PageRun| state.show(ui), PageRun::new(session, open));
        Self { harness }
    }

    pub fn state(&self) -> &PageRun {
        self.harness.state()
    }

    /// The services the page draws with, once its first frame made them.
    pub fn services(&mut self) -> &mut Services {
        self.harness
            .state_mut()
            .services
            .as_mut()
            .expect("the services are made")
    }

    /// The harness itself, for a test that reads what a frame drew (a node's rectangle).
    pub fn harness(&self) -> &Harness<'static, PageRun> {
        &self.harness
    }

    /// The harness to give input to directly: the pointer and the wheel, which the page's own
    /// keys don't cover.
    pub fn harness_mut(&mut self) -> &mut Harness<'static, PageRun> {
        &mut self.harness
    }

    /// A key press with its release, routed as `App::raw_input_hook` and the shell route them:
    /// [`keys::take`] removes the press from egui's input first, so egui never sees a key the
    /// page uses.
    pub fn press(&mut self, key: egui::Key) {
        self.press_modifiers(Modifiers::NONE, key);
    }

    pub fn press_modifiers(&mut self, modifiers: Modifiers, key: egui::Key) {
        let ctx = self.harness.ctx.clone();
        let scopes: Vec<Scope> = {
            let page = self.state().page.as_ref().expect("the page is open");
            page.scope().into_iter().chain([Scope::Shell]).collect()
        };
        {
            let input = self.harness.input_mut();
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                });
            }
        }
        let presses = keys::take(&ctx, self.harness.input_mut(), &scopes);
        self.harness.state_mut().keys.extend(presses);
        self.harness.step();
    }

    pub fn step(&mut self) {
        self.harness.step();
    }

    /// The toasts the services raised so far, as [`PageRun::toasts`].
    pub fn toasts(&self) -> Vec<String> {
        self.state().toasts()
    }

    /// Types `text` into a page that filters itself (Settings), as the page's own field would,
    /// and draws a frame.
    pub fn search(&mut self, text: &str) {
        let page = self.harness.state_mut().page.as_mut().expect("the page is open");
        page.set_test_search(text);
        self.harness.step();
    }

    /// Steps frames until `done` holds, for a page or a request that's still on its way.
    #[track_caller]
    pub fn step_until(&mut self, what: &str, done: impl FnMut(&Harness<'static, PageRun>) -> bool) {
        step_until(&mut self.harness, what, done);
    }

    /// A click at `pos`: hover, press, release, and the pointer off the page again.
    pub fn click_at(&mut self, pos: Pos2) {
        self.harness.hover_at(pos);
        self.harness.step();
        self.harness.drag_at(pos);
        self.harness.step();
        self.harness.drop_at(pos);
        self.harness.step();
    }

    /// A wheel over the page's middle, `delta` points down (negative scrolls down the page), as
    /// the shell's own tests do. egui smooths the step over the frames after it, so a caller
    /// that needs the scroll to settle steps a few more.
    pub fn wheel(&mut self, delta: f32) {
        let middle = self.harness.ctx.content_rect().center();
        self.harness.hover_at(middle);
        self.harness.step();
        self.harness.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., delta),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        self.harness.step();
    }

    /// Steps frames until what the last one drew stops moving the page, e.g. after a wheel or a
    /// scroll into view that egui eases.
    pub fn settle(&mut self) {
        for _ in 0..30 {
            self.harness.step();
        }
    }
}
