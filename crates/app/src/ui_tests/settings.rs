//! The Settings page by keyboard and pointer: Tab goes through the search box and the menu,
//! then puts egui's focus on a picker, and Left and Right step it, saving the same value a click
//! gives. A picker only steps towards a choice it has, so an arrow at either end of its list
//! does nothing. Every section is on the page; a menu entry scrolls to one. A device
//! setting off its default has an undo button that puts it back. The top bar's search box
//! filters the page. The server's settings load from the user's configuration and save back to
//! it.

use std::time::Duration;

use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};

use jellyfin::models::{BaseItemDto, QueryResult};

use crate::config::{Config, ThemePreference};
use crate::nav::Route;
use crate::services::AppEvent;
use crate::track_languages::Preference;
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, PageRun, fixture_json, session};
use crate::views::settings::Section;
use crate::views::{Page, PageCx};

fn settings_harness(server: &FixtureServer) -> PageHarness {
    PageHarness::new(session(server), |cx| crate::views::open(Route::Settings, cx))
}

/// Settings in a window of `size`.
fn settings_harness_sized(server: &FixtureServer, size: egui::Vec2) -> PageHarness {
    PageHarness::sized(size, session(server), |cx| crate::views::open(Route::Settings, cx))
}

/// A heading at the top of the column is under the title: Spotlight's column starts at 164.
const AT_TOP: f32 = 200.;

/// The server's side of the page: the user as `authenticate.json` has them, the server's
/// languages, and a configuration update that's accepted.
fn serve_the_users_settings(server: &FixtureServer) {
    let auth: serde_json::Value = fixture_json("authenticate");
    server.json_value("GET", "/Users/Me", &auth["User"]);
    server.json("GET", "/Localization/Cultures", "cultures");
    server.status("POST", "/Users/Configuration", 204);
}

/// Tabs past every menu entry to the first control of what's shown, from nothing focused (the
/// search box is the top bar's, outside the page).
fn tab_past_the_menu(ui: &mut PageHarness) {
    for _ in 0..Section::shown().count() + 1 {
        ui.press(Key::Tab);
    }
}

/// Clicks a picker by its AccessKit name and draws the frame after it, so its popover is up.
fn click_picker(ui: &mut PageHarness, label: &str) {
    let point = ui
        .harness()
        .get_by_role_and_label(Role::ComboBox, label)
        .rect()
        .center();
    ui.click_at(point);
    ui.step();
}

/// Clicks a button by its AccessKit name. A popover's panel can settle a little after it opens,
/// so hover first, read where the button ended up, and click that.
fn click_button(ui: &mut PageHarness, label: &str) {
    // The row may be below the panel's scroll, as French is in a short window: ask the scroll
    // area to bring it in before aiming at the pointer.
    ui.harness().get_by_role_and_label(Role::Button, label).scroll_to_me();
    ui.step();
    ui.step();
    let point = ui.harness().get_by_role_and_label(Role::Button, label).rect().center();
    ui.harness_mut().hover_at(point);
    ui.step();
    let point = ui.harness().get_by_role_and_label(Role::Button, label).rect().center();
    ui.click_at(point);
}

/// The page's own Tab order, then Left and Right on the two appearance pickers, each step read
/// back from the config file. The page has no key scope, so the keys are egui's, as on a real
/// keyboard.
#[test]
fn tab_and_the_arrows_step_the_appearance_pickers() {
    let _config = ConfigDir::new("settings-pickers");
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();

    // Nothing has the focus yet, so the arrows are not a picker's and write nothing.
    ui.press(Key::ArrowRight);
    ui.press(Key::ArrowLeft);
    assert_eq!(Config::load().theme, ThemePreference::System);
    assert_eq!(Config::load().text_size, None);

    // The first control after the menu is the theme picker. It shows the default (the system's
    // scheme), the first of the three: Right steps to light and dark, then has nowhere to go;
    // Left steps back to the system's scheme and stops there. A last Right leaves it on light.
    tab_past_the_menu(&mut ui);
    ui.press(Key::ArrowRight);
    assert_eq!(Config::load().theme, ThemePreference::Light);
    ui.press(Key::ArrowRight);
    assert_eq!(Config::load().theme, ThemePreference::Dark);
    ui.press(Key::ArrowRight);
    assert_eq!(Config::load().theme, ThemePreference::Dark, "Right at the end");
    ui.press(Key::ArrowLeft);
    assert_eq!(Config::load().theme, ThemePreference::Light);
    ui.press(Key::ArrowLeft);
    assert_eq!(Config::load().theme, ThemePreference::System);
    ui.press(Key::ArrowLeft);
    assert_eq!(Config::load().theme, ThemePreference::System, "Left at the start");
    ui.press(Key::ArrowRight);
    assert_eq!(Config::load().theme, ThemePreference::Light);

    // The theme is off its default now, so the next Tab is its undo button, and the one after
    // the text size picker, on the system's size: Right steps to 90 % and Left back to following
    // the system, which is the key's absence in the file.
    ui.press(Key::Tab);
    ui.press(Key::Tab);
    ui.press(Key::ArrowRight);
    assert_eq!(Config::load().text_size, Some(90));
    ui.press(Key::ArrowRight);
    assert_eq!(Config::load().text_size, Some(100));
    ui.press(Key::ArrowLeft);
    assert_eq!(Config::load().text_size, Some(90));
    ui.press(Key::ArrowLeft);
    assert_eq!(Config::load().text_size, None);
}

/// A row with no description puts its label on the control's middle; one with a description
/// keeps the label at the row's top, over it.
#[test]
fn a_row_without_a_description_centres_its_label_on_its_control() {
    let _config = ConfigDir::new("settings-one-line");
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();

    let label_rect = |harness: &Harness<'static, PageRun>, name: &str| {
        harness
            .query_all_by_label(name)
            .find(|node| node.accesskit_node().role() == Role::Label)
            .unwrap_or_else(|| panic!("{name}'s label"))
            .rect()
    };

    for (name, role) in [("Theme", Role::ComboBox), ("Animations", Role::Switch)] {
        let text = label_rect(ui.harness(), name);
        let control = ui.harness().get_by_role_and_label(role, name).rect();
        assert!(
            (text.center().y - control.center().y).abs() <= 1.,
            "{name}: its label is at {text:?} and its control at {control:?}"
        );
    }

    // Spoiler protection has a line under its label, so the label stays above the switch's middle.
    let text = label_rect(ui.harness(), "Spoiler protection");
    let control = ui
        .harness()
        .get_by_role_and_label(Role::Switch, "Spoiler protection")
        .rect();
    assert!(
        text.center().y < control.center().y - 2.,
        "the described row's label is at {text:?}, its control at {control:?}"
    );
}

/// On a touch screen a row with no description shows its detail under the label, where hover
/// would otherwise be the only way to read it; the desktop keeps the detail to the tooltip.
#[test]
fn a_touch_row_shows_its_detail_under_the_label() {
    let _config = ConfigDir::new("settings-touch-detail");
    let server = FixtureServer::start();
    let detail =
        "Used only if the server allows it (Dashboard › Playback › Transcoding). Read when the next item starts.";
    let playback = |cx: &mut PageCx| crate::views::open(Route::SettingsSection(Section::Playback), cx);

    // Desktop: the detail stays in the tooltip, not under the label.
    let mut ui = PageHarness::new(session(&server), playback);
    ui.step();
    assert!(
        ui.harness().query_by_label(detail).is_none(),
        "the desktop keeps the detail to the tooltip"
    );

    // Touch, in a phone's window: the same row shows the detail under its label.
    let mut ui = PageHarness::new(session(&server), playback);
    crate::layout::set_touch(&ui.harness().ctx, true);
    ui.harness_mut().set_size(egui::vec2(369., 760.));
    ui.step();
    assert!(
        ui.harness().query_by_label(detail).is_some(),
        "touch shows the detail under the label"
    );
}

/// Where a section's title is, and whether its menu entry is the one marked.
fn section_state(harness: &Harness<'static, PageRun>, title: &str) -> (f32, bool) {
    let nodes = || harness.query_all_by_label(title);
    let heading = nodes()
        .find(|node| node.accesskit_node().role() == Role::Label)
        .unwrap_or_else(|| panic!("{title}'s heading"));
    let entry = nodes()
        .find(|node| node.accesskit_node().role() == Role::Button)
        .unwrap_or_else(|| panic!("{title}'s menu entry"));
    (
        heading.rect().top(),
        entry.accesskit_node().toggled() == Some(Toggled::True),
    )
}

fn click_menu_entry(ui: &mut PageHarness, title: &str) {
    // The menu scrolls once there are more sections than its column shows: bring the entry in
    // before aiming at the pointer, as `click_button` does for a panel's rows.
    ui.harness()
        .query_all_by_label(title)
        .find(|node| node.accesskit_node().role() == Role::Button)
        .unwrap_or_else(|| panic!("{title}'s menu entry"))
        .scroll_to_me();
    // The menu eases there, as any scroll does.
    for _ in 0..10 {
        ui.step();
    }
    ui.harness()
        .query_all_by_label(title)
        .find(|node| node.accesskit_node().role() == Role::Button)
        .unwrap_or_else(|| panic!("{title}'s menu entry"))
        .click();
    ui.step();
}

#[test]
fn playback_language_settings_edit_the_known_list_and_use_it_in_the_pickers() {
    let _config = ConfigDir::new("settings-track-languages");
    let mut config = Config::load();
    config.track_languages.known = Some(vec!["ja".into(), "pt".into(), "fr".into()]);
    config.save().unwrap();
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    click_picker(&mut ui, "Known languages");
    let japanese = ui.harness().get_by_role_and_label(Role::MenuItemCheckBox, "Japanese");
    let portuguese_before = ui
        .harness()
        .get_by_role_and_label(Role::MenuItemCheckBox, "Portuguese")
        .rect();
    assert_eq!(japanese.accesskit_node().toggled(), Some(Toggled::True));
    japanese.click();
    ui.step();
    assert_eq!(Config::load().track_languages.known.unwrap(), ["pt", "fr"]);

    // The menu stays open and its rows keep their places, so the next language is still under
    // the pointer rather than moving up into the row just toggled.
    let portuguese = ui.harness().get_by_role_and_label(Role::MenuItemCheckBox, "Portuguese");
    assert_eq!(portuguese.rect().top(), portuguese_before.top());
    portuguese.click();
    ui.step();
    assert_eq!(Config::load().track_languages.known.unwrap(), ["fr"]);
    ui.harness_mut().key_press(egui::Key::Escape);
    ui.step();

    click_picker(&mut ui, "Movie tracks");
    // The opener's popover has a button for each track on each language. The panel stays open,
    // so both can be set without reopening it.
    let original_audio = ui.harness().get_by_role_and_label(Role::Button, "Use Original audio");
    assert_ne!(
        original_audio.accesskit_node().toggled(),
        Some(Toggled::True),
        "Original isn't chosen yet"
    );
    click_button(&mut ui, "Use Original audio");
    assert_eq!(Config::load().track_languages.movie.audio, Some(Preference::Original));
    assert_eq!(Config::load().track_languages.movie.subtitles, None);

    click_button(&mut ui, "Use French subtitles");
    let movie = Config::load().track_languages.movie;
    assert_eq!(movie.audio, Some(Preference::Original));
    assert_eq!(movie.subtitles, Some(Preference::Language("fr".into())));

    // Choosing the selected button again clears that track, and only that track, back to
    // Jellyfin default.
    let selected = ui.harness().get_by_role_and_label(Role::Button, "Use Original audio");
    assert_eq!(selected.accesskit_node().toggled(), Some(Toggled::True));
    click_button(&mut ui, "Use Original audio");
    let movie = Config::load().track_languages.movie;
    assert_eq!(movie.audio, None);
    assert_eq!(movie.subtitles, Some(Preference::Language("fr".into())));

    // Off has no audio track to choose.
    let off = ui.harness().get_by_role_and_label(Role::Button, "Use Off audio");
    assert!(off.accesskit_node().is_disabled(), "Off audio can't be chosen");
    assert!(
        !ui.harness()
            .get_by_role_and_label(Role::Button, "Use Off subtitles")
            .accesskit_node()
            .is_disabled()
    );
    assert_eq!(
        Config::load().track_languages.series.audio,
        None,
        "only this row changed"
    );

    // Closing the panel and undoing the row clears both of its tracks at once.
    ui.harness_mut().key_press(Key::Escape);
    ui.step();
    ui.harness().get_by_label("Back to the default").click();
    ui.step();
    ui.step();
    let movie = Config::load().track_languages.movie;
    assert_eq!(movie.audio, None);
    assert_eq!(movie.subtitles, None);
}

/// The combined picker's search field filters the language rows by name, and says when nothing
/// matches.
#[test]
fn movie_tracks_search_filters_the_language_rows() {
    let _config = ConfigDir::new("settings-track-search");
    let mut config = Config::load();
    config.track_languages.known = Some(vec!["ja".into(), "pt".into(), "fr".into()]);
    config.save().unwrap();
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    click_picker(&mut ui, "Movie tracks");

    let field = ui.harness().get_by_role(Role::TextInput);
    assert!(field.is_focused(), "the search field takes the keyboard");
    field.type_text("French");
    ui.step();
    assert!(ui.harness().query_by_label("Use French audio").is_some());
    assert!(
        ui.harness().query_by_label("Use Japanese audio").is_none(),
        "only matches are left"
    );
    assert!(ui.harness().query_by_label("Use Abkhazian audio").is_none());

    ui.harness_mut().get_by_role(Role::TextInput).type_text("zzz");
    ui.step();
    assert!(
        ui.harness().query_all_by_role(Role::Label).any(|node| node
            .accesskit_node()
            .value()
            .is_some_and(|value| value.starts_with("Nothing matches"))),
        "a no-matches line: {:?}",
        ui.harness()
            .query_all_by_role(Role::Label)
            .filter_map(|node| node.accesskit_node().value())
            .collect::<Vec<_>>()
    );
}

/// The keyboard opens the picker, moves between its rows and sides, sets both tracks, and Esc
/// closes it; Tab stays inside rather than reaching the page behind.
#[test]
fn the_movie_tracks_picker_is_usable_from_the_keyboard() {
    let _config = ConfigDir::new("settings-track-keys");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    let opener = ui.harness().get_by_role_and_label(Role::ComboBox, "Movie tracks");
    let opener_rect = opener.rect();
    opener.focus();
    ui.step();
    ui.press(Key::Enter);
    ui.step();
    assert!(ui.harness().query_by_label("Use Original audio").is_some());
    assert!(ui.harness().get_by_role(Role::TextInput).is_focused());
    // The desktop panel stays beside its opener rather than being pushed to the card's left.
    let headings: Vec<_> = ui
        .harness()
        .query_all_by_label("Movie tracks")
        .filter(|node| node.accesskit_node().role() == Role::Label)
        .map(|node| node.rect())
        .collect();
    assert!(
        headings.iter().any(|rect| rect.left() >= opener_rect.left()),
        "the panel's heading sits beside the opener {opener_rect:?}: {headings:?}"
    );
    // The two column headings keep room between them, so they don't read as one word.
    let audio = ui.harness().get_by_role_and_label(Role::Label, "Audio").rect();
    let subtitles = ui.harness().get_by_role_and_label(Role::Label, "Subtitles").rect();
    assert!(audio.right() < subtitles.left(), "{audio:?} vs {subtitles:?}");

    // Tab leaves the field for the rows: it doesn't reach a control behind the panel.
    ui.press(Key::Tab);
    assert!(ui.harness().query_by_label("Use Original audio").is_some());
    assert!(!ui.harness().get_by_role(Role::TextInput).is_focused());

    // The first visible row (Jellyfin default) is highlighted, so Down once reaches Original.
    // Enter chooses its audio; Right and Enter choose Original for the subtitles too.
    ui.press(Key::ArrowDown);
    ui.press(Key::Enter);
    ui.step();
    assert_eq!(Config::load().track_languages.movie.audio, Some(Preference::Original));
    ui.press(Key::ArrowRight);
    ui.press(Key::Enter);
    ui.step();
    assert_eq!(
        Config::load().track_languages.movie.subtitles,
        Some(Preference::Original)
    );

    // Tab comes back to the search field.
    ui.press(Key::Tab);
    assert!(ui.harness().get_by_role(Role::TextInput).is_focused());

    ui.press(Key::Escape);
    ui.step();
    assert!(ui.harness().query_by_label("Use Original audio").is_none(), "closed");
}

/// The search field keeps the caret keys while it has the keyboard, Tab comes back to it after
/// the arrows have moved the highlight, and typing there still works.
#[test]
fn the_track_search_keeps_the_caret_keys_and_tab_returns_to_it() {
    let _config = ConfigDir::new("settings-track-caret");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    click_picker(&mut ui, "Movie tracks");
    let value = |ui: &PageHarness| ui.harness().get_by_role(Role::TextInput).value();
    assert!(ui.harness().get_by_role(Role::TextInput).is_focused());
    ui.harness_mut().get_by_role(Role::TextInput).type_text("Fr");
    ui.step();
    assert_eq!(value(&ui).as_deref(), Some("Fr"));

    // Left and Right are the caret's while the field has the keyboard.
    ui.press(Key::ArrowLeft);
    ui.harness_mut().get_by_role(Role::TextInput).type_text("a");
    ui.step();
    assert_eq!(value(&ui).as_deref(), Some("Far"), "the caret moved left");
    ui.press(Key::ArrowRight);
    ui.harness_mut().get_by_role(Role::TextInput).type_text("x");
    ui.step();
    assert_eq!(value(&ui).as_deref(), Some("Farx"), "the caret moved right");
    for _ in 0..4 {
        ui.press(Key::Backspace);
    }
    assert_eq!(value(&ui).as_deref(), Some(""));

    // Tab leaves the field for the rows; the arrows there switch tracks, not the caret.
    ui.press(Key::Tab);
    assert!(!ui.harness().get_by_role(Role::TextInput).is_focused());
    ui.press(Key::ArrowDown);
    ui.press(Key::Enter);
    ui.step();
    let movie = Config::load().track_languages.movie;
    assert_eq!(movie.audio, Some(Preference::Original));
    assert_eq!(movie.subtitles, None);

    // Tab comes back, and the field types again.
    ui.press(Key::Tab);
    assert!(ui.harness().get_by_role(Role::TextInput).is_focused());
    ui.harness_mut().get_by_role(Role::TextInput).type_text("French");
    ui.step();
    assert_eq!(value(&ui).as_deref(), Some("French"));
}

/// A row hidden by the filter can't be pressed by Enter, however it was highlighted before the
/// search changed.
#[test]
fn a_filtered_out_row_cannot_be_activated() {
    let _config = ConfigDir::new("settings-track-hidden-row");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    click_picker(&mut ui, "Movie tracks");

    // Highlight Original's audio, then go back and filter it out.
    ui.press(Key::Tab);
    ui.press(Key::ArrowDown);
    ui.press(Key::Tab);
    assert!(ui.harness().get_by_role(Role::TextInput).is_focused());
    ui.harness_mut().get_by_role(Role::TextInput).type_text("Japanese");
    ui.step();
    assert!(ui.harness().query_by_label("Use Japanese audio").is_some());
    assert!(ui.harness().query_by_label("Use Original audio").is_none());

    ui.press(Key::Enter);
    ui.step();
    let movie = Config::load().track_languages.movie;
    assert_ne!(movie.audio, Some(Preference::Original), "Original isn't shown");
    assert_ne!(movie.subtitles, Some(Preference::Original));
}

/// Up and Down scroll the highlighted row into the rows' view, so the keyboard can walk a list
/// longer than the panel.
#[test]
fn the_keyboard_scrolls_the_highlighted_row_into_view() {
    let _config = ConfigDir::new("settings-track-scroll");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    click_picker(&mut ui, "Movie tracks");

    // Up from nothing is the last language, far past the panel's scroll. The scroll eases, so
    // give it frames to arrive.
    ui.press(Key::ArrowUp);
    for _ in 0..30 {
        ui.step();
    }
    let languages = crate::track_languages::choices(&[], []);
    let last = languages.last().expect("the catalog has a last language").1;
    let rect = ui
        .harness()
        .get_by_role_and_label(Role::Button, &format!("Use {last} audio"))
        .rect();
    assert!(
        rect.top() >= 0. && rect.bottom() <= 700.,
        "the last row scrolled in: {rect:?}"
    );
}

/// A phone's combined picker is a sheet whose heading, help, search field, column titles and
/// Done stay pinned while the hundreds of languages scroll under them.
#[test]
fn the_phone_track_picker_pins_its_header_and_done() {
    let _config = ConfigDir::new("settings-track-sheet");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    crate::layout::set_touch(&ui.harness().ctx, true);
    ui.harness_mut().set_size(egui::vec2(369., 760.));
    ui.step();

    let opener = ui.harness().get_by_role_and_label(Role::ComboBox, "Movie tracks");
    assert!(
        opener.value().is_some_and(|value| value.contains("Jellyfin default")),
        "the compact opener still names the full default to a screen reader"
    );
    let opener_rect = opener.rect();
    assert!(
        opener_rect.top() >= 0. && opener_rect.bottom() <= 760.,
        "{opener_rect:?}"
    );
    click_picker(&mut ui, "Movie tracks");
    for _ in 0..30 {
        ui.step();
    }

    let help = "Use the Audio or Subtitles button on each language. Choosing the selected button again returns that track to Jellyfin default.";
    let headings_visible = |ui: &PageHarness| {
        ui.harness()
            .query_all_by_label("Movie tracks")
            .filter(|node| node.accesskit_node().role() == Role::Label)
            .filter(|node| {
                let rect = node.rect();
                rect.top() >= 0. && rect.bottom() <= 760.
            })
            .count()
    };
    // The page's row and the sheet's heading, both on screen.
    assert!(headings_visible(&ui) >= 2);
    let field_before = ui.harness().get_by_role(Role::TextInput).rect();
    let done_before = ui.harness().get_by_role_and_label(Role::Button, "Done").rect();
    let help_before = ui.harness().get_by_label(help).rect();
    let column_before = ui.harness().get_by_role_and_label(Role::Label, "Subtitles").rect();
    for rect in [field_before, done_before, help_before, column_before] {
        assert!(rect.top() >= 0. && rect.bottom() <= 760., "pinned at first: {rect:?}");
    }

    // Up from nothing scrolls to the last language. The pinned header must not move.
    ui.press(Key::ArrowUp);
    for _ in 0..30 {
        ui.step();
    }
    let languages = crate::track_languages::choices(&[], []);
    let last = languages.last().expect("the catalog has a last language").1;
    let row = ui
        .harness()
        .get_by_role_and_label(Role::Button, &format!("Use {last} audio"))
        .rect();
    assert!(
        row.top() >= 0. && row.bottom() <= 760.,
        "the last row scrolled in: {row:?}"
    );
    assert_eq!(ui.harness().get_by_role(Role::TextInput).rect(), field_before);
    assert_eq!(
        ui.harness().get_by_role_and_label(Role::Button, "Done").rect(),
        done_before
    );
    assert_eq!(ui.harness().get_by_label(help).rect(), help_before);
    assert_eq!(
        ui.harness().get_by_role_and_label(Role::Label, "Subtitles").rect(),
        column_before
    );
    assert!(headings_visible(&ui) >= 2, "the sheet's heading stayed put");
}

/// A tablet's two-pane column is too narrow for the picker beside the text, so the row stacks it
/// under the description and the opener shrinks to the room it has, inside the card and window.
#[test]
fn a_tablet_track_picker_fits_the_column() {
    let _config = ConfigDir::new("settings-track-tablet");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = settings_harness(&server);
    crate::layout::set_touch(&ui.harness().ctx, true);
    ui.harness_mut().set_size(egui::vec2(600., 1000.));
    ui.step();
    // The two-pane page: the menu stays beside the column, so the column is only part of the
    // window. (A section opened as its own page gets the whole width and never needs this.)
    click_menu_entry(&mut ui, "Playback languages");
    ui.step_until("the section at the top", |harness| {
        section_state(harness, "Playback languages").0 < AT_TOP
    });

    let opener = ui.harness().get_by_role_and_label(Role::ComboBox, "Movie tracks");
    let rect = opener.rect();
    assert!(
        rect.width() < crate::widgets::track_picker::WIDTH,
        "narrower than the full picker: {rect:?}"
    );
    assert!(rect.width() > 250., "still readable: {rect:?}");
    assert!(rect.left() >= 0. && rect.right() <= 600., "inside the window: {rect:?}");
    // The row stacked it under the text rather than running it off the card.
    let label = ui.harness().get_by_role_and_label(Role::Label, "Movie tracks").rect();
    assert!(rect.top() >= label.bottom(), "{label:?} vs {rect:?}");

    // The picker sits below the section's heading in a short window: bring it in before aiming.
    ui.harness()
        .get_by_role_and_label(Role::ComboBox, "Movie tracks")
        .scroll_to_me();
    ui.step();
    click_picker(&mut ui, "Movie tracks");
    // With touch it opens as a sheet, which a frame or two settle.
    ui.step_until("the picker's rows", |harness| {
        harness.query_by_label("Use Original audio").is_some()
    });
}

/// A search that names one media type's row leaves the other two out.
#[test]
fn a_search_shows_only_the_track_rows_it_matches() {
    let _config = ConfigDir::new("settings-track-search-rows");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = settings_harness(&server);
    ui.step();
    ui.search("Series tracks");
    ui.step();
    assert!(
        ui.harness()
            .query_by_role_and_label(Role::ComboBox, "Series tracks")
            .is_some()
    );
    assert!(
        ui.harness()
            .query_by_role_and_label(Role::ComboBox, "Movie tracks")
            .is_none()
    );
    assert!(
        ui.harness()
            .query_by_role_and_label(Role::ComboBox, "Anime tracks")
            .is_none()
    );
}

/// The keyboard skips Off's disabled Audio and works its enabled Subtitles instead.
#[test]
fn the_keyboard_skips_offs_disabled_audio() {
    let _config = ConfigDir::new("settings-track-off-audio");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    click_picker(&mut ui, "Movie tracks");
    ui.press(Key::Tab);
    ui.press(Key::ArrowDown); // Original
    ui.press(Key::ArrowDown); // Off, whose Audio is disabled: the highlight moves to Subtitles.
    ui.press(Key::Enter);
    ui.step();
    let movie = Config::load().track_languages.movie;
    assert_eq!(movie.audio, None);
    assert_eq!(movie.subtitles, Some(Preference::Off));
}

/// The opener's value and hover text say which choice is the audio and which the subtitles.
#[test]
fn the_opener_names_which_value_is_which_track() {
    let _config = ConfigDir::new("settings-track-opener-value");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    let opener = ui.harness().get_by_role_and_label(Role::ComboBox, "Movie tracks");
    assert_eq!(
        opener.value().as_deref(),
        Some("Audio: Jellyfin default; Subtitles: Jellyfin default")
    );
}

/// The Jellyfin default row says what the server itself is set to, from the configuration the
/// page already loaded, and falls back to a concise line when neither language is set.
#[test]
fn the_jellyfin_default_row_describes_the_servers_choices() {
    let _config = ConfigDir::new("settings-track-server-detail");
    let server = FixtureServer::start();
    let mut auth: serde_json::Value = fixture_json("authenticate");
    auth["User"]["Configuration"]["AudioLanguagePreference"] = serde_json::json!("jpn");
    auth["User"]["Configuration"]["SubtitleLanguagePreference"] = serde_json::json!("eng");
    server.json_value("GET", "/Users/Me", &auth["User"]);
    server.json("GET", "/Localization/Cultures", "cultures");
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    ui.step_until("the user's configuration", |_| server.requests("GET", "/Users/Me") >= 1);
    ui.step();
    click_picker(&mut ui, "Movie tracks");
    assert!(
        ui.harness()
            .query_by_label("Jellyfin default, Server: Japanese audio, English subtitles")
            .is_some(),
        "the server's own preferences, with the row's name"
    );
}

/// With only one server language set, the Jellyfin default row names it and says the other track
/// is chosen per title, rather than claiming a pair it doesn't have.
#[test]
fn the_jellyfin_default_row_falls_back_when_either_language_is_unset() {
    let _config = ConfigDir::new("settings-track-server-none");
    let server = FixtureServer::start();
    let mut auth: serde_json::Value = fixture_json("authenticate");
    auth["User"]["Configuration"]["AudioLanguagePreference"] = serde_json::json!("jpn");
    auth["User"]["Configuration"]["SubtitleLanguagePreference"] = serde_json::Value::Null;
    server.json_value("GET", "/Users/Me", &auth["User"]);
    server.json("GET", "/Localization/Cultures", "cultures");
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    ui.step_until("the user's configuration", |_| server.requests("GET", "/Users/Me") >= 1);
    ui.step();
    click_picker(&mut ui, "Movie tracks");
    assert!(
        ui.harness()
            .query_by_label("Jellyfin default, Server: Japanese audio; subtitles choose per title")
            .is_some()
    );
}

/// A subtitle preference with no audio one is named the same way, from the other side.
#[test]
fn the_jellyfin_default_row_names_a_one_sided_subtitle_preference() {
    let _config = ConfigDir::new("settings-track-server-subtitles");
    let server = FixtureServer::start();
    let mut auth: serde_json::Value = fixture_json("authenticate");
    auth["User"]["Configuration"]["AudioLanguagePreference"] = serde_json::Value::Null;
    auth["User"]["Configuration"]["SubtitleLanguagePreference"] = serde_json::json!("eng");
    server.json_value("GET", "/Users/Me", &auth["User"]);
    server.json("GET", "/Localization/Cultures", "cultures");
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    ui.step_until("the user's configuration", |_| server.requests("GET", "/Users/Me") >= 1);
    ui.step();
    click_picker(&mut ui, "Movie tracks");
    assert!(
        ui.harness()
            .query_by_label("Jellyfin default, Server: audio chooses per title; English subtitles")
            .is_some()
    );
}

/// Neither server preference known: only then does the row say the server chooses per title.
#[test]
fn the_jellyfin_default_row_says_so_only_when_it_knows_neither_preference() {
    let _config = ConfigDir::new("settings-track-server-neither");
    let server = FixtureServer::start();
    let mut auth: serde_json::Value = fixture_json("authenticate");
    auth["User"]["Configuration"]["AudioLanguagePreference"] = serde_json::Value::Null;
    auth["User"]["Configuration"]["SubtitleLanguagePreference"] = serde_json::Value::Null;
    server.json_value("GET", "/Users/Me", &auth["User"]);
    server.json("GET", "/Localization/Cultures", "cultures");
    let mut ui = PageHarness::new(session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::TrackLanguages), cx)
    });
    ui.step();
    ui.step_until("the user's configuration", |_| server.requests("GET", "/Users/Me") >= 1);
    ui.step();
    click_picker(&mut ui, "Movie tracks");
    assert!(
        ui.harness()
            .query_by_label("Jellyfin default, Server chooses per title")
            .is_some()
    );
}

/// On a wide window the column stops at a readable width and the page is centred: the menu
/// (24 in from the block's left) is 16 nearer the window's left edge than the Theme picker (40
/// in from the block's right) is to its right, rather than every row stretching out to the
/// right edge. The title heads the column.
#[test]
fn a_wide_window_centres_the_page() {
    let _config = ConfigDir::new("settings-column-width");
    let server = FixtureServer::start();
    let mut ui = settings_harness_sized(&server, egui::vec2(1600., 900.));
    ui.step();
    let picker = ui.harness().get_by_role_and_label(Role::ComboBox, "Theme").rect();
    let entry = ui.harness().get_by_role_and_label(Role::Button, "Storage").rect();
    let title = ui.harness().get_by_label("Settings").rect();
    let (left, right) = (entry.left(), 1600. - picker.right());
    assert!(left > 200., "the page has moved in from the left edge: {entry:?}");
    assert!(
        (left + 16. - right).abs() < 4.,
        "as far from either edge: {left} and {right}"
    );
    assert!(title.left() > entry.right(), "the title is over the column: {title:?}");
}

/// menu entry scrolls its section to the top, and the menu marks it once it's there.
#[test]
fn the_menu_scrolls_to_a_section() {
    let _config = ConfigDir::new("settings-menu");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    // Tall enough for the menu's three groups, so the server's entries are on screen to click.
    let mut ui = settings_harness_sized(&server, egui::vec2(1000., 1000.));
    ui.step_until("the user's languages", |harness| {
        harness.query_all_by_label("Audio language").next().is_some()
    });
    // The first section is at the top and marked; the server's are further down, loaded.
    assert!(ui.harness().query_all_by_label("Theme").next().is_some());
    assert!(
        ui.harness()
            .query_all_by_label("Leave watched items out of Latest")
            .next()
            .is_some()
    );
    let (appearance_top, marked) = section_state(ui.harness(), "Appearance");
    assert!(marked, "Appearance is marked at the start");
    let (languages_top, marked) = section_state(ui.harness(), "Languages");
    assert!(!marked);
    assert!(
        languages_top > 700.,
        "Languages starts below the window: {languages_top}"
    );

    click_menu_entry(&mut ui, "Languages");
    ui.step_until("Languages at the top", |harness| {
        let (top, marked) = section_state(harness, "Languages");
        top < AT_TOP && marked
    });
    let (_, marked) = section_state(ui.harness(), "Appearance");
    assert!(!marked, "only the section at the top is marked");

    // Home, the last section, is short, but the page has room for it to reach the top too.
    click_menu_entry(&mut ui, "Home");
    ui.step_until("Home at the top", |harness| {
        let (top, marked) = section_state(harness, "Home");
        top < AT_TOP && marked
    });

    // And back up to the first section, where it was at the start.
    click_menu_entry(&mut ui, "Appearance");
    ui.step_until("Appearance at the top", |harness| {
        let (top, marked) = section_state(harness, "Appearance");
        (top - appearance_top).abs() < 1. && marked
    });
}

/// The audio devices are asked of mpv (a player host process) once the Audio section is on
/// screen, not when the page opens, and once per visit however the page is scrolled after.
#[test]
fn the_audio_devices_are_asked_once_the_audio_section_is_on_screen() {
    use crate::views::settings::DEVICES_ASKED;

    let _config = ConfigDir::new("settings-audio-devices");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    DEVICES_ASKED.with(|asked| asked.set(0));
    let asked = || DEVICES_ASKED.with(std::cell::Cell::get);
    let mut ui = settings_harness(&server);
    for _ in 0..5 {
        ui.step();
    }
    let (audio_top, _) = section_state(ui.harness(), "Audio");
    assert!(audio_top > 720., "Audio starts below the window: {audio_top}");
    assert_eq!(asked(), 0, "opening Settings doesn't ask");

    click_menu_entry(&mut ui, "Audio");
    ui.step_until("Audio at the top", |harness| section_state(harness, "Audio").0 < AT_TOP);
    assert_eq!(asked(), 1, "the Audio section on screen asks");

    click_menu_entry(&mut ui, "Appearance");
    ui.step_until("Appearance at the top", |harness| {
        section_state(harness, "Appearance").0 < AT_TOP
    });
    click_menu_entry(&mut ui, "Audio");
    ui.step_until("Audio at the top", |harness| section_state(harness, "Audio").0 < AT_TOP);
    assert_eq!(asked(), 1, "once per visit");
}

/// A setting off its default has an undo button, and the button leaves its key out of the file
/// again, so the default applies; a setting on its default has none.
#[test]
fn the_undo_button_puts_a_setting_back_to_its_default() {
    let _config = ConfigDir::new("settings-reset");
    let mut config = Config::load();
    config.theme = ThemePreference::Light;
    config.save().unwrap();
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();

    let undo = || "Back to the default";
    assert_eq!(ui.harness().query_all_by_label(undo()).count(), 1, "the theme's alone");
    ui.harness().get_by_label(undo()).click();
    // The button goes in the frame after the one that takes its click.
    ui.step();
    ui.step();
    assert_eq!(Config::load().theme, ThemePreference::System);
    assert!(ui.harness().query_by_label(undo()).is_none());

    // A flag too: off its default it's saved, and the undo button drops the key.
    ui.harness().get_by_role_and_label(Role::Switch, "Animations").click();
    ui.step();
    ui.step();
    assert_eq!(Config::load().animations, Some(false));
    ui.harness().get_by_label(undo()).click();
    ui.step();
    ui.step();
    assert_eq!(Config::load().animations, None);
    let switch = ui.harness().get_by_role_and_label(Role::Switch, "Animations");
    assert_eq!(
        switch.accesskit_node().toggled(),
        Some(Toggled::True),
        "on, the default"
    );
}

/// A flag is a switch that saves what it's flipped to, and the account is one row naming the
/// user and where they're signed in.
#[test]
fn a_switch_saves_and_the_account_is_one_row() {
    let _config = ConfigDir::new("settings-switch");
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();

    let switch = ui.harness().get_by_role_and_label(Role::Switch, "Animations");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::True), "on by default");
    switch.click();
    ui.step();
    assert_eq!(Config::load().animations, Some(false));
    let switch = ui.harness().get_by_role_and_label(Role::Switch, "Animations");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::False));

    click_menu_entry(&mut ui, "Account");
    let account = ui.harness().query_all_by_role(Role::Button).find(|node| {
        node.accesskit_node()
            .label()
            .is_some_and(|label| label.starts_with("Signed in as dev on "))
    });
    assert!(account.is_some(), "the account row");
}

/// A search shows the rows it finds from both sides, and the server's subtitle mode, stepped
/// with the keyboard, goes to the server with the rest of the user's configuration as it was.
#[test]
fn a_searched_server_setting_saves_to_the_server() {
    let _config = ConfigDir::new("settings-server");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = settings_harness(&server);
    ui.step();

    // "subtitle" is on both sides: the device's look of subtitles, the server's choice of them.
    ui.search("subtitle");
    ui.step_until("the server's subtitle rows", |harness| {
        harness.query_all_by_label("Subtitle mode").next().is_some()
            && harness.query_all_by_label("Theme").next().is_none()
    });
    assert!(
        ui.harness().query_all_by_label("Colour").next().is_some(),
        "the device's subtitles"
    );
    assert!(ui.harness().query_all_by_label("Theme").next().is_none(), "not a match");

    // Clearing the box shows every section again.
    ui.search("");
    assert!(ui.harness().query_all_by_label("Theme").next().is_some());
    assert!(ui.harness().query_all_by_label("Subtitle mode").next().is_some());

    // Only the subtitle mode's description says "smart", so it's the one control after the
    // menu. It's on Default; Right steps it to Smart.
    ui.search("smart");
    ui.step_until("the subtitle mode", |harness| {
        harness.query_all_by_label("Subtitle mode").next().is_some()
            && harness.query_all_by_label("Theme").next().is_none()
    });
    tab_past_the_menu(&mut ui);
    ui.press(Key::ArrowRight);
    ui.step_until("the saved configuration", |_| {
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

/// What replaces the Settings page when a test leaves it: nothing to draw, and nothing to
/// cancel the services' work.
struct Elsewhere;

impl Page for Elsewhere {
    fn title(&self) -> String {
        "Elsewhere".to_owned()
    }

    fn show(&mut self, _ui: &mut egui::Ui, _cx: &mut PageCx) {}
}

/// The server's side of the page with a slow user: reading the configuration takes `delay`, so a
/// save (which reads it first) is still out when the test leaves the page. `save` answers the
/// write.
fn serve_slowly(server: &FixtureServer, delay: Duration, save: u16) {
    let auth: serde_json::Value = fixture_json("authenticate");
    server.json_value_after("GET", "/Users/Me", &auth["User"], delay);
    server.json("GET", "/Localization/Cultures", "cultures");
    server.status("POST", "/Users/Configuration", save);
}

/// Opens the server's subtitle mode alone, ready for Right to step it.
fn open_subtitle_mode(server: &FixtureServer) -> PageHarness {
    let mut ui = settings_harness(server);
    ui.step();
    ui.search("smart");
    ui.step_until("the subtitle mode", |harness| {
        harness.query_all_by_label("Subtitle mode").next().is_some()
            && harness.query_all_by_label("Theme").next().is_none()
    });
    tab_past_the_menu(&mut ui);
    ui
}

/// Takes the page off the screen, as Back does: it's dropped, the services stay.
fn leave_the_page(ui: &mut PageHarness) {
    ui.harness_mut().state_mut().page = Some(Box::new(Elsewhere));
    ui.step();
}

/// Changes made and the page left at once are still saved: the one that was out and the one that
/// queued behind it, in the order they were made, one request at a time.
#[test]
fn server_settings_are_saved_though_the_page_was_left() {
    let _config = ConfigDir::new("settings-leave");
    let server = FixtureServer::start();
    serve_slowly(&server, Duration::from_millis(300), 204);
    let mut ui = open_subtitle_mode(&server);

    ui.press(Key::ArrowRight);
    ui.press(Key::ArrowRight);
    leave_the_page(&mut ui);
    assert_eq!(server.requests("POST", "/Users/Configuration"), 0, "not out yet");

    ui.step_until("both saves", |_| server.requests("POST", "/Users/Configuration") == 2);
    let saved = server.bodies("POST", "/Users/Configuration");
    assert_eq!(saved[0]["SubtitleMode"], "Smart");
    assert_eq!(saved[1]["SubtitleMode"], "OnlyForced");
    // The second was only read from the server once the first was back.
    assert_eq!(
        server.requests("GET", "/Users/Me"),
        3,
        "the page's read, then one per save"
    );
    assert!(ui.toasts().is_empty(), "nothing failed: {:?}", ui.toasts());
}

/// A save that fails after the page was left is still a toast.
#[test]
fn a_failed_server_save_after_leaving_is_a_toast() {
    let _config = ConfigDir::new("settings-leave-failed");
    let server = FixtureServer::start();
    serve_slowly(&server, Duration::from_millis(100), 500);
    let mut ui = open_subtitle_mode(&server);

    ui.press(Key::ArrowRight);
    leave_the_page(&mut ui);
    ui.step_until("the toast", |harness| !harness.state().toasts().is_empty());
    assert!(ui.toasts()[0].contains("Couldn't save your settings to the server"));
    assert_eq!(server.requests("POST", "/Users/Configuration"), 1);
}

/// A device setting that can't be written to the config folder is a toast, and the control stays
/// on the value that's still in effect. Failing again says nothing more, and what the running
/// app would apply for the change (the appearance) isn't applied.
#[test]
fn a_config_that_cant_be_written_says_so() {
    let _config = ConfigDir::new("settings-unwritable");
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();

    // Put a folder where the settings file is written so writing it fails.
    let aside = crate::config::dir().join("config.toml");
    let original = std::fs::read(&aside).expect("the config file exists");
    std::fs::remove_file(&aside).expect("the config file goes");
    std::fs::create_dir(&aside).expect("a folder in the file's place");

    let failures = |ui: &PageHarness| {
        ui.toasts()
            .iter()
            .filter(|toast| toast.contains("Couldn't save this setting"))
            .count()
    };
    let appearance_changes = |ui: &PageHarness| {
        let services = ui.state().services.as_ref().expect("the services are made");
        services
            .events
            .iter()
            .filter(|event| matches!(event, AppEvent::AppearanceChanged))
            .count()
    };

    let switch = ui.harness().get_by_role_and_label(Role::Switch, "Animations");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::True));
    switch.click();
    ui.step();
    ui.step();
    assert_eq!(failures(&ui), 1, "no toast: {:?}", ui.toasts());
    let switch = ui.harness().get_by_role_and_label(Role::Switch, "Animations");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::True), "still on");

    // Failing again, as a second change in a row: no second toast.
    ui.harness().get_by_role_and_label(Role::Switch, "Animations").click();
    ui.step();
    ui.step();
    assert_eq!(failures(&ui), 1, "one toast for the failed saves: {:?}", ui.toasts());
    assert_eq!(appearance_changes(&ui), 0, "a change that wasn't saved isn't applied");

    // Once the folder is gone a save works again, and the same change takes effect.
    std::fs::remove_dir_all(&aside).expect("the folder goes");
    std::fs::write(&aside, &original).expect("the config file is back");
    ui.harness().get_by_role_and_label(Role::Switch, "Animations").click();
    ui.step();
    ui.step();
    assert_eq!(appearance_changes(&ui), 1, "applied once it saved");
    let switch = ui.harness().get_by_role_and_label(Role::Switch, "Animations");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::False), "off now");
}

/// Enter on a picker egui's focus is on opens its list from the keyboard, on its first row; Down
/// and Enter pick from it as from any menu, and the choice saves as a step would.
#[test]
fn enter_opens_a_pickers_list_and_the_keyboard_picks_from_it() {
    let _config = ConfigDir::new("settings-picker-list");
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();

    tab_past_the_menu(&mut ui);
    ui.press(Key::Enter);
    ui.step();
    // The list is the theme's choices, the default (the system's scheme) checked.
    let dark = ui.harness().get_by_label("Dark");
    assert_eq!(dark.accesskit_node().role(), Role::MenuItemRadio);
    ui.press(Key::ArrowDown);
    ui.press(Key::Enter);
    ui.step();
    assert_eq!(Config::load().theme, ThemePreference::Light);
    assert!(ui.harness().query_by_label("Dark").is_none(), "the list closed");
}

/// Spoiler protection is off by default, and its switch saves and applies at once to the
/// widgets that draw episodes (`spoilers`).
#[test]
fn the_spoiler_protection_switch_saves_and_applies() {
    let _config = ConfigDir::new("settings-spoilers");
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();

    let episode: jellyfin::models::BaseItemDto = serde_json::from_value(serde_json::json!({
        "Id": "e", "Name": "e", "Type": "Episode",
        "UserData": { "Played": false, "PlaybackPositionTicks": 0 },
    }))
    .expect("an episode");
    let ctx = ui.harness().ctx.clone();
    assert!(!crate::spoilers::hides(&ctx, &episode));
    let switch = ui.harness().get_by_role_and_label(Role::Switch, "Spoiler protection");
    assert_eq!(
        switch.accesskit_node().toggled(),
        Some(Toggled::False),
        "off by default"
    );
    switch.click();
    ui.step();
    assert_eq!(Config::load().hide_spoilers, Some(true));
    assert!(crate::spoilers::hides(&ctx, &episode));
}

/// Opens Settings with one section at the top.
fn open_section(server: &FixtureServer, title: &str) -> PageHarness {
    let mut ui = settings_harness(server);
    ui.step();
    click_menu_entry(&mut ui, title);
    ui
}

/// The Integrations → Subtitle sync section, where the LAPSE status check starts.
fn open_subtitle_sync(server: &FixtureServer) -> PageHarness {
    open_section(server, "Subtitle sync")
}

/// The status row reports what `/Lapse/Access` says: access for this account, none, or a
/// missing plugin; a failed check says so too. Only the missing plugin's status comes with the
/// setup guide's link, and neither ordinary state is a toast.
#[test]
fn the_subtitle_sync_status_reports_lapse_access() {
    let _config = ConfigDir::new("settings-lapse-status");
    let cases: [(&str, Option<serde_json::Value>, &str); 4] = [
        (
            "available",
            Some(serde_json::json!({ "CanEditSubtitles": true, "IsAdministrator": false })),
            "Available",
        ),
        (
            "no access",
            Some(serde_json::json!({ "CanEditSubtitles": false, "IsAdministrator": true })),
            "No access",
        ),
        ("missing", None, "Plugin not installed"),
        ("failed", None, "Check failed"),
    ];
    for (name, access, expected) in cases {
        let server = FixtureServer::start();
        match access {
            Some(access) => server.json_value("GET", "/Lapse/Access", &access),
            None if name == "failed" => server.status("GET", "/Lapse/Access", 500),
            // Nothing mounted: wiremock answers 404, as a server without the plugin does.
            None => {}
        }
        let mut ui = open_subtitle_sync(&server);
        ui.step_until(expected, |harness| {
            harness.query_all_by_label(expected).next().is_some()
        });
        assert_eq!(
            ui.harness().query_all_by_label("Open the guide").next().is_some(),
            name == "missing",
            "{name}: only a missing plugin offers the setup guide"
        );
        assert!(ui.toasts().is_empty(), "{name}: no toast for an ordinary state");
    }
}

/// *Check again* asks the server once more, so a plugin installed or enabled meanwhile shows up
/// without leaving the page.
#[test]
fn check_again_rechecks_the_lapse_plugin() {
    let _config = ConfigDir::new("settings-lapse-check-again");
    let server = FixtureServer::start();
    server.status("GET", "/Lapse/Access", 404);
    let mut ui = open_subtitle_sync(&server);
    ui.step_until("the missing plugin", |harness| {
        harness.query_all_by_label("Plugin not installed").next().is_some()
    });
    assert_eq!(server.requests("GET", "/Lapse/Access"), 1);

    server.json_value_now(
        "GET",
        "/Lapse/Access",
        &serde_json::json!({ "CanEditSubtitles": true, "IsAdministrator": true }),
    );
    ui.harness().get_by_role_and_label(Role::Button, "Check again").click();
    ui.step_until("the new answer", |harness| {
        harness.query_all_by_label("Available").next().is_some()
    });
    assert_eq!(server.requests("GET", "/Lapse/Access"), 2);
}

/// The Integrations → Intro Skipper section, whose status comes from `/Plugins`.
fn open_intro_skipper(server: &FixtureServer) -> PageHarness {
    open_section(server, "Intro Skipper")
}

/// An `/Plugins` entry for Intro Skipper in `status`.
fn intro_skipper_plugin(status: &str) -> serde_json::Value {
    serde_json::json!({
        "Name": "Intro Skipper",
        "Version": "1.10.0.0",
        "Id": "c83d86bba1e04c35a113e2101cf4ee6b",
        "Status": status,
    })
}

/// The Intro Skipper status row reports what `/Plugins` says: the plugin active, not active, or
/// not installed; an account without the administrator's right is told it needs one. Only the
/// missing plugin's status comes with the setup guide, and no ordinary state is a toast.
#[test]
fn the_intro_skipper_status_reports_the_plugin() {
    let _config = ConfigDir::new("settings-intro-skipper-status");
    let cases: [(&str, Option<serde_json::Value>, &str); 4] = [
        (
            "active",
            Some(serde_json::json!([intro_skipper_plugin("Active")])),
            "Available",
        ),
        ("missing", Some(serde_json::json!([])), "Plugin not installed"),
        (
            "disabled",
            Some(serde_json::json!([intro_skipper_plugin("Disabled")])),
            "Not active",
        ),
        ("admin", None, "Admin check required"),
    ];
    for (name, plugins, expected) in cases {
        let server = FixtureServer::start();
        match plugins {
            Some(plugins) => server.json_value("GET", "/Plugins", &plugins),
            // The endpoint is the administrator's: an account without the right is refused.
            None => server.status("GET", "/Plugins", 403),
        }
        let mut ui = open_intro_skipper(&server);
        // Without the plugin the row says so, and the guide row appears with it: waiting on the
        // guide is waiting on this section's own answer, not LAPSE's status saying the same.
        let wanted = if name == "missing" {
            "Intro Skipper setup guide"
        } else {
            expected
        };
        ui.step_until(wanted, |harness| {
            server.requests("GET", "/Plugins") > 0 && harness.query_all_by_label(wanted).next().is_some()
        });
        assert_eq!(
            ui.harness()
                .query_all_by_label("Intro Skipper setup guide")
                .next()
                .is_some(),
            name == "missing",
            "{name}: only a missing plugin offers the setup guide"
        );
        assert!(ui.toasts().is_empty(), "{name}: no toast for an ordinary state");
    }
}

/// The refresh button asks the server once more, so a plugin installed or enabled meanwhile
/// shows up without leaving the page.
#[test]
fn intro_skipper_refresh_asks_again() {
    let _config = ConfigDir::new("settings-intro-skipper-refresh");
    let server = FixtureServer::start();
    server.json_value("GET", "/Plugins", &serde_json::json!([]));
    let mut ui = open_intro_skipper(&server);
    ui.step_until("the missing plugin", |harness| {
        harness.query_all_by_label("Intro Skipper setup guide").next().is_some()
    });
    assert_eq!(server.requests("GET", "/Plugins"), 1);

    server.json_value_now("GET", "/Plugins", &serde_json::json!([intro_skipper_plugin("Active")]));
    ui.harness()
        .get_by_role_and_label(Role::Button, "Refresh Intro Skipper status")
        .click();
    ui.step_until("the new answer", |harness| {
        harness.query_all_by_label("Available").next().is_some()
    });
    assert_eq!(server.requests("GET", "/Plugins"), 2);
    assert!(
        ui.harness()
            .query_all_by_label("Intro Skipper setup guide")
            .next()
            .is_none(),
        "the guide goes once the plugin is there"
    );
}

/// *Open Jellyfin* opens the signed-in server's web root, where the plugin is installed.
#[test]
fn open_jellyfin_opens_the_servers_web_root() {
    let _config = ConfigDir::new("settings-intro-skipper-open");
    let server = FixtureServer::start();
    server.json_value("GET", "/Plugins", &serde_json::json!([intro_skipper_plugin("Active")]));
    let mut ui = open_intro_skipper(&server);
    ui.step_until("the status", |harness| {
        harness.query_all_by_label("Available").next().is_some()
    });

    ui.harness()
        .get_by_role_and_label(Role::Button, "Open Jellyfin")
        .click();
    ui.step();
    let url = format!("{}/", server.uri());
    let commands = &ui.harness().output().platform_output.commands;
    assert!(
        commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(url.clone()))),
        "the server wasn't opened: {commands:?}"
    );
}

/// The two LAPSE playback choices are switches that save the config's `Option<bool>`, and the
/// undo button leaves each key out again so the default (on) applies.
#[test]
fn the_subtitle_sync_switches_save_and_reset() {
    let _config = ConfigDir::new("settings-lapse-choices");
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();

    // Each description has a word no other row shares, so its section is the only one shown.
    ui.search("remembers");
    ui.step_until("the automatic selection switch", |harness| {
        harness
            .query_all_by_label("Select corrected subtitle automatically")
            .next()
            .is_some()
            && harness.query_all_by_label("Theme").next().is_none()
    });
    // The switches are Subtitle sync's rows: the subtitles section's own rows stay hidden.
    let harness = ui.harness();
    assert!(harness.query_all_by_label("Style").next().is_none());
    let switch = ui
        .harness()
        .get_by_role_and_label(Role::Switch, "Select corrected subtitle automatically");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::True), "on by default");
    switch.click();
    ui.step();
    ui.step();
    assert_eq!(Config::load().subtitle_sync_auto_select, Some(false));
    ui.harness().get_by_label("Back to the default").click();
    ui.step();
    ui.step();
    assert_eq!(Config::load().subtitle_sync_auto_select, None);
    let switch = ui
        .harness()
        .get_by_role_and_label(Role::Switch, "Select corrected subtitle automatically");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::True));

    ui.search("audio delay");
    ui.step_until("the reset delay switch", |harness| {
        harness
            .query_all_by_label("Reset manual subtitle delay after sync")
            .next()
            .is_some()
            && harness.query_all_by_label("Theme").next().is_none()
    });
    let switch = ui
        .harness()
        .get_by_role_and_label(Role::Switch, "Reset manual subtitle delay after sync");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::True), "on by default");
    switch.click();
    ui.step();
    ui.step();
    assert_eq!(Config::load().subtitle_sync_reset_delay, Some(false));
    ui.harness().get_by_label("Back to the default").click();
    ui.step();
    ui.step();
    assert_eq!(Config::load().subtitle_sync_reset_delay, None);
}

/// The skip choices belong to Intro Skipper's section, beside the plugin whose segments they
/// act on, and are no longer Playback's rows.
#[test]
fn the_skip_choices_sit_under_intro_skipper() {
    let _config = ConfigDir::new("settings-skip-choices");
    let server = FixtureServer::start();
    server.json_value("GET", "/Plugins", &serde_json::json!([intro_skipper_plugin("Active")]));
    let mut ui = settings_harness(&server);
    ui.step();

    // Only the credits choice has this key, so its section is the only one shown.
    ui.search("skip_actions.outro");
    ui.step_until("the credits choice", |harness| {
        harness.query_all_by_label("Credits").next().is_some() && harness.query_all_by_label("Theme").next().is_none()
    });
    // Playback's own rows stay hidden, so the choice is Intro Skipper's.
    let harness = ui.harness();
    assert!(harness.query_all_by_label("Seek step").next().is_none());
}

/// The subtitle position is a picker beside the size; stepping it saves mpv's `sub-pos` to the
/// config, where the bottom (its default) is the key's absence, and the undo button puts it back.
#[test]
fn the_subtitle_position_saves_to_the_config() {
    let _config = ConfigDir::new("settings-sub-pos");
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();

    // This row's key is in no other row, so its section is the only one shown.
    ui.search("subtitle_position");
    ui.step_until("the position row", |harness| {
        harness.query_all_by_label("Position").next().is_some() && harness.query_all_by_label("Theme").next().is_none()
    });
    tab_past_the_menu(&mut ui);
    ui.press(Key::ArrowRight);
    assert_eq!(Config::load().subtitle_position, Some(95));
    ui.press(Key::ArrowRight);
    assert_eq!(Config::load().subtitle_position, Some(90));
    ui.press(Key::ArrowLeft);
    ui.press(Key::ArrowLeft);
    assert_eq!(Config::load().subtitle_position, None, "the bottom is the default");
}

/// The page's own field filters the rows as the top bar's box did, and Ctrl+F's request puts the
/// keyboard in it.
#[test]
fn the_pages_search_field_filters_and_is_asked_for() {
    let _config = ConfigDir::new("settings-field");
    let server = FixtureServer::start();
    let mut ui = settings_harness(&server);
    ui.step();
    let field = crate::views::settings::field_id();
    let ctx = ui.harness().ctx.clone();
    let page = ui.harness_mut().state_mut().page.as_mut().expect("the page is open");
    assert!(page.focus_search_field(&ctx), "the desktop page has a field");
    ui.step();
    assert_eq!(ctx.memory(|memory| memory.focused()), Some(field));

    ui.harness_mut()
        .input_mut()
        .events
        .push(egui::Event::Text("bitrate".to_owned()));
    ui.step();
    ui.step();
    assert!(
        ui.harness()
            .query_all_by_label("Max streaming bitrate")
            .next()
            .is_some()
    );
    assert!(
        ui.harness().query_all_by_label("Theme").next().is_none(),
        "filtered out"
    );

    // Esc clears it and lets the keyboard go.
    ui.press(Key::Escape);
    ui.step();
    assert!(ui.harness().query_all_by_label("Theme").next().is_some());
    assert_ne!(ctx.memory(|memory| memory.focused()), Some(field));
}

/// A section's own page (opened from the account menu at a desktop's width) gives the floating
/// bar its room at the top: its heading starts below the bar rather than under it.
#[test]
fn a_sections_own_page_starts_below_the_bar() {
    let _config = ConfigDir::new("settings-section-page");
    let server = FixtureServer::start();
    serve_the_users_settings(&server);
    let mut ui = PageHarness::sized(egui::vec2(1000., 700.), session(&server), |cx| {
        crate::views::open(Route::SettingsSection(Section::Appearance), cx)
    });
    ui.step_until("the section's heading", |harness| {
        harness.query_by_label("Appearance").is_some()
    });
    let heading = ui
        .harness()
        .query_all_by_label("Appearance")
        .find(|node| node.accesskit_node().role() == Role::Label)
        .map(|node| node.rect())
        .expect("the section's heading");
    assert!(
        heading.top() >= crate::layout::SPOTLIGHT_BAR_H,
        "the heading at {:?} is under the bar",
        heading.top()
    );
}

/// Home's settings are the device's: a switch per film or TV library leaves it out of Latest,
/// and flipping it back drops it from the list again. Either way `user_data` moves on, so Home
/// loads again with the change.
#[test]
fn a_library_switch_leaves_it_out_of_latest() {
    let _config = ConfigDir::new("settings-home-library");
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    let views: QueryResult<BaseItemDto> = fixture_json("user_views");
    let movies = views
        .items
        .iter()
        .find(|view| view.name == "Movies")
        .expect("the fixtures' film library")
        .id
        .clone();
    let mut ui = open_section(&server, "Home");
    ui.step_until("the library switches", |harness| {
        harness
            .query_by_role_and_label(Role::Switch, "Latest from Movies")
            .is_some()
    });
    assert!(
        ui.harness()
            .query_by_role_and_label(Role::Switch, "Latest from Playlists")
            .is_none(),
        "only film and TV libraries have one"
    );
    // The column eases to the section.
    ui.settle();
    let before = ui.state().services().user_data;
    ui.harness()
        .get_by_role_and_label(Role::Switch, "Latest from Movies")
        .click();
    ui.step();
    ui.step();
    assert_eq!(Config::load().home.latest_hidden, [movies]);
    assert!(ui.state().services().user_data > before, "Home loads again");
    ui.harness()
        .get_by_role_and_label(Role::Switch, "Latest from Movies")
        .click();
    ui.step();
    ui.step();
    assert!(Config::load().home.latest_hidden.is_empty());
}
