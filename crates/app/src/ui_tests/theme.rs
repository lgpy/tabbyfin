//! The app's colours as every page gets them: what `theme::apply` leaves egui with, in both
//! themes, the whole app drawing in the cozy palette, and the hairline a page draws under the
//! top bar once it scrolls.

use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::nav::Route;
use crate::theme::Tokens;
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, PageRun, session};

/// A page's background, text, fields, menus and focus ring come from the cozy tokens, in the
/// light theme and the dark one, without the page asking for them.
#[test]
fn pages_draw_in_the_cozy_palette() {
    let _config = ConfigDir::new("theme-cozy-palette");
    let server = FixtureServer::start();
    let ui = PageHarness::new(session(&server), |cx| crate::views::open(crate::nav::Route::Search, cx));
    let ctx = &ui.harness().ctx;
    for (theme, tokens) in [(egui::Theme::Light, Tokens::LIGHT), (egui::Theme::Dark, Tokens::DARK)] {
        let visuals = ctx.style_of(theme).visuals.clone();
        assert_eq!(visuals.panel_fill, tokens.backdrop_top, "{theme:?} page background");
        assert_eq!(visuals.window_fill, tokens.surface, "{theme:?} menus and dialogs");
        assert_eq!(visuals.text_color(), tokens.ink, "{theme:?} text");
        assert_eq!(visuals.weak_text_color(), tokens.ink_muted, "{theme:?} secondary text");
        assert_eq!(visuals.text_edit_bg_color(), tokens.inset, "{theme:?} text fields");
        assert_eq!(visuals.selection.stroke.color, tokens.brand, "{theme:?} focus ring");
        assert_eq!(
            visuals.widgets.inactive.corner_radius.nw, tokens.radius_control,
            "{theme:?} control radius"
        );
    }
    // The page drew in it: the search page's field is on screen.
    assert!(ui.harness().query_by_role(egui::accesskit::Role::TextInput).is_some());
}

/// Whether the last frame drew [`backdrop::scroll_edge`]'s hairline: a horizontal line in
/// `surface_border` across most of the window (the page's top edge; nothing else on the page
/// draws one).
///
/// [`backdrop::scroll_edge`]: crate::widgets::backdrop::scroll_edge
fn hairline(harness: &Harness<'static, PageRun>) -> bool {
    let border = crate::theme::tokens(&harness.ctx.global_style().visuals).surface_border;
    let width = harness.ctx.content_rect().width();
    harness.output().shapes.iter().any(|clipped| match &clipped.shape {
        egui::Shape::LineSegment { points: [a, b], stroke } => {
            a.y == b.y && (b.x - a.x).abs() > width * 0.5 && stroke.color == border
        }
        _ => false,
    })
}

/// A phone's page draws its top edge once it scrolls under its top bar; Spotlight's pages don't:
/// the bar floats over the page, with nothing fixed above the content, and the page's room for
/// the bar scrolls away with its content.
#[test]
fn a_phone_draws_its_top_edge_once_it_scrolls_and_a_desktop_never_does() {
    let _config = ConfigDir::new("theme-scroll-edge");
    let server = FixtureServer::start();
    // Enough films to scroll: 40 of the fixture's first one, each with its own id.
    let mut items: serde_json::Value = crate::ui_tests::fixture_json("items_movies");
    let first = items["Items"][0].clone();
    let films: Vec<serde_json::Value> = (0..40)
        .map(|index| {
            let mut film = first.clone();
            film["Id"] = serde_json::json!(format!("film-{index}"));
            film["Name"] = serde_json::json!(format!("Film {index}"));
            film
        })
        .collect();
    items["Items"] = serde_json::json!(films);
    items["TotalRecordCount"] = serde_json::json!(40);
    server.json_value_now("GET", "/Items", &items);
    server.json("GET", "/Items/Filters", "item_filters");
    let open = |cx: &mut crate::views::PageCx| {
        crate::views::open(
            Route::Library {
                id: "theme-library".into(),
                name: "Movies".into(),
                collection_type: Some(jellyfin::models::CollectionType::Movies),
                newest_first: false,
            },
            cx,
        )
    };
    let scroll = |ui: &mut PageHarness| {
        let middle = ui.harness().ctx.content_rect().center();
        ui.harness_mut().hover_at(middle);
        ui.harness_mut().input_mut().events.push(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -200.),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        });
        ui.step();
    };

    let mut phone = PageHarness::compact(egui::vec2(369., 760.), session(&server), open);
    phone.step_until("the library's grid", |harness| {
        harness.query_by_label("40 items").is_some()
    });
    assert!(!hairline(phone.harness()), "an edge on a page at its top");
    scroll(&mut phone);
    phone.step_until("the page's edge once it scrolled", hairline);

    let mut desktop = PageHarness::new(session(&server), open);
    desktop.step_until("the library's grid", |harness| {
        harness.query_by_label("40 items").is_some()
    });
    scroll(&mut desktop);
    for _ in 0..3 {
        desktop.step();
    }
    assert!(
        !hairline(desktop.harness()),
        "no line under a bar that floats over the page"
    );
}
