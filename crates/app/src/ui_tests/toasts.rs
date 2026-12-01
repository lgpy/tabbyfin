//! Toasts through the UI: the lines a toast draws, its action button coming back to the app,
//! the close button, and the cap on how many are up at once.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::toasts::{Toast, ToastAction, Toasts};
use crate::ui_tests::build_harness;

/// The app's toasts: drawn over everything, with the action a click asks for.
struct ToastRun {
    toasts: Toasts,
    action: Option<ToastAction>,
}

impl ToastRun {
    fn new(toasts: Toasts) -> Self {
        Self { toasts, action: None }
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(action) = self.toasts.show(ui.ctx()) {
            self.action = Some(action);
        }
    }
}

fn toast_harness(toasts: Toasts) -> egui_kittest::Harness<'static, ToastRun> {
    build_harness(egui::vec2(800., 600.), ToastRun::new(toasts), |ui, state| {
        state.show(ui)
    })
}

/// The same, with the animations setting on, as the app's default has it, and steps of a 60 fps
/// frame so a toast's way in and out take the frames it would.
fn animated_harness(toasts: Toasts) -> Harness<'static, ToastRun> {
    let harness = Harness::builder()
        .with_size(egui::vec2(800., 600.))
        .with_step_dt(1. / 60.)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .with_context_setup(|ctx| {
            egui_material_icons::initialize(ctx);
            crate::theme::apply(ctx, &crate::config::Config::default());
        })
        .build_ui_state(|ui, state| state.show(ui), ToastRun::new(toasts));
    harness
        .ctx
        .global_style_mut(|style| style.animation_time = egui::Style::default().animation_time);
    harness
}

/// A toast draws its title and text, and its button's click comes back to the app as the
/// action it carries, closing the toast.
#[test]
fn a_toast_shows_its_lines_and_runs_its_action() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::success("Playlist saved").title("Saved"));
    toasts.push(
        Toast::error("Couldn't reach the server.").action("Retry", ToastAction::OpenUrl("https://example.com".into())),
    );
    let mut ui = toast_harness(toasts);

    assert!(ui.query_by_label("Saved").is_some());
    assert!(ui.query_by_label("Playlist saved").is_some());
    assert!(ui.query_by_label("Couldn't reach the server.").is_some());

    ui.get_by_label("Retry").click();
    ui.step();
    assert_eq!(
        ui.state().action,
        Some(ToastAction::OpenUrl("https://example.com".into()))
    );
    // The click shows in the tree a frame after its release, so a second frame draws the
    // toast list without it.
    ui.step();
    assert!(ui.query_by_label("Retry").is_none(), "the clicked toast stayed up");
    assert!(
        ui.query_by_label("Playlist saved").is_some(),
        "the other toast went with it"
    );
}

/// The close button takes a toast away without asking the app to do anything.
#[test]
fn the_close_button_drops_a_toast() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::info("Connecting…"));
    let mut ui = toast_harness(toasts);

    // With no action button, the toast's only button is its close.
    ui.get_by_role(Role::Button).click();
    ui.step();
    ui.step();
    assert!(ui.query_by_label("Connecting…").is_none());
    assert!(ui.state().action.is_none());
}

/// More toasts than fit: the oldest goes, so the newest are the ones on screen.
#[test]
fn the_oldest_go_when_too_many_pile_up() {
    let mut toasts = Toasts::default();
    for i in 0..5 {
        toasts.push(Toast::info(i.to_string()));
    }
    let ui = toast_harness(toasts);

    assert!(ui.query_by_label("0").is_none(), "the oldest toast stayed up");
    for i in 1..5 {
        assert!(ui.query_by_label(&i.to_string()).is_some(), "toast {i} went");
    }
}

/// The action is a button at the toast's right end, after the text and before the close
/// button, and the kind's icon tells a screen reader what kind of toast it is.
#[test]
fn the_action_sits_at_the_right_end() {
    let mut toasts = Toasts::default();
    toasts.push(
        Toast::info("Tabbyfin 0.9.0 is out.")
            .title("Update available")
            .action("Download", ToastAction::OpenUrl("https://example.com".into())),
    );
    let ui = toast_harness(toasts);

    let text = ui.get_by_label("Tabbyfin 0.9.0 is out.").rect();
    let action = ui.get_by_label("Download").rect();
    let close = ui.get_by_label("Close").rect();
    assert!(text.max.x < action.min.x, "the action isn't after the text");
    assert!(action.max.x <= close.min.x, "the action isn't before the close button");
    assert!(
        (action.center().y - close.center().y).abs() < 1.,
        "the buttons aren't on one line"
    );
    assert!(ui.query_by_role_and_label(Role::Image, "Information").is_some());
}

/// A one-line toast's text and icon centre on the close button, not sit above it.
#[test]
fn a_short_toast_centres_its_text_on_the_close_button() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::info("Joined lgpy's group"));
    let ui = toast_harness(toasts);

    let close = ui.get_by_label("Close").rect().center().y;
    let text = ui.get_by_label("Joined lgpy's group").rect().center().y;
    let icon = ui.get_by_role_and_label(Role::Image, "Information").rect().center().y;
    assert!((text - close).abs() < 1., "the text sits off the close button's line");
    assert!((icon - close).abs() < 1., "the icon sits off the close button's line");
}

/// A toast on its way out is still drawn (it fades and slides away) but takes no clicks, and it's
/// gone once its way out and its room closing are over.
#[test]
fn a_toast_going_away_is_drawn_but_takes_no_clicks() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::info("Saved the playlist").action("Undo", ToastAction::OpenUrl("https://example.com".into())));
    let mut ui = animated_harness(toasts);
    ui.step();
    assert!(ui.query_by_label("Saved the playlist").is_some());

    // Its seconds are up: it starts fading out, and is still drawn for a moment.
    let now = std::time::Instant::now();
    ui.state_mut().toasts.expire_now(now);
    ui.step();
    ui.step();
    assert!(
        ui.query_by_label("Saved the playlist").is_some(),
        "it went in one frame"
    );
    // Its buttons are hover targets then, so a click on it runs nothing and keeps it closed.
    ui.get_by_label("Undo").click();
    ui.step();
    assert_eq!(ui.state().action, None, "a toast on its way out ran its action");

    // Its fade, its room closing and the frames after are over within a second.
    for _ in 0..60 {
        ui.step();
    }
    assert!(ui.query_by_label("Saved the playlist").is_none(), "it never went");
}
