//! Headless checks for the standalone gallery: catalogue completeness, search and counts, live
//! controls, and opening without any config, session or network.

use std::collections::BTreeSet;
use std::path::PathBuf;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::ui_tests::ConfigDir;

use super::Gallery;
use super::catalogue::{CATALOGUE, Group};

struct Page {
    gallery: Option<Gallery>,
}

fn gallery_harness() -> Harness<'static, Page> {
    Harness::builder()
        .with_size(egui::vec2(1180., 900.))
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .with_context_setup(|ctx| {
            egui_material_icons::initialize(ctx);
        })
        .build_ui_state(
            |ui, state: &mut Page| {
                let ctx = ui.ctx().clone();
                let gallery = state.gallery.get_or_insert_with(|| Gallery::new(&ctx));
                gallery.ui(ui);
            },
            Page { gallery: None },
        )
}

fn gallery(state: &Page) -> &Gallery {
    state.gallery.as_ref().expect("the gallery is built")
}

/// Steps a few frames without waiting for the page to settle: its mascots, spinners and sample
/// video keep asking for frames, so `Harness::run` would never finish.
fn frames<S>(harness: &mut Harness<'_, S>, count: usize) {
    for _ in 0..count {
        harness.step();
    }
}

/// Scrolls a named node into view and clicks it with the pointer.
fn click_named<S>(harness: &mut Harness<'_, S>, role: Role, label: &str) {
    harness.get_by_role_and_label(role, label).scroll_to_me();
    frames(harness, 4);
    harness.get_by_role_and_label(role, label).click();
    frames(harness, 2);
}

fn set_search(harness: &mut Harness<'_, Page>, query: &str) {
    harness
        .state_mut()
        .gallery
        .as_mut()
        .expect("the gallery is built")
        .search = query.to_owned();
    harness.step();
}

/// Every widget module file has a catalogue entry, and every group is alphabetical.
#[test]
fn every_widget_module_has_a_gallery_cell() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/widgets");
    let mut files = BTreeSet::new();
    for entry in std::fs::read_dir(&dir).expect("the widgets folder") {
        let path = entry.expect("a widgets entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("a UTF-8 file name");
        if stem != "mod" {
            files.insert(stem.to_owned());
        }
    }
    let listed: BTreeSet<String> = CATALOGUE.iter().map(|cell| cell.module.to_owned()).collect();
    assert_eq!(
        listed, files,
        "the gallery catalogue must list every crates/app/src/widgets/*.rs module"
    );
    assert_eq!(listed.len(), CATALOGUE.len(), "catalogue modules are unique");
    for cell in CATALOGUE {
        assert!(!cell.summary.trim().is_empty(), "{} has no summary", cell.module);
        assert!(!cell.states.trim().is_empty(), "{} has no states", cell.module);
    }
    for group in Group::ALL {
        let modules: Vec<&str> = CATALOGUE
            .iter()
            .filter(|cell| cell.group == group)
            .map(|cell| cell.module)
            .collect();
        let mut sorted = modules.clone();
        sorted.sort_unstable();
        assert_eq!(modules, sorted, "{} cells must be alphabetical", group.title());
        assert!(!modules.is_empty(), "{} has no cells", group.title());
    }
}

/// Search filters cells as it types, chips carry live counts, and an empty result says so.
#[test]
fn search_and_group_chips_filter_live() {
    let _config = ConfigDir::new("gallery-search");
    let mut harness = gallery_harness();
    frames(&mut harness, 2);
    let total = CATALOGUE.len();
    assert!(
        harness
            .query_by_role_and_label(Role::Button, &format!("All {total}"))
            .is_some(),
        "the All chip starts with the full count"
    );
    assert!(harness.query_by_label("crates/app/src/widgets/button.rs").is_some());

    // The header search is the first text field in the page.
    let search = harness
        .get_all_by_role(Role::TextInput)
        .next()
        .expect("the header search field");
    search.click();
    frames(&mut harness, 2);
    harness
        .get_all_by_role(Role::TextInput)
        .next()
        .expect("the header search field")
        .type_text("segmented");
    frames(&mut harness, 2);
    assert_eq!(gallery(harness.state()).search, "segmented");
    assert!(harness.query_by_role_and_label(Role::Button, "All 1").is_some());
    assert!(harness.query_by_role_and_label(Role::Button, "Controls 1").is_some());
    assert!(harness.query_by_role_and_label(Role::Button, "Foundations 0").is_some());
    assert!(
        harness.query_by_label("crates/app/src/widgets/segmented.rs").is_some(),
        "the matching cell stays"
    );
    assert!(
        harness.query_by_label("crates/app/src/widgets/button.rs").is_none(),
        "non-matching cells are removed"
    );

    // Picking a group with no matches under the current search shows the empty state.
    harness.get_by_role_and_label(Role::Button, "Foundations 0").click();
    frames(&mut harness, 2);
    assert!(harness.query_by_label("No widgets match").is_some());
    harness.get_by_label("Clear search and filters").click();
    frames(&mut harness, 2);
    assert_eq!(gallery(harness.state()).search, "");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, &format!("All {total}"))
            .is_some()
    );

    // With no search, a group chip narrows the page and All brings everything back.
    let controls = format!(
        "Controls {}",
        CATALOGUE.iter().filter(|cell| cell.group == Group::Controls).count()
    );
    harness.get_by_role_and_label(Role::Button, &controls).click();
    frames(&mut harness, 2);
    assert!(harness.query_by_label("crates/app/src/widgets/field.rs").is_some());
    assert!(harness.query_by_label("crates/app/src/widgets/avatar.rs").is_none());
    harness
        .get_by_role_and_label(Role::Button, &format!("All {total}"))
        .click();
    frames(&mut harness, 2);
    assert!(harness.query_by_label("crates/app/src/widgets/avatar.rs").is_some());
}

/// Live controls feed the demo state and overlays open and respond to their buttons.
#[test]
fn live_controls_and_overlays_respond() {
    let _config = ConfigDir::new("gallery-live");
    let mut harness = gallery_harness();
    frames(&mut harness, 2);

    assert!(!gallery(harness.state()).demo.toggle_on);
    click_named(&mut harness, Role::Switch, "Autoplay");
    assert!(
        gallery(harness.state()).demo.toggle_on,
        "the switch flipped its demo state"
    );

    click_named(&mut harness, Role::RadioButton, "1.5×");
    assert_eq!(gallery(harness.state()).demo.segmented, 2);

    let before = gallery(harness.state()).demo.button_presses;
    click_named(&mut harness, Role::Button, "Press brand");
    assert_eq!(gallery(harness.state()).demo.button_presses, before + 1);

    click_named(&mut harness, Role::Tab, "Audio");
    assert_eq!(gallery(harness.state()).demo.tab, 1);

    // Dialog opens, shows its title, and Save closes it and counts.
    click_named(&mut harness, Role::Button, "Open dialog");
    assert!(gallery(harness.state()).demo.dialog_open);
    assert!(harness.query_by_label("Gallery dialog").is_some());
    click_named(&mut harness, Role::Button, "Save");
    assert!(!gallery(harness.state()).demo.dialog_open);
    assert_eq!(gallery(harness.state()).demo.dialog_saved, 1);

    // Popup opens from its button and a row pick is recorded.
    click_named(&mut harness, Role::Button, "Open popup menu");
    harness.get_by_role_and_label(Role::MenuItem, "Shuffle").click();
    frames(&mut harness, 2);
    assert_eq!(gallery(harness.state()).demo.popup_pick, Some(0));

    // A select opens its list and picks a choice; the filter helper keeps the cell in view.
    set_search(&mut harness, "select");
    click_named(&mut harness, Role::ComboBox, "Sort by");
    harness.get_by_role_and_label(Role::MenuItemRadio, "Title").click();
    frames(&mut harness, 2);
    assert_eq!(gallery(harness.state()).demo.select_choice, 1);

    // The sheet opens over the page and a row responds and closes it.
    set_search(&mut harness, "sheet");
    click_named(&mut harness, Role::Button, "Open sheet");
    assert!(harness.query_by_label("Sheet example").is_some());
    harness.get_by_role_and_label(Role::Button, "Play from start").click();
    frames(&mut harness, 2);
    assert_eq!(
        gallery(harness.state()).demo.sheet_pick.as_deref(),
        Some("Play from start")
    );
}

/// The gallery opens and draws with no session or network, and its appearance controls are
/// local to the window.
#[test]
fn gallery_opens_standalone_and_keeps_user_config_untouched() {
    let _config = ConfigDir::new("gallery-standalone");
    let mut harness = gallery_harness();
    frames(&mut harness, 2);
    assert!(harness.query_by_label("Tabbyfin component gallery").is_some());
    assert!(harness.query_by_label("FOUNDATIONS").is_some());

    // Theme is local: switching it applies dark visuals without a config load or save.
    harness.get_by_role_and_label(Role::RadioButton, "Dark").click();
    frames(&mut harness, 4);
    assert_eq!(gallery(harness.state()).appearance.theme, 2);
    assert!(
        harness.ctx.style_of(harness.ctx.theme()).visuals.dark_mode,
        "the dark theme was applied locally"
    );
}
