//! Shared widgets drawn on their own, outside any page: what they name to AccessKit and how
//! the keyboard reaches them.

use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT as _, Queryable};
use egui_material_icons::icons::{
    ICON_ARROW_UPWARD, ICON_CLOSE, ICON_DNS, ICON_GROUPS, ICON_SEARCH, ICON_SETTINGS, ICON_SHUFFLE,
};

use crate::ui_tests::build_harness;
use crate::widgets::avatar_row::{self, AvatarRow};
use crate::widgets::badge;
use crate::widgets::button::{self, Focus, State};
use crate::widgets::countdown_pill;
use crate::widgets::field;
use crate::widgets::list_row::{Handle, Handles, Leading, ListRow};
use crate::widgets::pill::{self, Mark};
use crate::widgets::popup;
use crate::widgets::prompt;
use crate::widgets::round_button::RoundButton;
use crate::widgets::state;
use crate::widgets::surface::{self, Kind};
use crate::widgets::toggle;

/// Each kind of notice shows its message as it was given and names its icon by the kind, so a
/// screen reader hears "Error" before the message rather than a colour it can't see.
#[test]
fn notices_name_their_kind_and_message() {
    let notices = [
        (Kind::Danger, "Wrong username or password."),
        (Kind::Info, "This server is starting up."),
        (Kind::Success, "Account removed."),
    ];
    let ui = build_harness(egui::vec2(400., 300.), (), move |ui, _| {
        for (kind, message) in notices {
            surface::notice(ui, kind, message);
        }
    });
    for (kind, message) in notices {
        assert!(ui.query_by_label(message).is_some(), "{message:?} isn't shown");
        assert!(
            ui.query_by_role_and_label(Role::Image, kind.label()).is_some(),
            "no {kind:?} icon"
        );
    }
}

/// The field, a button that skips focus, and one that takes it.
fn focus_harness() -> egui_kittest::Harness<'static, String> {
    build_harness(egui::vec2(400., 300.), String::new(), |ui, text| {
        let field = ui.text_edit_singleline(text);
        if ui.memory(|memory| memory.focused()).is_none() {
            field.request_focus();
        }
        button::brand(ui, "Skipped", 200., State::Ready, Focus::Skip);
        button::quiet(ui, "Reached", 200., State::Ready, Focus::Tab);
    })
}

/// Tab from a field passes over a cozy button made with `Focus::Skip` and lands on the next one
/// that takes focus, as a dialog needs (`widgets/dialog.rs`).
#[test]
fn tab_skips_a_cozy_button_that_stays_out_of_focus() {
    let mut ui = focus_harness();
    ui.run();
    assert!(
        ui.get_by_role(Role::TextInput).is_focused(),
        "the field doesn't start with the keyboard"
    );

    ui.key_press(egui::Key::Tab);
    ui.run();
    assert!(
        !ui.get_by_label("Skipped").is_focused(),
        "Tab stopped on the skipped button"
    );
    assert!(
        ui.get_by_label("Reached").is_focused(),
        "Tab didn't reach the next button"
    );
}

/// A skipped button still takes a click.
#[test]
fn a_cozy_button_that_skips_focus_still_clicks() {
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = clicked.clone();
    let mut ui = build_harness(egui::vec2(400., 200.), (), move |ui, _| {
        if button::brand(ui, "Skipped", 200., State::Ready, Focus::Skip).clicked() {
            seen.set(true);
        }
    });
    ui.run();
    ui.get_by_label("Skipped").click();
    ui.run();
    assert!(clicked.get(), "the click didn't register");
}

/// A round button names itself to AccessKit by its label, a toggle says whether it's on, and
/// the avatar button is named like the icon ones.
#[test]
fn round_buttons_name_themselves_and_toggles_say_whether_they_are_on() {
    let ui = build_harness(egui::vec2(400., 200.), (), |ui, _| {
        ui.horizontal(|ui| {
            RoundButton::icon(ICON_SETTINGS, "Settings").show(ui);
            RoundButton::icon(ICON_GROUPS, "Watch together").on(true).show(ui);
            RoundButton::icon(ICON_SHUFFLE, "Shuffle is off").on(false).show(ui);
            RoundButton::avatar("dev", "dev on Tabbyfin").show(ui);
        });
    });
    for name in ["Settings", "dev on Tabbyfin"] {
        let button = ui.get_by_role_and_label(Role::Button, name);
        assert_eq!(button.accesskit_node().toggled(), None, "{name:?} reads as a toggle");
    }
    let on = ui.get_by_role_and_label(Role::Button, "Watch together");
    assert_eq!(on.accesskit_node().toggled(), Some(Toggled::True));
    let off = ui.get_by_role_and_label(Role::Button, "Shuffle is off");
    assert_eq!(off.accesskit_node().toggled(), Some(Toggled::False));
}

/// A round button that skips focus (the search box's clear button, the SyncPlay panel's) is
/// passed over by Tab but still clicks; a disabled one takes no click.
#[test]
fn round_buttons_skip_focus_and_disabled_ones_ignore_clicks() {
    let clicks = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = clicks.clone();
    let mut ui = build_harness(egui::vec2(400., 200.), String::new(), move |ui, text| {
        let field = ui.text_edit_singleline(text);
        if ui.memory(|memory| memory.focused()).is_none() {
            field.request_focus();
        }
        ui.horizontal(|ui| {
            let skipped = RoundButton::icon(ICON_CLOSE, "Clear").focus(Focus::Skip).show(ui);
            let disabled = RoundButton::icon(ICON_ARROW_UPWARD, "Move up").enabled(false).show(ui);
            RoundButton::icon(ICON_SETTINGS, "Reached").show(ui);
            if skipped.clicked() || disabled.clicked() {
                seen.set(seen.get() + 1);
            }
        });
    });
    ui.run();
    ui.key_press(egui::Key::Tab);
    ui.run();
    assert!(
        !ui.get_by_label("Clear").is_focused(),
        "Tab stopped on the skipped button"
    );
    assert!(
        ui.get_by_label("Reached").is_focused(),
        "Tab didn't reach the next button"
    );

    ui.get_by_label("Clear").click();
    ui.run();
    ui.get_by_label("Move up").click();
    ui.run();
    assert_eq!(
        clicks.get(),
        1,
        "the skipped button should click and the disabled one not"
    );
}

/// A row with an action (a SyncPlay group to join) is one button named by its label: the
/// `brand` Join is part of it, not a second stop. People listed under a group are list items,
/// the user's own marked "you".
#[test]
fn an_action_row_is_one_button_and_people_are_list_items() {
    let joined = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = joined.clone();
    let mut ui = build_harness(egui::vec2(400., 300.), (), move |ui, _| {
        let names = ["ana", "bo"];
        let row = AvatarRow::new(&names, "Movie night", "ana and bo · Playing", "Join Movie night")
            .action("Join")
            .focus(Focus::Skip)
            .show(ui, true);
        if row.row.clicked() {
            seen.set(true);
        }
        avatar_row::person(ui, "dev", Some("you"));
        avatar_row::person(ui, "ana", None);
    });
    ui.run();
    assert!(ui.query_by_label("Join").is_none(), "the action is a second widget");
    ui.get_by_role_and_label(Role::Button, "Join Movie night").click();
    ui.run();
    assert!(joined.get(), "a click on the row didn't join");
    assert!(ui.query_by_role_and_label(Role::ListItem, "dev, you").is_some());
    assert!(ui.query_by_role_and_label(Role::ListItem, "ana").is_some());
}

/// A switch tells AccessKit it's a switch, by its name, with its state; a click and Space (once
/// Tab has put the keyboard on it) each flip it.
#[test]
fn a_switch_flips_by_click_and_space_and_names_its_state() {
    let mut ui = build_harness(egui::vec2(200., 100.), false, |ui, on| {
        toggle::switch_sized(ui, on, "Animations", toggle::SIZE);
    });
    ui.run();
    let toggled = |ui: &egui_kittest::Harness<'static, bool>| {
        ui.get_by_role_and_label(Role::Switch, "Animations")
            .accesskit_node()
            .toggled()
    };
    assert_eq!(toggled(&ui), Some(Toggled::False));

    ui.get_by_label("Animations").click();
    ui.run();
    assert!(*ui.state(), "a click turns it on");
    assert_eq!(toggled(&ui), Some(Toggled::True));

    ui.key_press(egui::Key::Tab);
    ui.run();
    assert!(ui.get_by_label("Animations").is_focused(), "Tab reaches it");
    ui.key_press(egui::Key::Space);
    ui.run();
    assert!(!*ui.state(), "Space turns it off");
    assert_eq!(toggled(&ui), Some(Toggled::False));
}

/// A row's handles exist only while it's active, say which one was pressed, stop at the list's
/// ends, and don't press the row under them.
#[test]
fn a_list_rows_handles_show_while_active_and_report_the_press() {
    #[derive(Default)]
    struct State {
        highlighted: bool,
        handle: Option<Handle>,
        row_clicks: usize,
    }
    let mut ui = build_harness(egui::vec2(400., 200.), State::default(), |ui, state| {
        let row = ListRow::new("Sintel")
            .compact()
            .leading(Leading::Number(2))
            .handles(Handles { up: false, down: true }, "Remove (Delete)")
            .highlighted(state.highlighted)
            .role(Role::MenuItem)
            .label("Sintel, playing")
            .show(ui);
        state.handle = row.handle.or(state.handle);
        state.row_clicks += usize::from(row.row.clicked());
    });
    assert!(ui.query_by_role_and_label(Role::MenuItem, "Sintel, playing").is_some());
    assert!(ui.query_by_label("Move down (Alt+Down)").is_none());

    ui.state_mut().highlighted = true;
    ui.run();
    assert!(ui.get_by_label("Move up (Alt+Up)").accesskit_node().is_disabled());
    ui.get_by_label("Move down (Alt+Down)").click();
    ui.run();
    assert_eq!(ui.state().handle, Some(Handle::Down));
    assert_eq!(ui.state().row_clicks, 0);
}

/// A dialog's row reads its detail too, and a click lands on the row.
#[test]
fn a_sunk_list_row_clicks_and_reads_its_detail() {
    let mut ui = build_harness(egui::vec2(400., 200.), 0, |ui, clicks| {
        let row = ListRow::new("Road trip")
            .sunk()
            .detail(Some("12 items"))
            .label("Road trip, 12 items")
            .no_hover()
            .show(ui);
        *clicks += usize::from(row.row.clicked());
    });
    ui.get_by_role_and_label(Role::Button, "Road trip, 12 items").click();
    ui.run();
    assert_eq!(*ui.state(), 1);
}

/// A filter's state reaches a screen reader, not just its colour and icon, and a tag and a label
/// read as text rather than as something to press.
#[test]
fn pills_and_labels_name_themselves() {
    let ui = build_harness(egui::vec2(400., 200.), (), |ui, _| {
        pill::filter(ui, "Drama", Mark::Off, false);
        pill::filter(ui, "Comedy", Mark::Included, false);
        pill::filter(ui, "Horror", Mark::Excluded, false);
        pill::tag(ui, "dystopia");
        badge::label(ui, "Transcoding", egui::Color32::BLACK, egui::Color32::WHITE);
    });
    for name in ["Drama", "Comedy, included", "Horror, excluded"] {
        assert!(ui.query_by_role_and_label(Role::Button, name).is_some(), "{name}");
    }
    for name in ["dystopia", "Transcoding"] {
        assert!(ui.query_by_role_and_label(Role::Label, name).is_some(), "{name}");
    }
}

/// A countdown pill is a button named by its label, and its ring stays between empty and full
/// whatever the position, including a span that has no length.
#[test]
fn a_countdown_pill_is_a_button_and_its_progress_stays_in_range() {
    let colours = countdown_pill::Colours {
        fill: egui::Color32::WHITE,
        hover: egui::Color32::WHITE,
        ink: egui::Color32::BLACK,
        track: egui::Color32::GRAY,
    };
    let mut ui = build_harness(egui::vec2(400., 200.), 0, move |ui, clicks| {
        let pill = countdown_pill::show(ui, "Skip intro", ICON_CLOSE, Some(0.35), colours);
        *clicks += usize::from(pill.clicked());
    });
    ui.get_by_role_and_label(Role::Button, "Skip intro").click();
    ui.run();
    assert_eq!(*ui.state(), 1);

    assert_eq!(countdown_pill::progress(5., 0., 10.), 0.5);
    assert_eq!(countdown_pill::progress(-1., 0., 10.), 0.);
    assert_eq!(countdown_pill::progress(11., 0., 10.), 1.);
    assert_eq!(countdown_pill::progress(5., 5., 5.), 1.);
}

/// The prompts' buttons: the close button and a quiet pill are buttons named by their labels,
/// and a note's action is the note's one button, its text a label beside it.
#[test]
fn a_prompts_close_and_a_notes_action_are_buttons() {
    let close = prompt::Close {
        ink: egui::Color32::WHITE,
        outline: egui::Color32::GRAY,
        hover: egui::Color32::DARK_GRAY,
    };
    let quiet = prompt::Quiet {
        ink: egui::Color32::WHITE,
        outline: egui::Color32::GRAY,
        hover: egui::Color32::DARK_GRAY,
    };
    let note = prompt::Note {
        frame: egui::Frame::new(),
        ink: egui::Color32::WHITE,
        action: egui::Color32::WHITE,
        action_hover: egui::Color32::WHITE,
        action_ink: egui::Color32::BLACK,
    };
    let mut ui = build_harness(egui::vec2(500., 200.), [0; 3], move |ui, clicks| {
        clicks[0] += usize::from(prompt::close(ui, "Dismiss", close).clicked());
        clicks[1] += usize::from(prompt::quiet(ui, "Cancel", quiet).clicked());
        clicks[2] += usize::from(prompt::note(ui, "Resumed from 12:04", ICON_CLOSE, "Start over", note).clicked());
    });
    assert!(ui.query_by_role_and_label(Role::Label, "Resumed from 12:04").is_some());
    ui.get_by_role_and_label(Role::Button, "Dismiss").click();
    ui.run();
    ui.get_by_role_and_label(Role::Button, "Cancel").click();
    ui.run();
    ui.get_by_role_and_label(Role::Button, "Start over").click();
    ui.run();
    assert_eq!(*ui.state(), [1, 1, 1]);
}

/// A round button with its own tooltip keeps its label as its name, so the player's buttons say
/// "Back" while their tooltips add the key.
#[test]
fn a_round_buttons_tooltip_doesnt_change_its_name() {
    let ui = build_harness(egui::vec2(200., 100.), (), |ui, _| {
        RoundButton::icon(ICON_CLOSE, "Back")
            .tooltip("Back (Esc)")
            .focus(Focus::Skip)
            .show(ui);
    });
    assert!(ui.query_by_role_and_label(Role::Button, "Back").is_some());
    assert!(ui.query_by_label("Back (Esc)").is_none());
}

/// A link is a `Link` named without the › it draws, and a click on it registers.
#[test]
fn a_link_names_its_label_without_the_arrow_and_clicks() {
    let mut ui = build_harness(egui::vec2(400., 200.), 0, |ui, clicks| {
        *clicks += usize::from(button::link(ui, "Languages", "sm").clicked());
    });
    assert!(ui.query_by_role_and_label(Role::Link, "Languages").is_some());
    assert!(ui.query_by_label("Languages ›").is_none(), "the arrow is its name");
    ui.get_by_role_and_label(Role::Link, "Languages").click();
    ui.run();
    assert_eq!(*ui.state(), 1);
}

/// A field with an icon at its left end starts its text after the icon's room, so the two don't
/// overlap.
#[test]
fn a_leading_icon_leaves_the_fields_text_room() {
    #[derive(Default)]
    struct State {
        text: String,
        text_left: f32,
        room: f32,
    }
    let mut ui = build_harness(egui::vec2(400., 200.), State::default(), |ui, state| {
        let mut text = std::mem::take(&mut state.text);
        let field = field::with_leading(ui, egui::Id::unique("search"), &mut text, "Find a genre or tag");
        let shown = field.show(ui);
        field::leading(ui, &shown.response, ICON_SEARCH);
        state.text = text;
        state.text_left = shown.galley_pos.x;
        state.room = shown.response.rect.left() + field::leading_room(ui);
    });
    ui.state_mut().text = "drama".to_owned();
    ui.run();
    let state = ui.state();
    assert!(
        state.text_left >= state.room,
        "the text runs under the icon: {} is left of {}",
        state.text_left,
        state.room
    );
}

/// A tag with an icon is named by its name alone, the icon left to itself.
#[test]
fn an_icon_tag_reads_as_its_name() {
    let ui = build_harness(egui::vec2(400., 200.), (), |ui, _| {
        pill::icon_tag(ui, ICON_DNS, "Jellyfin server");
    });
    assert!(ui.query_by_role_and_label(Role::Label, "Jellyfin server").is_some());
}

/// The compact empty state shows its message under its icon.
#[test]
fn an_icon_message_shows_its_message() {
    let ui = build_harness(egui::vec2(320., 200.), (), |ui, _| {
        state::icon_message(ui, ICON_GROUPS, "No one is watching together right now.");
    });
    assert!(ui.query_by_label("No one is watching together right now.").is_some());
}

/// A panel's heading shows its title, and its status beside it.
#[test]
fn a_panel_heading_shows_its_title_and_status() {
    let ui = build_harness(egui::vec2(340., 200.), (), |ui, _| {
        popup::panel_heading(
            ui,
            "Watch together",
            Some(("Playing", egui::Color32::GREEN)),
            "Play in sync with others on this server.",
        );
    });
    assert!(ui.query_by_label("Watch together").is_some());
    assert!(ui.query_by_label("Playing").is_some());
}

/// A select over a list longer than its menu opens scrolled to the checked choice, on a sheet
/// with touch and in the panel hung from its box without, so the choice isn't a scroll away.
#[test]
fn a_long_select_opens_at_its_choice() {
    for touch in [true, false] {
        let labels: Vec<String> = (0..80).map(|index| format!("Language {index}")).collect();
        let mut ui = build_harness(egui::vec2(400., 700.), (), move |ui, _| {
            crate::layout::set_touch(ui.ctx(), touch);
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            let id = ui.make_persistent_id("long");
            crate::widgets::select::select(ui, id, 200., "Language", &labels, 60, false);
        });
        ui.get_by_role_and_label(Role::ComboBox, "Language").click();
        for _ in 0..30 {
            ui.step();
        }
        let window = ui.ctx.input(|input| input.viewport_rect());
        let checked = ui.get_by_label("Language 60").rect();
        assert!(window.contains_rect(checked), "touch {touch}: {checked:?} off screen");
    }
}

/// A long menu has a filter field that has the keyboard as it opens: typing narrows the rows,
/// Enter picks the first match, and the keyboard goes back to the select once it has.
#[test]
fn typing_filters_a_long_select() {
    let labels: Vec<String> = (0..80).map(|index| format!("Language {index}")).collect();
    let mut ui = build_harness(egui::vec2(400., 700.), 60usize, move |ui, selected| {
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let id = ui.make_persistent_id("long");
        let (_, chosen) = crate::widgets::select::select(ui, id, 200., "Language", &labels, *selected, true);
        if let Some(chosen) = chosen {
            *selected = chosen;
        }
    });
    // Opened from the keyboard, as a Settings picker is.
    ui.key_press(egui::Key::Tab);
    ui.key_press(egui::Key::Enter);
    ui.run();
    ui.event(egui::Event::Text("uage 7".into()));
    ui.run();
    let shown: Vec<String> = ui
        .query_all_by_role(Role::MenuItemRadio)
        .filter_map(|node| node.accesskit_node().label())
        .collect();
    assert_eq!(shown.len(), 11, "Language 7 and 70 to 79, not {shown:?}");
    ui.key_press(egui::Key::ArrowDown);
    ui.key_press(egui::Key::Enter);
    ui.run();
    assert_eq!(*ui.state(), 70, "Down from the first match, then Enter");
    assert!(ui.query_by_label("Language 3").is_none(), "the menu closed");
    assert!(
        ui.get_by_role_and_label(Role::ComboBox, "Language")
            .accesskit_node()
            .is_focused(),
        "the keyboard is back on the select"
    );

    // Nothing matching says so.
    ui.get_by_role_and_label(Role::ComboBox, "Language").click();
    ui.run();
    ui.event(egui::Event::Text("Klingon".into()));
    ui.run();
    assert!(ui.query_by_label_contains("Nothing matches").is_some());
    // Esc closes it from the field.
    ui.key_press(egui::Key::Escape);
    ui.run();
    assert!(
        ui.query_by_label_contains("Nothing matches").is_none(),
        "the menu closed"
    );
}

/// Two stepper rows in one `ui`, as the player's Subtitles tab draws them: a click on one row's
/// + changes that row's value and not the other's.
#[test]
fn stepper_rows_in_one_ui_do_not_share_their_buttons() {
    use crate::widgets::stepper::{self, Colours, Step};

    let mut ui = build_harness(egui::vec2(400., 200.), (0, 0), |ui, (delay, size)| {
        let colours = Colours {
            fill: egui::Color32::DARK_GRAY,
            hover: egui::Color32::GRAY,
            ink: egui::Color32::WHITE,
            ink_muted: egui::Color32::LIGHT_GRAY,
        };
        if stepper::row(ui, "Delay", None, &delay.to_string(), false, colours) == Some(Step::Up) {
            *delay += 1;
        }
        if stepper::row(ui, "Size", None, &size.to_string(), false, colours) == Some(Step::Up) {
            *size += 1;
        }
    });
    ui.run();
    ui.get_by_label("Increase size").click();
    ui.run();
    assert_eq!(*ui.state(), (0, 1), "only the second row changed");
    ui.get_by_label("Increase delay").click();
    ui.run();
    assert_eq!(*ui.state(), (1, 1), "and only the first, now");
}

/// The painted extent of what the button drew in a frame: the shapes after its mark
/// (`motion::shapes_from`, a `Noop`), so not the harness's background, and within `area`, so
/// not its tooltip.
fn painted(harness: &egui_kittest::Harness<'_>, area: egui::Rect) -> egui::Rect {
    harness
        .output()
        .shapes
        .iter()
        .skip_while(|clipped| !matches!(clipped.shape, egui::Shape::Noop))
        .map(|clipped| clipped.shape.visual_bounding_rect())
        .filter(|rect| rect.is_positive() && area.contains_rect(*rect))
        .fold(egui::Rect::NOTHING, |all, rect| all.union(rect))
}

/// Held down by the pointer, a button sinks to `motion::PRESS_SCALE` about its centre, and
/// comes back up when it's let go: the frosted round ones of the bar and egui's own buttons
/// (the brand and quiet ones) alike.
#[test]
fn a_held_button_sinks_and_comes_back() {
    type Draw = fn(&mut egui::Ui);
    let buttons: [(&str, Draw); 2] = [
        ("frosted round", |ui| {
            button::frosted_round(ui, ICON_SEARCH, "Search", 44., 22., None, false);
        }),
        ("brand", |ui| {
            button::brand(ui, "Save", 160., State::Ready, Focus::Tab);
        }),
    ];
    for (name, draw) in buttons {
        let mut harness = crate::ui_tests::harness_builder(egui::vec2(300., 120.))
            .with_step_dt(1. / 60.)
            .build_ui(draw);
        harness
            .ctx
            .global_style_mut(|style| style.animation_time = egui::Style::default().animation_time);
        harness.step();
        let area = painted(&harness, egui::Rect::EVERYTHING).expand(4.);
        harness.hover_at(area.center());
        harness.step();
        let rest = painted(&harness, area);
        harness.drag_at(rest.center());
        for _ in 0..20 {
            harness.step();
        }
        let held = painted(&harness, area);
        let scale = held.width() / rest.width();
        assert!(
            (scale - crate::motion::PRESS_SCALE).abs() < 0.01,
            "{name}: held at {scale} of its size"
        );
        assert!(
            (held.center() - rest.center()).length() < 0.5,
            "{name}: about its centre"
        );
        harness.event(egui::Event::PointerButton {
            pos: rest.center(),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        for _ in 0..20 {
            harness.step();
        }
        let back = painted(&harness, area);
        assert!((back.width() - rest.width()).abs() < 0.01, "{name}: back to its size");
    }
}

/// A frosted round button is a button to the keyboard too: Tab reaches it and Enter presses it,
/// as on a phone's floating top row.
#[test]
fn the_frosted_round_button_takes_the_keyboard() {
    let pressed = std::rc::Rc::new(std::cell::Cell::new(false));
    let flag = pressed.clone();
    let mut harness = build_harness(egui::vec2(300., 120.), (), move |ui, ()| {
        if button::frosted_round(ui, ICON_SEARCH, "Search", 44., 22., None, false).clicked() {
            flag.set(true);
        }
    });
    harness.step();
    harness.key_press(egui::Key::Tab);
    harness.step();
    assert!(
        harness.get_by_role_and_label(Role::Button, "Search").is_focused(),
        "Tab reaches the frosted button"
    );
    harness.key_press(egui::Key::Enter);
    harness.step();
    assert!(pressed.get(), "Enter pressed the focused button");
}
