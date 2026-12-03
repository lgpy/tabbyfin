//! The signed-in shell's bar through the keyboard and the pointer, on a desktop window: Up from
//! a page's first row moves the keyboard into the bar, the arrows walk its tabs and buttons and
//! Enter presses what they leave it on, the tabs open their pages, the account menu opens
//! Downloads and Settings, and the bar slides out of the way while the page scrolls down.
//!
//! What the bar highlights is painted rather than exposed to AccessKit, so a test checks what a
//! press does: the search page taking the box, a library opening, the page's own cursor still
//! where it was.

use egui::accesskit::{Role, Toggled};
use egui::{Event, Id, Key, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use jellyfin::models::{AuthenticationResult, BaseItemDto, PublicSystemInfo, QueryResult};

use crate::config::Config;
use crate::keys::{self, Press, Scope};
use crate::nav::Route;
use crate::services::Services;
use crate::session::Session;
use crate::ui_tests::{ConfigDir, FixtureServer, block_on, build_harness, fixture_json, session, step_until};
use crate::views::PageCx;
use crate::views::shell::Shell;

/// The window the bar is driven in: a desktop, wide enough for the whole bar.
const WINDOW: egui::Vec2 = egui::vec2(1200., 800.);

/// The search box's id: the keyboard is in the box while egui's memory says it has the focus.
/// The search page's own field, which Search and Ctrl+F put the keyboard in on a desktop.
const SEARCH_ID: &str = "search_page_field";

/// The signed-in shell as the app runs it, carrying the keys the app took into the frame.
struct ShellRun {
    session: Option<Session>,
    /// Whether the services are the offline ones (a server that couldn't be reached).
    offline: bool,
    services: Option<Services>,
    shell: Option<Shell>,
    /// The presses [`keys::take`] took from egui, for the next frame.
    keys: Vec<Press>,
}

impl ShellRun {
    fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.services.is_none() {
            let session = self.session.take().expect("the session is taken once");
            super::assert_config_dir();
            self.services = Some(if self.offline {
                Services::offline(session, &ctx)
            } else {
                Services::new(session, &ctx)
            });
        }
        let services = self.services.as_mut().expect("the services are made");
        services.tick(&ctx);
        let mut nav = Vec::new();
        let mut cx = PageCx {
            ctx: &ctx,
            services,
            nav: &mut nav,
            render_state: None,
        };
        let shell = self.shell.get_or_insert_with(|| Shell::new(&mut cx));
        let presses = std::mem::take(&mut self.keys);
        shell.show(ui, presses, &mut cx);
    }
}

/// The shell in a harness, with keys routed as `App::raw_input_hook` and the shell route them.
struct Bar {
    harness: Harness<'static, ShellRun>,
}

impl Bar {
    fn new(server: &FixtureServer) -> Self {
        Self::with(server, false)
    }

    fn with(server: &FixtureServer, offline: bool) -> Self {
        Self::sized(server, offline, WINDOW)
    }

    /// A shell in a window of `size`: a short one scrolls sooner, for the bar's slide.
    fn sized(server: &FixtureServer, offline: bool, size: egui::Vec2) -> Self {
        let run = ShellRun {
            session: Some(session(server)),
            offline,
            services: None,
            shell: None,
            keys: Vec::new(),
        };
        let mut harness = build_harness(size, run, |ui, run| run.show(ui));
        harness.step();
        Self { harness }
    }

    /// A shell with the animations setting on, as the app's default has it, stepping a 60 fps
    /// frame at a time so a fade takes the frames it would.
    fn animated(server: &FixtureServer) -> Self {
        let run = ShellRun {
            session: Some(session(server)),
            offline: false,
            services: None,
            shell: None,
            keys: Vec::new(),
        };
        let mut harness = crate::ui_tests::harness_builder(WINDOW)
            .with_step_dt(1. / 60.)
            .build_ui_state(|ui, run: &mut ShellRun| run.show(ui), run);
        harness
            .ctx
            .global_style_mut(|style| style.animation_time = egui::Style::default().animation_time);
        harness.step();
        Self { harness }
    }

    fn press(&mut self, key: Key) {
        self.press_modifiers(Modifiers::NONE, key);
    }

    /// A key press with its release, taken from egui's input the way `App::raw_input_hook` takes
    /// them when no widget, menu or popup has the keyboard.
    fn press_modifiers(&mut self, modifiers: Modifiers, key: Key) {
        let ctx = self.harness.ctx.clone();
        let scopes: Vec<Scope> = self
            .harness
            .state()
            .shell
            .as_ref()
            .map(|shell| shell.scopes(&ctx))
            .unwrap_or_else(|| vec![Scope::Shell]);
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

    /// Types `text` into whatever has the keyboard, as a keyboard does: a text field takes it.
    fn type_text(&mut self, text: &str) {
        self.harness.input_mut().events.push(egui::Event::Text(text.to_owned()));
        self.harness.step();
    }

    /// A wheel over the page's middle, `delta` points down (negative scrolls down the page).
    fn wheel(&mut self, delta: f32) {
        let middle = self.harness.ctx.content_rect().center();
        self.harness.hover_at(middle);
        self.harness.step();
        self.harness.input_mut().events.push(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., delta),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        });
        self.harness.step();
    }

    /// What egui's memory says has the keyboard.
    fn focused(&self) -> Option<Id> {
        self.harness.ctx.memory(|memory| memory.focused())
    }

    fn step(&mut self) {
        self.harness.step();
    }

    #[track_caller]
    fn step_until(&mut self, what: &str, done: impl FnMut(&Harness<'static, ShellRun>) -> bool) {
        step_until(&mut self.harness, what, done);
    }

    /// Steps frames until the bar's `label` is at `y` or above it: the bar slides up as the page
    /// scrolls down, and its buttons go with it.
    #[track_caller]
    fn step_until_tab_top(&mut self, label: &str, at_most: f32) {
        self.step_until("the bar to slide", |harness| {
            harness
                .query_by_role_and_label(Role::Tab, label)
                .is_some_and(|tab| tab.rect().top() <= at_most)
        });
    }
}

/// A mocked server with the fixtures Home's shelves ask for, and the movies a library or the
/// results page lists.
fn home_server() -> FixtureServer {
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    server.json("GET", "/Items", "items_movies");
    server.json("GET", "/Items/Filters", "item_filters");
    server
}

/// A config with the update check off, so the shell asks GitHub for nothing.
fn config_dir(name: &str) -> ConfigDir {
    let dir = ConfigDir::new(name);
    Config {
        check_for_updates: Some(false),
        ..Config::default()
    }
    .save()
    .expect("the test's config saves");
    dir
}

/// The shell on Home, its hero loaded and the cursor away.
fn home(server: &FixtureServer) -> Bar {
    let mut bar = Bar::new(server);
    bar.step_until("Home's hero", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    bar
}

/// The libraries' names, in the server's order: a tab each, after Home.
fn libraries() -> Vec<String> {
    let views: QueryResult<BaseItemDto> = fixture_json("user_views");
    views.items.into_iter().map(|view| view.name).collect()
}

/// Up past Home's first row has nowhere to go on the page, so the shell takes the keyboard for
/// the bar, which starts on the open tab (Home).
#[test]
fn up_from_homes_first_row_takes_the_keyboard_into_the_bar() {
    let _config = config_dir("shell-up-to-bar");
    let server = home_server();
    let mut bar = home(&server);

    // The first key only shows the cursor; it starts on the hero's Play.
    bar.press(Key::Enter);
    bar.press(Key::ArrowUp);
    bar.press(Key::Enter);
    assert!(
        bar.harness.query_by_role_and_label(Role::Button, "Playback").is_none(),
        "Enter on Home's tab doesn't open anything"
    );
    assert!(
        bar.harness.query_by_role_and_label(Role::Button, "Details").is_some(),
        "still Home"
    );
}

/// The bar has a tab per library view, in the server's order, between Home and Favorites.
#[test]
fn the_bar_has_a_tab_per_library_between_home_and_favorites() {
    let _config = config_dir("shell-tabs");
    let server = home_server();
    let bar = home(&server);
    let tabs: Vec<String> = bar
        .harness
        .query_all_by_role(Role::Tab)
        .filter_map(|node| node.accesskit_node().label())
        .collect();
    let mut expected = vec!["Home".to_owned()];
    expected.extend(libraries());
    expected.push("Favorites".to_owned());
    assert_eq!(tabs, expected);
    // Home's tab is the open one on Home.
    assert_eq!(
        bar.harness
            .get_by_role_and_label(Role::Tab, "Home")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
}

/// A library's tab opens its page, and is the open tab while it's on top.
#[test]
fn a_library_tab_opens_its_page() {
    let _config = config_dir("shell-library-tab");
    let server = home_server();
    let mut bar = home(&server);
    let library = &libraries()[0];
    bar.harness.get_by_role_and_label(Role::Tab, library).click();
    bar.step_until("the library", |harness| {
        harness.query_by_role_and_label(Role::ComboBox, "Sort").is_some()
    });
    assert_eq!(
        bar.harness
            .get_by_role_and_label(Role::Tab, library)
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
    assert_eq!(
        bar.harness
            .get_by_role_and_label(Role::Tab, "Home")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
    // Back appears once there's a page to go back to, and the Home tab returns.
    assert!(bar.harness.query_by_label("Back").is_some());
}

/// With the animations on, the tab being left fades out before the new tab's page comes in:
/// Home is still drawn for the frames after the click, then gone, and the library is open.
#[test]
fn a_tab_switch_fades_the_tab_it_left_out_first() {
    let _config = config_dir("shell-tab-turn");
    let server = home_server();
    let mut bar = Bar::animated(&server);
    bar.step_until("Home's hero", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    let library = libraries()[0].clone();
    bar.harness.get_by_role_and_label(Role::Tab, &library).click();
    bar.step_until("the switch", |harness| {
        harness
            .get_by_role_and_label(Role::Tab, &library)
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    });
    // The tab has switched, and for the next frames Home is still drawn as it fades, drifting
    // left, away from the tab picked on its right.
    let details = |bar: &Bar| {
        bar.harness
            .query_by_role_and_label(Role::Button, "Details")
            .map(|node| node.rect().left())
    };
    let at_rest = details(&bar).expect("Home is still drawn the frame of the switch");
    bar.step();
    bar.step();
    bar.step();
    let drifted = details(&bar).expect("Home fades out rather than vanishing");
    assert!(
        drifted < at_rest,
        "Home drifts left as it goes: {drifted} from {at_rest}"
    );
    bar.step_until("Home to fade out and the library to open", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_none()
            && harness.query_by_role_and_label(Role::ComboBox, "Sort").is_some()
    });
}

/// The arrows move along the bar and stop at either end: Left on the first tab stays there, and
/// Right walks the tabs, then Search, which opens the search page with the box taking the
/// keyboard.
#[test]
fn the_arrows_walk_the_bar_and_stop_at_its_ends() {
    let _config = config_dir("shell-arrows");
    let server = home_server();
    let mut bar = home(&server);

    // The first key only shows the cursor, where it was: the hero's Resume.
    bar.press(Key::Enter);
    bar.press(Key::ArrowUp);
    assert_eq!(
        bar.harness.state().shell.as_ref().and_then(Shell::bar_item),
        Some("Tab(0)".to_owned()),
        "the bar starts on Home's tab"
    );
    // Left on the first tab stays there.
    bar.press(Key::ArrowLeft);
    assert_eq!(
        bar.harness.state().shell.as_ref().and_then(Shell::bar_item),
        Some("Tab(0)".to_owned())
    );

    // Right past the libraries and Favorites reaches Search: Enter opens the results page and
    // puts the keyboard in its box.
    for _ in 0..(libraries().len() + 2) {
        bar.press(Key::ArrowRight);
    }
    assert_eq!(
        bar.harness.state().shell.as_ref().and_then(Shell::bar_item),
        Some("Search".to_owned())
    );
    bar.press(Key::Enter);
    bar.step();
    assert_eq!(
        bar.focused(),
        Some(Id::unique(SEARCH_ID)),
        "the search page's field has the keyboard"
    );
}

/// Down in the bar gives the keyboard back to the page with its cursor where it was.
#[test]
fn down_in_the_bar_returns_to_the_page_with_the_cursor_in_place() {
    let _config = config_dir("shell-down-to-page");
    let server = home_server();
    let mut bar = home(&server);

    // The cursor goes from Resume to Details, up into the bar, down again: Enter opens the
    // hero's item rather than playing it.
    bar.press(Key::Enter);
    bar.press(Key::ArrowRight);
    bar.press(Key::ArrowUp);
    bar.press(Key::ArrowDown);
    bar.press(Key::Enter);
    bar.step_until("the item's page", |harness| harness.query_by_label("Back").is_some());
    // Details opened the hero's item rather than playing it: no negotiation asked the server.
    let resume: QueryResult<BaseItemDto> = fixture_json("resume");
    let first = &resume.items[0];
    assert_eq!(server.requests("POST", &format!("/Items/{}/PlaybackInfo", first.id)), 0);
}

/// Settings is in the account menu now: from the keyboard, the bar's account opens it, Down
/// reaches Settings and Enter opens it; Esc goes back to the page.
#[test]
fn settings_is_in_the_account_menu() {
    let _config = config_dir("shell-settings");
    let server = home_server();
    let mut bar = home(&server);

    open_account_menu(&mut bar);
    bar.press(Key::ArrowDown);
    bar.press(Key::Enter);
    bar.step_until("Settings", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_some()
    });

    bar.press(Key::Escape);
    bar.step_until("Home again", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_none()
            && harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
}

/// With the animations on, going back to a page draws it where it was on the first frame back:
/// it doesn't rise in again, as going back is too frequent to wait on.
#[test]
fn going_back_doesnt_play_the_page_in_again() {
    let _config = config_dir("shell-back-settled");
    let server = home_server();
    server.json("GET", "/Items", "items_movies");
    let mut bar = Bar::animated(&server);
    bar.step_until("Home's hero", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    // Home's own entry, over.
    for _ in 0..60 {
        bar.step();
    }
    let at_rest = bar.harness.get_by_role_and_label(Role::Button, "Details").rect().top();

    open_account_menu_clicked(&mut bar);
    bar.harness.get_by_role_and_label(Role::Button, "Downloads").click();
    bar.step_until("the downloads page", |harness| {
        harness.query_by_label_contains("Nothing downloaded").is_some()
    });
    bar.harness.get_by_role_and_label(Role::Button, "Back").click();
    bar.step_until("Home again", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    let back = bar.harness.get_by_role_and_label(Role::Button, "Details").rect().top();
    assert_eq!(back, at_rest, "Home is in place on its first frame back, not rising");
}

/// The account menu's rows: Downloads and Settings open their pages, and Settings is on it.
#[test]
fn the_account_menu_opens_downloads_and_settings() {
    let _config = config_dir("shell-account-pages");
    let server = home_server();
    server.json("GET", "/Items", "items_movies");
    let mut bar = home(&server);

    open_account_menu_clicked(&mut bar);
    bar.harness.get_by_role_and_label(Role::Button, "Downloads").click();
    bar.step_until("the downloads page", |harness| {
        harness.query_by_label_contains("Nothing downloaded").is_some()
    });
    assert!(
        bar.harness.query_by_role_and_label(Role::Button, "Sign out").is_none(),
        "the menu closed"
    );
    bar.harness.get_by_role_and_label(Role::Button, "Back").click();
    bar.step_until("Home again", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });

    open_account_menu_clicked(&mut bar);
    bar.harness.get_by_role_and_label(Role::Button, "Settings").click();
    bar.step_until("Settings", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_some()
    });
}

/// The bar's Back button pops the page it opened, as Esc does. It's the app's icon, in its
/// place (centred 48 in from the window's left, as on Home), so nothing in the bar moves when
/// there's a page to go back to.
#[test]
fn the_back_button_pops_a_pushed_page() {
    let _config = config_dir("shell-back-button");
    let server = home_server();
    let mut bar = home(&server);
    let home_tab = bar.harness.get_by_role_and_label(Role::Tab, "Home").rect();
    let library = &libraries()[0];
    bar.harness.get_by_role_and_label(Role::Tab, library).click();
    bar.step_until("the library", |harness| {
        harness.query_by_role_and_label(Role::ComboBox, "Sort").is_some()
    });
    let back = bar.harness.get_by_label("Back").rect();
    assert!(
        (back.center().x - 48.).abs() < 1.,
        "Back is where the icon is: {back:?}"
    );
    assert_eq!(
        bar.harness.get_by_role_and_label(Role::Tab, "Home").rect(),
        home_tab,
        "the tabs stay put"
    );

    bar.harness.get_by_label("Back").click();
    bar.step_until("Home again", |harness| {
        harness.query_by_role_and_label(Role::ComboBox, "Sort").is_none()
            && harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    assert!(bar.harness.query_by_label("Back").is_none(), "Home is at the bottom");
}

/// The bar slides up out of the window as the page scrolls down, and comes back as it scrolls
/// up. The window is short, so Home's hero alone has the page scrolling.
#[test]
fn the_bar_hides_on_scroll_down_and_returns_on_scroll_up() {
    let _config = config_dir("shell-bar-scroll");
    let server = home_server();
    let mut bar = Bar::sized(&server, false, egui::vec2(1200., 420.));
    bar.step_until("Home's hero", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    let tab = bar.harness.get_by_role_and_label(Role::Tab, "Home").rect();
    assert!(tab.top() > 0., "the bar starts in the window");

    // A run of wheels down the page hides it.
    for _ in 0..8 {
        bar.wheel(-220.);
    }
    bar.step_until("the bar hidden", |harness| {
        harness.state().shell.as_ref().is_some_and(Shell::bar_hidden)
    });
    bar.step_until_tab_top("Home", 0.);
    let hidden = bar.harness.get_by_role_and_label(Role::Tab, "Home").rect();
    assert!(
        hidden.bottom() <= 0.,
        "the bar slid out of the window: {}",
        hidden.bottom()
    );

    // Any scroll up brings it back.
    for _ in 0..8 {
        bar.wheel(220.);
    }
    bar.step_until("the bar back", |harness| {
        harness.state().shell.as_ref().is_some_and(|shell| !shell.bar_hidden())
    });
    bar.step_until("its buttons in place", |harness| {
        harness
            .query_by_role_and_label(Role::Tab, "Home")
            .is_some_and(|tab| tab.rect().top() >= 0.)
    });
}

/// Ctrl+F puts the keyboard in the search box from wherever it was; typing there opens the
/// results with the term, and they're a page of their own, so Back appears.
#[test]
fn ctrl_f_puts_the_keyboard_in_the_search_box_and_typing_searches() {
    let _config = config_dir("shell-search");
    let server = home_server();
    let mut bar = home(&server);
    assert!(
        bar.harness.query_by_label("Back").is_none(),
        "Home is at the bottom of the stack"
    );

    let ctrl = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    bar.press_modifiers(ctrl, Key::F);
    bar.step();
    assert_eq!(
        bar.focused(),
        Some(Id::unique(SEARCH_ID)),
        "the search page's field has the keyboard"
    );

    bar.type_text("movie");
    bar.step_until("the results", |harness| {
        harness
            .query_by_role_and_label(Role::Button, "Second Movie (2025)")
            .is_some()
    });
    assert!(bar.harness.query_by_label("Back").is_some(), "the results are on top");
    assert!(
        bar.harness
            .query_all_by_value("movie")
            .any(|node| node.accesskit_node().role() == Role::TextInput),
        "the box holds the term"
    );
}

/// Settings has its search field in the page and the shell floats no box over it: one text
/// field on screen, which Ctrl+F puts the keyboard in.
#[test]
fn settings_has_its_own_search_field_which_ctrl_f_focuses() {
    let _config = config_dir("shell-settings-search");
    let server = home_server();
    let mut bar = home(&server);
    open_account_menu_clicked(&mut bar);
    bar.harness.get_by_role_and_label(Role::Button, "Settings").click();
    bar.step_until("Settings", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_some()
    });
    bar.step();
    assert_eq!(
        bar.harness.query_all_by_role(Role::TextInput).count(),
        1,
        "the page's field, and no box from the shell"
    );

    let ctrl = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    bar.press_modifiers(ctrl, Key::F);
    bar.step();
    assert_eq!(bar.focused(), Some(crate::views::settings::field_id()));
    assert!(
        bar.harness.query_by_label("Back").is_some(),
        "still on Settings: Ctrl+F opened no results page"
    );
}

/// The account menu from the keyboard: Up into the bar, Right along to the account, Enter. Its
/// first row is highlighted.
fn open_account_menu(bar: &mut Bar) {
    // Home's tab, each library's, Favorites, Search, SyncPlay: then the account.
    let items = libraries().len() + 4;
    bar.press(Key::Enter);
    bar.press(Key::ArrowUp);
    for _ in 0..items {
        bar.press(Key::ArrowRight);
    }
    bar.press(Key::Enter);
    bar.step_until("the account menu", |harness| {
        harness.query_by_role_and_label(Role::Button, "Sign out").is_some()
    });
}

/// The account button's label: who's signed in and where, as its tooltip says.
fn account_label() -> String {
    let auth: AuthenticationResult = fixture_json("authenticate");
    let info: PublicSystemInfo = fixture_json("public_info");
    let server = info.server_name.expect("the fixture names its server");
    format!("{} on {}", auth.user.name, server)
}

/// The account menu from the pointer, its avatar clicked. Waits for it to open and settle (it
/// fades and slides in) before the caller picks a row.
fn open_account_menu_clicked(bar: &mut Bar) {
    bar.harness
        .get_by_role_and_label(Role::Button, &account_label())
        .click();
    bar.step_until("the account menu", |harness| {
        harness.query_by_role_and_label(Role::Button, "Sign out").is_some()
    });
    for _ in 0..10 {
        bar.step();
    }
}

/// The account menu opens from the keyboard and says who's signed in and where, with the pages
/// and the ways out under it.
#[test]
fn the_account_menu_opens_from_the_keyboard_and_lists_the_account() {
    let _config = config_dir("shell-account-menu");
    let server = home_server();
    let auth: AuthenticationResult = fixture_json("authenticate");
    let info: PublicSystemInfo = fixture_json("public_info");
    let mut bar = home(&server);

    open_account_menu(&mut bar);
    bar.step_until("the user's name", |harness| {
        harness.query_by_label(&auth.user.name).is_some()
    });
    let server_name = info.server_name.clone().expect("the fixture names its server");
    assert!(
        bar.harness.query_by_label(&server_name).is_some(),
        "the server under it"
    );
    for row in ["Downloads", "Settings", "Switch user", "Sign out"] {
        assert!(
            bar.harness.query_by_role_and_label(Role::Button, row).is_some(),
            "a {row} row"
        );
    }
}

/// Home with the account menu open, on a server whose Quick Connect is `on`.
fn account_menu(name: &str, quick_connect: bool) -> (ConfigDir, FixtureServer, Bar) {
    let config = config_dir(name);
    let server = home_server();
    server.json_value("GET", "/QuickConnect/Enabled", &serde_json::json!(quick_connect));
    let mut bar = home(&server);
    // Quick Connect's answer comes with the first frames.
    bar.step_until("Quick Connect's answer", |harness| {
        harness
            .state()
            .shell
            .as_ref()
            .is_some_and(|shell| shell.quick_connect_known())
    });
    open_account_menu(&mut bar);
    (config, server, bar)
}

/// *Authorise a device…* is in the account menu when the server has Quick Connect on.
#[test]
fn authorise_a_device_is_offered_with_quick_connect_on() {
    let (_config, _server, bar) = account_menu("shell-authorise-on", true);
    assert!(
        bar.harness
            .query_by_role_and_label(Role::Button, "Authorise a device…")
            .is_some()
    );
}

/// ...and left out when it's off.
#[test]
fn authorise_a_device_is_left_out_with_quick_connect_off() {
    let (_config, _server, bar) = account_menu("shell-authorise-off", false);
    assert!(
        bar.harness
            .query_by_role_and_label(Role::Button, "Authorise a device…")
            .is_none()
    );
}

/// The dialog takes the code, Enter sends it (without the spaces it was read out with), and the
/// device being signed in is a toast.
#[test]
fn authorising_a_device_sends_the_typed_code() {
    use crate::services::AppEvent;

    let (_config, server, mut bar) = account_menu("shell-authorise-send", true);
    server.json_value("POST", "/QuickConnect/Authorize", &serde_json::json!(true));
    bar.harness
        .get_by_role_and_label(Role::Button, "Authorise a device…")
        .click();
    bar.step_until("the dialog", |harness| harness.query_by_label("Code").is_some());
    bar.type_text("123 456");
    bar.harness.key_press(Key::Enter);
    bar.step_until("the request", |_| {
        server.requests("POST", "/QuickConnect/Authorize") == 1
    });
    bar.step_until("the toast", |harness| {
        harness
            .state()
            .services
            .as_ref()
            .is_some_and(|services| services.events.iter().any(|event| matches!(event, AppEvent::Toast(_))))
    });
    let request = block_on({
        let mock = server.mock.clone();
        async move { mock.received_requests().await.unwrap_or_default() }
    });
    let sent = request
        .iter()
        .find(|request| request.url.path() == "/QuickConnect/Authorize")
        .expect("the request");
    assert_eq!(sent.url.query(), Some("code=123456"));
    assert!(bar.harness.query_by_label("Code").is_none(), "the dialog closed");
}

/// A code the server doesn't know is worded under the field, and the dialog stays for another try.
#[test]
fn a_wrong_code_is_said_in_words_and_keeps_the_dialog() {
    let (_config, server, mut bar) = account_menu("shell-authorise-wrong", true);
    server.status("POST", "/QuickConnect/Authorize", 404);
    bar.harness
        .get_by_role_and_label(Role::Button, "Authorise a device…")
        .click();
    bar.step_until("the dialog", |harness| harness.query_by_label("Code").is_some());
    bar.type_text("000000");
    bar.harness.key_press(Key::Enter);
    bar.step_until("the explanation", |harness| {
        harness.query_by_label_contains("isn't right").is_some()
    });
    assert!(bar.harness.query_by_label("Code").is_some(), "the dialog is still open");
}

/// A `401` while Quick Connect is still on is a dead token: the session ends, rather than the
/// dialog blaming Quick Connect.
#[test]
fn a_rejected_token_while_authorising_is_an_expired_session() {
    use crate::services::AppEvent;

    let (_config, server, mut bar) = account_menu("shell-authorise-expired", true);
    server.status("POST", "/QuickConnect/Authorize", 401);
    bar.harness
        .get_by_role_and_label(Role::Button, "Authorise a device…")
        .click();
    bar.step_until("the dialog", |harness| harness.query_by_label("Code").is_some());
    bar.type_text("123456");
    bar.harness.key_press(Key::Enter);
    bar.step_until("the session ending", |harness| {
        harness.state().services.as_ref().is_none_or(|services| {
            services
                .events
                .iter()
                .any(|event| matches!(event, AppEvent::SessionExpired))
        })
    });
    assert!(bar.harness.query_by_label_contains("turned off").is_none());
}

/// ...and a `401` because Quick Connect was turned off since the menu was drawn says so.
#[test]
fn authorising_with_quick_connect_turned_off_since_says_so() {
    let (_config, server, mut bar) = account_menu("shell-authorise-turned-off", true);
    server.json_value_now("GET", "/QuickConnect/Enabled", &serde_json::json!(false));
    server.status("POST", "/QuickConnect/Authorize", 401);
    bar.harness
        .get_by_role_and_label(Role::Button, "Authorise a device…")
        .click();
    bar.step_until("the dialog", |harness| harness.query_by_label("Code").is_some());
    bar.type_text("123456");
    bar.harness.key_press(Key::Enter);
    bar.step_until("the explanation", |harness| {
        harness.query_by_label_contains("turned off").is_some()
    });
}

/// A `401`, then the Quick Connect check failing for another reason (the network dropped), says
/// nothing about the token: the dialog words that failure and the session goes on.
#[test]
fn a_failing_quick_connect_check_after_a_401_does_not_end_the_session() {
    use crate::services::AppEvent;

    let (_config, server, mut bar) = account_menu("shell-authorise-check-fails", true);
    server.status("POST", "/QuickConnect/Authorize", 401);
    server.status_now("GET", "/QuickConnect/Enabled", 500);
    bar.harness
        .get_by_role_and_label(Role::Button, "Authorise a device…")
        .click();
    bar.step_until("the dialog", |harness| harness.query_by_label("Code").is_some());
    bar.type_text("123456");
    bar.harness.key_press(Key::Enter);
    bar.step_until("the explanation", |harness| {
        harness.query_by_label_contains("couldn't be authorised").is_some()
    });
    let services = bar.harness.state().services.as_ref().expect("still signed in");
    assert!(
        !services
            .events
            .iter()
            .any(|event| matches!(event, AppEvent::SessionExpired)),
        "no session ended"
    );
    assert!(bar.harness.query_by_label("Code").is_some(), "the dialog is still open");
}

/// A server with ten library views, so the bar's tabs can't all fit.
fn many_libraries_server() -> (FixtureServer, Vec<String>) {
    let server = FixtureServer::start();
    let libs: Vec<String> = (1..=10).map(|index| format!("Library {index}")).collect();
    let views = serde_json::json!({
        "Items": libs.iter().enumerate().map(|(index, name)| serde_json::json!({
            "Id": format!("library-{index}"),
            "Name": name,
            "Type": "CollectionFolder",
            "CollectionType": "movies"
        })).collect::<Vec<_>>(),
        "TotalRecordCount": libs.len()
    });
    server.json_value("GET", "/UserViews", &views);
    server.json_value(
        "GET",
        "/UserItems/Resume",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    server.json_value(
        "GET",
        "/Shows/NextUp",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    server.json_value(
        "GET",
        "/Items/Latest",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    server.json_value("GET", "/Items", &fixture_json::<serde_json::Value>("items_movies"));
    server.json("GET", "/Items/Filters", "item_filters");
    (server, libs)
}

/// The tabs the bar drew, by label.
fn drawn_tabs(bar: &Bar) -> Vec<String> {
    bar.harness
        .query_all_by_role(Role::Tab)
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

/// Ten libraries at a 1000-point window: the tabs that fit show, the rest fold into a *More* tab
/// before Favorites, and its menu opens the library it lists.
#[test]
fn the_tabs_that_dont_fit_collapse_into_more() {
    let _config = config_dir("shell-more-tabs");
    let (server, libs) = many_libraries_server();
    let mut bar = Bar::sized(&server, false, egui::vec2(1000., 625.));
    bar.step_until("the bar", |harness| {
        harness.query_by_role_and_label(Role::Tab, "Home").is_some()
    });
    let tabs = drawn_tabs(&bar);
    assert!(tabs.contains(&"More".to_owned()), "{tabs:?}");
    assert_eq!(
        tabs.last().map(String::as_str),
        Some("Favorites"),
        "Favorites stays last"
    );
    let hidden: Vec<&String> = libs.iter().filter(|name| !tabs.contains(name)).collect();
    assert!(!hidden.is_empty(), "some libraries folded away");

    bar.harness.get_by_role_and_label(Role::Tab, "More").click();
    bar.step_until("the More menu", |harness| harness.query_by_label(hidden[0]).is_some());
    bar.harness.get_by_label(hidden[0]).click();
    bar.step_until("the library's page", |harness| {
        harness.query_by_role_and_label(Role::ComboBox, "Sort").is_some()
    });

    // The menu marks the open library when it's one of the folded ones.
    bar.harness.get_by_role_and_label(Role::Label, hidden[0]);
    bar.harness.get_by_role_and_label(Role::Tab, "More").click();
    for _ in 0..3 {
        bar.step();
    }
    assert_eq!(
        bar.harness
            .get_by_role_and_label(Role::MenuItemRadio, hidden[0])
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::True),
        "the open library is marked in the menu"
    );
}

/// The keyboard walks the tabs as they were drawn and reaches *More*: Enter opens its menu, whose
/// first row is the first folded library.
#[test]
fn the_keyboard_reaches_more_and_its_menu() {
    let _config = config_dir("shell-more-keyboard");
    let (server, libs) = many_libraries_server();
    let mut bar = Bar::sized(&server, false, egui::vec2(1000., 625.));
    bar.step_until("the bar", |harness| {
        harness.query_by_role_and_label(Role::Tab, "Home").is_some()
    });
    // Home loaded too (its Latest asks each of the ten libraries in turn), so it doesn't arrive
    // under the keys.
    bar.step_until("Home's hero", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    let tabs = drawn_tabs(&bar);
    let hidden: Vec<&String> = libs.iter().filter(|name| !tabs.contains(name)).collect();
    assert!(!hidden.is_empty(), "some libraries folded away");

    bar.press(Key::Enter);
    bar.press(Key::ArrowUp);
    for _ in 0..20 {
        if bar.harness.state().shell.as_ref().and_then(Shell::bar_item).as_deref() == Some("More") {
            break;
        }
        bar.press(Key::ArrowRight);
    }
    assert_eq!(
        bar.harness.state().shell.as_ref().and_then(Shell::bar_item).as_deref(),
        Some("More"),
        "the keyboard reached More"
    );
    bar.press(Key::Enter);
    bar.step_until("the More menu", |harness| harness.query_by_label(hidden[0]).is_some());
    // Opened from the keyboard it starts on the first row.
    bar.press(Key::Enter);
    bar.step_until("the library's page", |harness| {
        harness.query_by_role_and_label(Role::ComboBox, "Sort").is_some()
    });
}

/// Home without a hero (nothing new or unwatched with a picture) keeps clear of the floating bar,
/// as any other page does: only a page whose picture heads it runs up behind the bar.
#[test]
fn home_without_a_hero_keeps_clear_of_the_bar() {
    let _config = config_dir("shell-home-no-hero");
    let server = FixtureServer::start();
    server.json_value(
        "GET",
        "/UserViews",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    server.json("GET", "/UserItems/Resume", "resume");
    server.json_value(
        "GET",
        "/Shows/NextUp",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    server.json_value(
        "GET",
        "/Items",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    let mut bar = Bar::new(&server);
    bar.step_until("Home's Continue Watching", |harness| {
        harness
            .query_by_role_and_label(Role::Label, "Continue Watching")
            .is_some()
    });
    let shelf = bar
        .harness
        .get_by_role_and_label(Role::Label, "Continue Watching")
        .rect();
    assert!(shelf.top() >= 76., "the page starts under the bar: {}", shelf.top());
}

/// Settings' column scrolling doesn't hide the floating bar: its title and menu stay where they
/// are, so the room the bar would give back is never used.
#[test]
fn settings_keeps_the_bar_as_it_scrolls() {
    let _config = config_dir("shell-settings-bar-stays");
    let server = home_server();
    let mut bar = home(&server);
    open_account_menu_clicked(&mut bar);
    bar.harness.get_by_role_and_label(Role::Button, "Settings").click();
    bar.step_until("Settings", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_some()
    });
    for _ in 0..6 {
        bar.wheel(-200.);
    }
    for _ in 0..30 {
        bar.harness.step();
    }
    assert!(
        !bar.harness.state().shell.as_ref().is_some_and(Shell::bar_hidden),
        "the bar stays over Settings"
    );
}

/// Up from Settings (a page with no cursor of its own) moves the keyboard into the bar, so its
/// Back, tabs and buttons can be reached from there.
#[test]
fn up_from_settings_reaches_the_bar() {
    let _config = config_dir("shell-settings-to-bar");
    let server = home_server();
    let mut bar = home(&server);
    open_account_menu_clicked(&mut bar);
    bar.harness.get_by_role_and_label(Role::Button, "Settings").click();
    bar.step_until("Settings", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_some()
    });
    assert!(
        bar.harness
            .state()
            .shell
            .as_ref()
            .is_some_and(|shell| shell.bar_item().is_none()),
        "the bar has no keyboard yet"
    );

    bar.press(Key::ArrowUp);
    assert!(
        bar.harness
            .state()
            .shell
            .as_ref()
            .is_some_and(|shell| shell.bar_item().is_some()),
        "Up moved into the bar"
    );
    bar.press(Key::ArrowRight);
    bar.press(Key::ArrowDown);
    assert!(
        bar.harness
            .state()
            .shell
            .as_ref()
            .is_some_and(|shell| shell.bar_item().is_none()),
        "Down goes back to the page"
    );
}

/// A person opened in a phone's landscape is Spotlight's page (the portrait at 40, the words right
/// of it); turned to portrait the same page draws the phone's layout (the portrait at the page's
/// 16, the words beside it), without loading again, and the desktop's once the window is a
/// desktop's.
#[test]
fn a_persons_page_follows_the_layout_the_window_has() {
    let _config = config_dir("shell-rotate-person");
    let server = FixtureServer::start();
    let person = "95a1149311cb37cc7d064729e0f0af1c";
    let name = "Ada Lovelace";
    server.json_value("GET", "/Items", &fixture_json::<serde_json::Value>("items_movies"));
    server.json("GET", "/Items/Filters", "item_filters");
    server.json("GET", "/UserViews", "user_views");
    server.json_value(
        "GET",
        "/Items/95a1149311cb37cc7d064729e0f0af1c",
        &serde_json::json!({
            "Id": person,
            "Name": name,
            "Type": "Person",
            "Overview": "A mathematician.",
            "PremiereDate": "1815-12-10T00:00:00.0000000Z"
        }),
    );
    let mut bar = Bar::new(&server);
    crate::layout::set_touch(&bar.harness.ctx, true);
    bar.harness.set_size(egui::vec2(760., 369.));
    bar.step();
    {
        let ctx = bar.harness.ctx.clone();
        let run = bar.harness.state_mut();
        let services = run.services.as_mut().expect("the services");
        let mut nav = Vec::new();
        let mut cx = PageCx {
            ctx: &ctx,
            services,
            nav: &mut nav,
            render_state: None,
        };
        run.shell.as_mut().expect("the shell").push_for_test(
            Route::Person {
                id: person.into(),
                name: name.into(),
                from: None,
            },
            &mut cx,
        );
    }
    bar.step_until("the person's page", |harness| {
        harness.query_by_label_contains("Actor ·").is_some()
    });

    let words_left = |harness: &egui_kittest::Harness<'_, _>| harness.get_by_label_contains("Actor ·").rect().left();
    assert!(
        words_left(&bar.harness) > 200.,
        "the desktop's words, right of a 170 portrait"
    );

    // A phone in portrait: the same page, at the phone's size.
    bar.harness.set_size(egui::vec2(369., 760.));
    bar.step_until("the phone's layout", |harness| {
        harness.query_by_label_contains("Actor ·").is_some() && words_left(harness) < 160.
    });
    assert_eq!(
        server.requests("GET", "/Items/95a1149311cb37cc7d064729e0f0af1c"),
        1,
        "the page wasn't loaded again"
    );

    // Turned back to a desktop, it's Spotlight's page again.
    bar.harness.set_size(egui::vec2(1000., 700.));
    bar.step_until("the person's page again", |harness| {
        harness.query_by_label_contains("Actor ·").is_some() && words_left(harness) > 200.
    });
}

/// A season picked on a season's page stays open when the window turns from a desktop's to a
/// phone's: the page is a browser of its series' seasons on both layouts.
#[test]
fn a_seasons_page_keeps_the_season_picked_across_layouts() {
    let _config = config_dir("shell-rotate-season");
    const SEASON_1: &str = "0173092548b085805d91ffea12e3fb36";
    const SEASON_2: &str = "4a64cab37fa47954742340981c2d7064";
    let server = FixtureServer::start();
    let seasons: serde_json::Value = fixture_json("seasons");
    let season1 = seasons["Items"][0].clone();
    let season2 = seasons["Items"][1].clone();
    server.json_value("GET", "/Items", &fixture_json::<serde_json::Value>("items_movies"));
    server.json("GET", "/Items/Filters", "item_filters");
    server.json("GET", "/UserViews", "user_views");
    server.json_value(
        "GET",
        "/Items/129db440ee6554a42e5d8f1350516bab",
        &fixture_json::<serde_json::Value>("item_series"),
    );
    server.json_value("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", &seasons);
    let episodes: serde_json::Value = fixture_json("episodes");
    server.json_value_for_query(
        "GET",
        "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes",
        "seasonId",
        SEASON_1,
        &episodes,
    );
    let mut second = episodes["Items"][1].clone();
    second["Id"] = serde_json::json!("second-season-episode");
    second["Name"] = serde_json::json!("Test Show S02E01");
    second["IndexNumber"] = serde_json::json!(1);
    second["ParentIndexNumber"] = serde_json::json!(2);
    second["SeasonId"] = serde_json::json!(SEASON_2);
    server.json_value_for_query(
        "GET",
        "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes",
        "seasonId",
        SEASON_2,
        &serde_json::json!({ "Items": [second], "TotalRecordCount": 1, "StartIndex": 0 }),
    );
    server.json_value("GET", "/Items/0173092548b085805d91ffea12e3fb36", &season1);
    server.json_value("GET", "/Items/4a64cab37fa47954742340981c2d7064", &season2);

    let mut bar = Bar::new(&server);
    crate::layout::set_touch(&bar.harness.ctx, true);
    bar.harness.set_size(egui::vec2(1000., 700.));
    bar.step();
    {
        let ctx = bar.harness.ctx.clone();
        let run = bar.harness.state_mut();
        let services = run.services.as_mut().expect("the services");
        let mut nav = Vec::new();
        let mut cx = PageCx {
            ctx: &ctx,
            services,
            nav: &mut nav,
            render_state: None,
        };
        run.shell.as_mut().expect("the shell").push_for_test(
            Route::Item {
                id: SEASON_1.into(),
                name: "Season 1".into(),
            },
            &mut cx,
        );
    }
    bar.step_until("the season line", |harness| {
        harness.query_by_role_and_label(Role::Button, "Season 2").is_some()
    });
    bar.harness.get_by_role_and_label(Role::Button, "Season 2").click();
    bar.step_until("the second season", |harness| {
        harness.query_by_label_contains("S02E01").is_some()
    });

    // A phone in portrait lays the same page out as its own: the season chosen stays open, since
    // the page is a browser of its series' seasons on both layouts.
    bar.harness.set_size(egui::vec2(369., 760.));
    bar.step_until("the chosen season's episodes", |harness| {
        harness.query_by_label_contains("S02E01").is_some()
    });
    assert!(
        bar.harness.query_by_label_contains("S01E01").is_none(),
        "the page still shows the season picked, not its own"
    );
}

/// An item reached from the results marks no library tab, even when the results were opened from
/// one: only a card on a library's own page keeps its tab open.
#[test]
fn an_item_from_the_results_marks_no_tab() {
    let _config = config_dir("shell-search-tab");
    let server = home_server();
    let mut bar = home(&server);
    let home_tab = || {
        bar.harness
            .get_by_role_and_label(Role::Tab, "Home")
            .accesskit_node()
            .toggled()
    };
    assert_eq!(home_tab(), Some(egui::accesskit::Toggled::True), "Home's tab is open");

    // The results open above Home, and a card there opens an item above them.
    bar.harness.get_by_role_and_label(Role::Button, "Search").click();
    bar.step_until("the search field", |harness| {
        harness.query_by_role(egui::accesskit::Role::TextInput).is_some()
    });
    bar.type_text("movie");
    bar.step_until("the results", |harness| {
        harness
            .query_by_role_and_label(Role::Button, "Second Movie (2025)")
            .is_some()
    });
    bar.harness
        .get_by_role_and_label(Role::Button, "Second Movie (2025)")
        .click();
    bar.step_until("the film's page", |harness| {
        harness.query_by_role(egui::accesskit::Role::TextInput).is_none() && harness.query_by_label("Back").is_some()
    });
    let open: Vec<String> = bar
        .harness
        .query_all_by_role(Role::Tab)
        .filter(|tab| tab.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
        .filter_map(|tab| tab.accesskit_node().label())
        .collect();
    assert!(open.is_empty(), "no tab is open on a page from the results: {open:?}");
}

/// A phone's search lists people too, at either width: the kind pills count them and the faces
/// are a sideways row under the results.
#[test]
fn a_phones_search_lists_people_at_either_width() {
    let _config = config_dir("shell-search-people");
    let server = FixtureServer::start();
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json_value(
        "GET",
        "/Shows/NextUp",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    server.json("GET", "/Items/Latest", "latest");
    server.json("GET", "/Items", "items_movies");
    server.json_value(
        "GET",
        "/Persons",
        &serde_json::json!({
            "Items": [{ "Name": "Pat Person", "Id": "person-1", "Type": "Person" }],
            "TotalRecordCount": 1,
            "StartIndex": 0
        }),
    );
    let mut bar = Bar::new(&server);
    crate::layout::set_touch(&bar.harness.ctx, true);
    bar.harness.set_size(egui::vec2(400., 760.));
    for _ in 0..3 {
        bar.step();
    }
    bar.step_until("Home", |harness| {
        harness.query_all_by_label("Continue Watching").next().is_some()
    });
    bar.harness.get_by_role_and_label(Role::Button, "Search").click();
    for _ in 0..4 {
        bar.step();
    }
    bar.step_until("the recently added", |harness| {
        harness.query_by_label("Recently added").is_some()
    });
    for _ in 0..3 {
        bar.step();
    }
    bar.type_text("movie");
    bar.step_until("the results", |harness| {
        harness.query_all_by_label_contains("Second Movie").next().is_some()
            && harness.query_by_label("People 1").is_some()
    });
    assert!(
        bar.harness.query_by_label("People 1").is_some(),
        "a phone's search lists people"
    );
    bar.harness.get_by_label("People 1").click();
    bar.step_until("the person's face", |harness| {
        harness.query_by_label("Pat Person").is_some()
    });

    bar.harness.set_size(egui::vec2(1000., 700.));
    bar.step_until("the people in the results", |harness| {
        harness.query_by_label("People 1").is_some()
    });
}

#[test]
fn the_tab_pill_keeps_its_clearance_either_side() {
    let _config = config_dir("shell-pill-clearance");
    let (server, _libs) = many_libraries_server();
    let mut bar = Bar::sized(&server, false, egui::vec2(1000., 625.));
    bar.step_until("the bar", |harness| {
        harness.query_by_role_and_label(Role::Tab, "Home").is_some()
    });
    // A TV on the network puts the cast button between SyncPlay and the account.
    bar.harness
        .state_mut()
        .services
        .as_mut()
        .expect("the services")
        .cast
        .add_device(cast::Device {
            id: "test-tv".into(),
            name: "Living room TV".into(),
            model: "Chromecast".into(),
            address: "127.0.0.1".parse().expect("an address"),
            port: 1,
            running_app: None,
        });
    // The bar lays its buttons out again with the cast button in place.
    for _ in 0..3 {
        bar.step();
    }
    // The results page has a Back button in the bar and no tab of its own.
    bar.harness.get_by_role_and_label(Role::Button, "Search").click();
    bar.step_until("the results", |harness| {
        harness.query_by_role(egui::accesskit::Role::TextInput).is_some()
    });
    for _ in 0..3 {
        bar.step();
    }
    bar.harness.get_by_role_and_label(Role::Button, "Cast to a TV");
    let search = bar.harness.get_by_role_and_label(Role::Button, "Search").rect();
    for tab in bar.harness.query_all_by_role(Role::Tab) {
        let rect = tab.rect();
        assert!(
            rect.right() <= search.left() - 16.,
            "{:?} reaches into the Search button: {rect:?} and {search:?}",
            tab.accesskit_node().label()
        );
    }
    assert!(drawn_tabs(&bar).contains(&"More".to_owned()), "the rest are in More");
}

/// Spotlight's pages take their room for the floating bar at the top of their own scroll: the bar
/// hides as the page scrolls, and the title goes with it, leaving no band under it.
#[test]
fn a_page_scrolls_its_room_for_the_bar_away() {
    let _config = config_dir("shell-bar-room");
    let server = home_server();
    let mut items: serde_json::Value = fixture_json("items_movies");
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
    let mut bar = Bar::sized(&server, false, egui::vec2(1000., 625.));
    bar.step_until("Home", |harness| {
        harness.query_all_by_label("Continue Watching").next().is_some()
    });
    bar.harness.get_by_role_and_label(Role::Tab, "Movies").click();
    bar.step_until("the library", |harness| harness.query_by_label("40 items").is_some());
    let title = |bar: &Bar| {
        bar.harness
            .query_all_by_label("Movies")
            .find(|node| node.accesskit_node().role() == Role::Label)
            .map(|node| node.rect().top())
            .expect("the library's title")
    };
    assert!(
        title(&bar) >= crate::layout::SPOTLIGHT_BAR_H,
        "under the bar at its top: {}",
        title(&bar)
    );

    for _ in 0..6 {
        bar.wheel(-200.);
    }
    bar.step_until("the bar to hide", |harness| {
        harness.state().shell.as_ref().is_some_and(Shell::bar_hidden)
    });
    assert!(
        title(&bar) < crate::layout::SPOTLIGHT_BAR_H,
        "the room for the bar went with the page: {}",
        title(&bar)
    );
}

/// A page whose content fits the window has nothing to scroll, so the bar stays: the bar only
/// goes when the page has somewhere to go.
#[test]
fn a_short_page_keeps_the_bar() {
    let _config = config_dir("shell-short-page");
    let server = home_server();
    let mut bar = Bar::sized(&server, false, egui::vec2(1000., 625.));
    bar.step_until("Home", |harness| {
        harness.query_all_by_label("Continue Watching").next().is_some()
    });
    open_account_menu_clicked(&mut bar);
    bar.harness.get_by_role_and_label(Role::Button, "Downloads").click();
    bar.step_until("the downloads page", |harness| {
        harness.query_by_label("Downloads").is_some()
    });
    bar.wheel(-400.);
    bar.wheel(-400.);
    assert!(
        !bar.harness.state().shell.as_ref().is_some_and(Shell::bar_hidden),
        "a page shorter than the window never hides the bar"
    );
}

/// A window turned from a desktop's layout to a phone's keeps the search query: the compact bar's
/// field shows what the search page's own field held.
#[test]
fn turning_to_a_phone_keeps_the_search_query() {
    let _config = config_dir("shell-search-rotate");
    let server = home_server();
    let mut bar = Bar::new(&server);
    crate::layout::set_touch(&bar.harness.ctx, true);
    bar.harness.set_size(egui::vec2(1000., 700.));
    bar.step_until("Home's hero", |harness| {
        harness.query_by_role_and_label(Role::Button, "Details").is_some()
    });
    let ctrl = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    bar.press_modifiers(ctrl, Key::F);
    bar.type_text("movie");
    bar.step_until("the results", |harness| {
        harness
            .query_by_role_and_label(Role::Button, "Second Movie (2025)")
            .is_some()
    });

    bar.harness.set_size(egui::vec2(400., 700.));
    for _ in 0..3 {
        bar.step();
    }
    assert!(
        bar.harness
            .query_all_by_value("movie")
            .any(|node| node.accesskit_node().role() == Role::TextInput),
        "the phone's field holds the term"
    );
    assert!(
        bar.harness
            .query_by_role_and_label(Role::Button, "Second Movie (2025)")
            .is_some(),
        "and its results are still there"
    );
}
