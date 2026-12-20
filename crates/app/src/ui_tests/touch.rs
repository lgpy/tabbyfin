//! The phone's layout (`layout::Size::Compact`), driven headless with touch turned on for the
//! harness's context: the shell's bars, Settings' sections and their pages, the library's pills
//! and grid, Search with its field in the top row, Favorites' shelves, the item page's stacked
//! header, a person's page, Downloads' rows, and a long press opening a card's menu.

use egui::accesskit::{Role, Toggled};
use egui::{Event, MouseWheelSource, MouseWheelUnit, Pos2, TouchDeviceId, TouchId, TouchPhase, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use jellyfin::models::{BaseItemKind, CollectionType};

use crate::config::Config;
use crate::nav::{NavRequest, Route};
use crate::services::Services;
use crate::session::Session;
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, build_harness, session, step_until};
use crate::views::PageCx;
use crate::views::shell::Shell;

/// The test phone in points: 1200 × 2664 pixels at 3.25 per point, less its system bars.
const PHONE: egui::Vec2 = egui::vec2(369., 760.);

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

/// The signed-in shell, as the app runs it, in a phone-sized harness with touch.
struct ShellRun {
    session: Option<Session>,
    services: Option<Services>,
    shell: Option<Shell>,
}

impl ShellRun {
    fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut nav = Vec::new();
        if self.services.is_none() {
            let session = self.session.take().expect("the session is taken once");
            super::assert_config_dir();
            self.services = Some(Services::new(session, &ctx));
        }
        let services = self.services.as_mut().expect("the services are made");
        services.tick(&ctx);
        let mut cx = PageCx {
            ctx: &ctx,
            services,
            nav: &mut nav,
            render_state: None,
        };
        let shell = self.shell.get_or_insert_with(|| Shell::new(&mut cx));
        shell.show(ui, Vec::new(), &mut cx);
    }
}

fn phone_shell(server: &FixtureServer) -> Harness<'static, ShellRun> {
    let run = ShellRun {
        session: Some(session(server)),
        services: None,
        shell: None,
    };
    let mut harness = build_harness(PHONE, run, |ui, run| run.show(ui));
    crate::layout::set_touch(&harness.ctx, true);
    // The frame slides in over the first frames; a test's first tap finds it in place.
    for _ in 0..6 {
        harness.step();
    }
    harness
}

/// A page in a phone-sized window, with touch on before the page is made: a page whose layout
/// depends on the window draws the phone's from its first frame.
fn phone_page(server: &FixtureServer, route: Route) -> PageHarness {
    PageHarness::compact(PHONE, session(server), move |cx| crate::views::open(route, cx))
}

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

fn movies_route() -> Route {
    Route::Library {
        id: "ui-test-movies".into(),
        name: "Movies".into(),
        collection_type: Some(CollectionType::Movies),
        newest_first: false,
    }
}

/// The bottom bar's place named `name`, which is selected while it's open.
fn place_selected(harness: &Harness<'static, ShellRun>, name: &str) -> bool {
    harness
        .get_by_role_and_label(Role::Tab, name)
        .accesskit_node()
        .toggled()
        == Some(Toggled::True)
}

fn tap(harness: &mut Harness<'static, ShellRun>, name: &str) {
    harness.get_by_role_and_label(Role::Tab, name).click();
    for _ in 0..3 {
        harness.step();
    }
}

/// A wheel over the page's middle, `delta` points down (negative scrolls down the page).
fn wheel(harness: &mut Harness<'static, ShellRun>, delta: f32) {
    let middle = harness.ctx.content_rect().center();
    harness.hover_at(middle);
    harness.step();
    harness.input_mut().events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0., delta),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
}

/// The dock leads to the desktop bar's tabs (Home, each library view, Favorites), each right
/// above Home, and shows which is open; the top row has Search, SyncPlay and the account, but no
/// Settings, and Home leaves *My Media* to the tabs.
#[test]
fn the_dock_opens_its_tabs_above_home() {
    let _config = config_dir("touch-dock-tabs");
    let server = home_server();
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    assert!(
        harness.query_by_label("My Media").is_none(),
        "no libraries shelf on a phone"
    );
    for tab in ["Home", "Collections", "More", "Favorites"] {
        harness.get_by_role_and_label(Role::Tab, tab);
    }
    assert!(place_selected(&harness, "Home"));
    assert!(harness.query_by_role_and_label(Role::Tab, "Search").is_none());
    assert!(harness.query_by_role_and_label(Role::Tab, "Settings").is_none());
    assert!(
        harness.query_by_role_and_label(Role::Button, "Settings").is_none(),
        "no Settings button in a phone's top row"
    );
    assert!(harness.query_by_role_and_label(Role::Button, "Search").is_some());

    tap(&mut harness, "Collections");
    step_until(&mut harness, "the Collections library", |harness| {
        harness.query_by_role_and_label(Role::ComboBox, "Sort").is_some()
    });
    assert!(place_selected(&harness, "Collections"));
    assert!(!place_selected(&harness, "Home"));
    assert!(
        harness.query_by_label("Back").is_none(),
        "a tab's page shows the mascot, not Back"
    );

    tap(&mut harness, "Home");
    assert!(place_selected(&harness, "Home"));
    assert!(
        harness.query_by_label("Back").is_none(),
        "Home is at the bottom of the stack"
    );
}

/// Settings' search on a phone is the page's own field: typing filters the list, and Esc clears
/// it while the field is still drawn.
#[test]
fn a_phones_settings_search_field_filters_the_list() {
    let _config = config_dir("touch-settings-search");
    let server = home_server();
    let account = session(&server);
    let label = format!(
        "{} on {}",
        account.user.name,
        account
            .server
            .server_name
            .as_deref()
            .expect("the fixture names its server")
    );
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    harness.get_by_role_and_label(Role::Button, &label).click();
    step_until(&mut harness, "the account menu", |harness| {
        harness.query_by_label("Sign out").is_some()
    });
    harness.get_by_label("Settings").click();
    step_until(&mut harness, "the sections", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_some()
    });
    assert_eq!(
        harness.query_all_by_role(Role::TextInput).count(),
        1,
        "the list's own search field"
    );
    harness.get_by_role(Role::TextInput).click();
    for _ in 0..3 {
        harness.step();
    }
    harness.input_mut().events.push(Event::Text("playback".to_owned()));
    step_until(&mut harness, "the filtered list", |harness| {
        harness.query_by_role_and_label(Role::Button, "Appearance").is_none()
    });
    assert!(
        harness
            .query_all_by_label("Play the next episode automatically")
            .next()
            .is_some(),
        "the matching section stays"
    );
    assert!(
        harness.query_all_by_label("Theme").next().is_none(),
        "the other sections are gone"
    );
    assert_eq!(
        harness.query_all_by_role(Role::TextInput).count(),
        1,
        "the field stays over what it finds"
    );
}

/// Settings on a phone has a solid top bar with its title: the page starts below the bar, so
/// scrolling rows are clipped there, and the bar stays put while the page scrolls. Its pushed
/// pages drop the dock and its room at the end.
#[test]
fn a_phones_settings_has_a_solid_top_bar_and_no_dock() {
    let _config = config_dir("touch-settings-solid");
    let server = home_server();
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    {
        let ctx = harness.ctx.clone();
        let run = harness.state_mut();
        let services = run.services.as_mut().expect("the services");
        let mut nav = Vec::new();
        let mut cx = PageCx {
            ctx: &ctx,
            services,
            nav: &mut nav,
            render_state: None,
        };
        run.shell
            .as_mut()
            .expect("the shell")
            .push_for_test(Route::Settings, &mut cx);
    }
    step_until(&mut harness, "the Settings list", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_some()
    });
    assert!(
        harness.query_all_by_role(Role::Tab).next().is_none(),
        "Settings is a pushed page: no dock"
    );
    assert!(crate::layout::solid_bar(&harness.ctx));
    assert_eq!(crate::layout::page_end(&harness.ctx), 0., "no dock room to keep");
    let content = harness.ctx.content_rect();
    let page = harness
        .state()
        .shell
        .as_ref()
        .and_then(Shell::page_rect)
        .expect("the page's rect");
    // The harness's own 8-point margin sits above the page, then the bar's 56 and its hairline.
    assert!(
        (page.top() - (content.top() + 8. + crate::layout::PHONE_TOP_H + 1.)).abs() < 1.5,
        "the page starts below the solid bar: {:?}",
        page
    );
    for _ in 0..8 {
        wheel(&mut harness, -220.);
    }
    assert!(
        !harness.state().shell.as_ref().is_some_and(Shell::bar_hidden),
        "the solid bar stays while the list scrolls"
    );
}

/// The soft keyboard takes the dock away (the page runs to the keyboard's top) but not the top
/// row.
#[test]
fn the_soft_keyboard_hides_the_dock() {
    let _config = config_dir("touch-keyboard-dock");
    let server = home_server();
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    harness.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
        bottom: 220.,
        ..Default::default()
    }));
    for _ in 0..4 {
        harness.step();
    }
    assert!(
        harness.query_by_role_and_label(Role::Tab, "Home").is_none(),
        "the dock goes while the keyboard is up"
    );
    assert!(
        harness.query_by_role_and_label(Role::Button, "Search").is_some(),
        "the top row stays"
    );
}

/// A page pushed from a library drops the dock and shows Back; Back returns to the library,
/// where its tab is open again.
#[test]
fn the_open_tab_follows_a_pushed_page() {
    let _config = config_dir("touch-dock-open-tab");
    let server = home_server();
    server.json("GET", "/Items/d265861eae31cee1d44b13adac305eac", "item_movie");
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    tap(&mut harness, "Collections");
    step_until(&mut harness, "the Collections grid", |harness| {
        harness.query_by_label("2 items").is_some()
    });
    assert!(place_selected(&harness, "Collections"));
    harness.get_by_role_and_label(Role::Button, "Test Movie (2024)").click();
    step_until(&mut harness, "the film's page", |harness| {
        harness.query_by_label("Back").is_some()
            && harness
                .query_by_role_and_label(Role::Button, "Test Movie (2024)")
                .is_none()
    });
    assert!(
        harness.query_all_by_role(Role::Tab).next().is_none(),
        "a pushed page hides the dock"
    );

    harness.get_by_label("Back").click();
    step_until(&mut harness, "the grid again", |harness| {
        harness.query_by_label("2 items").is_some()
    });
    assert!(place_selected(&harness, "Collections"));
}

/// A server with ten library views: the dock can't hold them all.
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
        "/Items",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    (server, libs)
}

/// Libraries that don't fit fold into *More*, whose menu opens their page.
#[test]
fn the_docks_overflow_folds_into_more() {
    let _config = config_dir("touch-dock-more");
    let (server, libs) = many_libraries_server();
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "the dock", |harness| {
        harness.query_by_role_and_label(Role::Tab, "Home").is_some()
    });
    let drawn: Vec<String> = harness
        .query_all_by_role(Role::Tab)
        .filter_map(|tab| tab.accesskit_node().label())
        .collect();
    assert!(drawn.contains(&"More".to_owned()), "{drawn:?}");
    assert_eq!(drawn.last().map(String::as_str), Some("Favorites"));
    let hidden: Vec<&String> = libs.iter().filter(|name| !drawn.contains(name)).collect();
    assert!(!hidden.is_empty(), "some libraries folded away");

    harness.get_by_role_and_label(Role::Tab, "More").click();
    step_until(&mut harness, "the More menu", |harness| {
        harness.query_by_label(hidden[0]).is_some()
    });
    harness.get_by_label(hidden[0]).click();
    step_until(&mut harness, "the library's page", |harness| {
        harness.query_by_role_and_label(Role::ComboBox, "Sort").is_some()
    });
}

/// The top row and the dock slide away as the page scrolls down, and a scroll up brings them
/// back.
#[test]
fn the_frame_hides_on_scroll_and_returns() {
    let _config = config_dir("touch-frame-scroll");
    let server = home_server();
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    let shown = |harness: &Harness<'static, ShellRun>| {
        harness
            .query_by_role_and_label(Role::Button, "Search")
            .is_some_and(|search| search.rect().top() >= 0.)
            && harness
                .query_by_role_and_label(Role::Tab, "Home")
                .is_some_and(|home| home.rect().bottom() <= harness.ctx.content_rect().bottom())
    };
    assert!(shown(&harness), "the frame starts in the window");

    for _ in 0..8 {
        wheel(&mut harness, -220.);
    }
    step_until(&mut harness, "the frame away", |harness| {
        harness.state().shell.as_ref().is_some_and(Shell::bar_hidden)
    });
    assert!(!shown(&harness), "the frame is away");

    for _ in 0..8 {
        wheel(&mut harness, 220.);
    }
    step_until(&mut harness, "the frame back", |harness| {
        harness.state().shell.as_ref().is_some_and(|shell| !shell.bar_hidden())
    });
    step_until(&mut harness, "its buttons in place", shown);
}

/// Home's hero on a phone: Resume across the width with the time left in it, Details beside it
/// as a round button, and the shelves under them.
#[test]
fn a_phones_home_hero_resumes_across_the_page() {
    let _config = config_dir("touch-home-hero");
    let server = FixtureServer::start();
    let views: serde_json::Value = crate::ui_tests::fixture_json("user_views");
    let movie = views["Items"]
        .as_array()
        .expect("views")
        .iter()
        .find(|view| view["CollectionType"] == "movies")
        .cloned()
        .expect("a movies library");
    server.json_value(
        "GET",
        "/UserViews",
        &serde_json::json!({ "Items": [movie], "TotalRecordCount": 1 }),
    );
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
    let mut film: serde_json::Value = crate::ui_tests::fixture_json("item_movie");
    film["UserData"]["PlaybackPositionTicks"] = serde_json::json!(240_000_000i64);
    film["UserData"]["PlayedPercentage"] = serde_json::json!(40.);
    film["UserData"]["Played"] = serde_json::json!(false);
    film["Overview"] = serde_json::json!("A film about a film, long enough to take a line.");
    film["Genres"] = serde_json::json!(["Drama", "Thriller"]);
    server.json_value(
        "GET",
        "/Items",
        &serde_json::json!({ "Items": [film], "TotalRecordCount": 1 }),
    );

    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home's hero", |harness| {
        harness.query_by_role_and_label(Role::Button, "Resume").is_some()
    });
    step_until(&mut harness, "the shelves", |harness| {
        harness.query_by_label_contains("Latest Movies").is_some()
    });
    let page = PHONE.x - 2. * 8.;
    let resume = harness.get_by_role_and_label(Role::Button, "Resume").rect();
    assert!((resume.height() - 48.).abs() < 1., "Resume 48 tall: {resume:?}");
    let across = page - 2. * 16. - 60.;
    assert!(
        (resume.width() - across).abs() < 1.,
        "Resume across the page less 60: {} and {across}",
        resume.width()
    );
    let details = harness.get_by_role_and_label(Role::Button, "Details").rect();
    assert!(
        (details.width() - 48.).abs() < 1.,
        "Details a 48 round button: {details:?}"
    );
    assert!((details.left() - resume.right()).abs() <= 12., "Details beside Resume");
    assert!(
        harness.query_by_label_contains("A film about a film").is_some(),
        "the overview is under the band"
    );
    assert!(
        harness.query_by_label_contains("Latest TV Shows").is_none(),
        "no shows shelf on this server"
    );
}

/// The top bar's Search button opens the results with the field in the top row beside Back (and
/// no Search/SyncPlay/account buttons there), taking the keyboard; emptying the box keeps the
/// page open.
#[test]
fn search_opens_from_the_top_bar_with_its_field_in_the_row() {
    let _config = config_dir("touch-search");
    let server = home_server();
    let mut harness = phone_shell(&server);
    harness.get_by_role_and_label(Role::Button, "Search").click();
    for _ in 0..3 {
        harness.step();
    }
    let focused = harness.ctx.memory(|memory| memory.focused());
    assert_eq!(
        focused,
        Some(crate::views::search::field_id()),
        "the page's field has the keyboard"
    );
    let field = harness.get_by_role(egui::accesskit::Role::TextInput).rect();
    assert!(
        field.top() < crate::layout::PHONE_TOP_H && field.bottom() < crate::layout::PHONE_TOP_H,
        "the field is in the top row: {field:?}"
    );
    assert!(field.height() > 40., "a roomy field: {field:?}");
    assert!(harness.query_by_label("Back").is_some(), "Back closes the results");
    assert!(
        harness.query_by_role_and_label(Role::Button, "SyncPlay").is_none(),
        "the field takes the row's other buttons"
    );
    assert!(
        harness.query_by_label("Recently added").is_some(),
        "empty, the page lists what was recently added"
    );
}

/// With a term, a phone's search has a pill per kind with its count, films and shows three
/// across, and people as a sideways row of faces; a kind's pill shows its own results.
#[test]
fn a_phones_search_kind_pills_filter_the_results() {
    let _config = config_dir("touch-search-kinds");
    let server = FixtureServer::start();
    let movie: serde_json::Value = crate::ui_tests::fixture_json("item_movie");
    let series: serde_json::Value = crate::ui_tests::fixture_json("item_series");
    let episodes: serde_json::Value = crate::ui_tests::fixture_json("episodes");
    let episode = episodes["Items"][0].clone();
    let found = serde_json::json!({
        "Items": [movie, series, episode],
        "TotalRecordCount": 3
    });
    server.json_value_for_query("GET", "/Items", "searchTerm", "re", &found);
    server.json("GET", "/UserViews", "user_views");
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items", "items_movies");
    server.json_value(
        "GET",
        "/Persons",
        &serde_json::json!({
            "Items": [
                { "Id": "person-1", "Name": "Pat Person", "Type": "Person" },
                { "Id": "person-2", "Name": "Sam Someone", "Type": "Person" }
            ],
            "TotalRecordCount": 2
        }),
    );
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    harness.get_by_role_and_label(Role::Button, "Search").click();
    for _ in 0..3 {
        harness.step();
    }
    harness.input_mut().events.push(Event::Text("re".to_owned()));
    step_until(&mut harness, "the kind pills", |harness| {
        harness.query_by_label("People 2").is_some()
    });
    for pill in ["All 5", "Films & shows 2", "Episodes 1"] {
        assert!(harness.query_by_label(pill).is_some(), "{pill} says its count");
    }
    let movie = harness.get_by_role_and_label(Role::Button, "Test Movie (2024)").rect();
    let show = harness.get_by_role_and_label(Role::Button, "Test Show").rect();
    assert!((movie.top() - show.top()).abs() < 1., "films and shows three across");
    assert!(movie.left() < show.left());
    assert!(
        harness.query_by_label("People").is_some(),
        "the people's heading under the posters"
    );

    // The last kind's pill is past the row's visible width: drag the row left to bring it in.
    let row = harness.get_by_label("All 5").rect().center().y;
    let from = egui::pos2(310., row);
    harness.hover_at(from);
    harness.step();
    harness.drag_at(from);
    harness.step();
    for step in 1..=16 {
        harness.hover_at(from - vec2(20. * step as f32, 0.));
        harness.step();
    }
    harness.drop_at(from - vec2(320., 0.));
    harness.step();
    harness.get_by_role_and_label(Role::Button, "People 2").click();
    step_until(&mut harness, "the people's pill chosen", |harness| {
        harness
            .get_by_role_and_label(Role::Button, "People 2")
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    });
    step_until(&mut harness, "the people", |harness| {
        harness.query_by_label("Pat Person").is_some()
    });
    let pat = harness.get_by_role_and_label(Role::Button, "Pat Person").rect();
    assert!(
        (pat.left() - 24.).abs() < 1.,
        "the first face at the page's 16: {pat:?}"
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Test Movie (2024)")
            .is_none(),
        "the pill shows its own kind only"
    );
}

/// Settings is in the account menu, a list of its sections, each opening on a page of its own.
#[test]
fn settings_opens_from_the_account_menu_as_a_list_of_sections() {
    let _config = config_dir("touch-settings");
    let server = home_server();
    let account = session(&server);
    let label = format!(
        "{} on {}",
        account.user.name,
        account
            .server
            .server_name
            .as_deref()
            .expect("the fixture names its server")
    );
    let mut harness = phone_shell(&server);
    harness.get_by_role_and_label(Role::Button, &label).click();
    step_until(&mut harness, "the account menu", |harness| {
        harness.query_by_label("Sign out").is_some()
    });
    harness.get_by_label("Settings").click();
    step_until(&mut harness, "the sections", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_some()
    });
    assert!(
        harness
            .query_all_by_label("Play the next episode automatically")
            .next()
            .is_none(),
        "the list has the sections, not their settings"
    );

    harness.get_by_role_and_label(Role::Button, "Playback").click();
    step_until(&mut harness, "the Playback page", |harness| {
        harness
            .query_all_by_label("Play the next episode automatically")
            .next()
            .is_some()
    });
    assert!(
        harness.query_all_by_label("Theme").next().is_none(),
        "only Playback's settings"
    );

    harness.get_by_label("Back").click();
    step_until(&mut harness, "the sections again", |harness| {
        harness.query_by_role_and_label(Role::Button, "Appearance").is_some()
    });
}

/// A phone's account menu lists the saved accounts to switch between (as it did before the
/// floating bar), and picking one asks the app to sign in as it.
#[test]
fn a_phones_account_menu_switches_between_saved_accounts() {
    use crate::config::SavedServer;
    use crate::services::AppEvent;

    let _config = config_dir("touch-switch-accounts");
    let mut config = Config::load();
    config.accounts = vec![
        SavedServer {
            url: "http://alpha".into(),
            server_id: "server-alpha".into(),
            user_id: "user-alice".into(),
            username: "Alice".into(),
            server_name: Some("Alpha".into()),
        },
        SavedServer {
            url: "http://beta".into(),
            server_id: "server-beta".into(),
            user_id: "user-bob".into(),
            username: "Bob".into(),
            server_name: Some("Beta".into()),
        },
    ];
    config.save().expect("the test's config saves");
    let server = home_server();
    let account = session(&server);
    let label = format!(
        "{} on {}",
        account.user.name,
        account
            .server
            .server_name
            .as_deref()
            .expect("the fixture names its server")
    );
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    harness.get_by_role_and_label(Role::Button, &label).click();
    step_until(&mut harness, "the account menu", |harness| {
        harness.query_by_label_contains("Alice").is_some()
    });
    harness.get_by_label_contains("Alice");
    harness.get_by_label_contains("Bob");
    harness.get_by_label("Add account…");

    harness.get_by_label_contains("Alice").click();
    harness.step();
    let switched = harness.state().services.as_ref().is_some_and(|services| {
        services
            .events
            .iter()
            .any(|event| matches!(event, AppEvent::SwitchAccount(account) if account.username == "Alice"))
    });
    assert!(switched, "Alice was picked to switch to");
}

/// A phone's season page leads with its series, as Spotlight's does: the series' name, its
/// seasons' shelf (that season open) and that season's next episode to play.
#[test]
fn a_phones_season_page_leads_with_its_series_and_seasons() {
    let _config = ConfigDir::new("touch-season-requests");
    const SEASON: &str = "0173092548b085805d91ffea12e3fb36";
    let server = FixtureServer::start();
    let seasons: serde_json::Value = crate::ui_tests::fixture_json("seasons");
    let season = seasons["Items"][0].clone();
    server.json_value("GET", "/Items/0173092548b085805d91ffea12e3fb36", &season);
    server.json("GET", "/Items/129db440ee6554a42e5d8f1350516bab", "item_series");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", "seasons");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes", "episodes");
    let mut ui = phone_page(
        &server,
        Route::Item {
            id: SEASON.into(),
            name: "Season 1".into(),
        },
    );
    ui.step_until("the season's shelves", |harness| {
        harness.query_by_label("Test Show").is_some()
            && harness.query_by_role_and_label(Role::Button, "Season 2").is_some()
            && harness.query_all_by_label_contains("S01E01").next().is_some()
    });
    assert_eq!(
        server.requests("GET", "/Items/129db440ee6554a42e5d8f1350516bab"),
        1,
        "the series itself is asked for, for its picture and facts"
    );
    assert_eq!(
        server.requests("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons"),
        1,
        "and its seasons for the shelf"
    );
    let harness = ui.harness();
    assert_eq!(
        harness
            .get_by_role_and_label(Role::Button, "Season 1")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True),
        "the page's own season is open"
    );
    assert!(
        harness.query_by_role_and_label(Role::Button, "Play S1:E2").is_some(),
        "Play is the season's next episode"
    );
    assert!(
        harness.query_by_label_contains("3 episodes").is_some(),
        "the open season's facts"
    );
}

/// A show's page shelves its seasons and the open season's episodes; the shelf starts at the
/// next episode, and a tap on another season switches it in place.
#[test]
fn a_phones_show_shelves_its_seasons_and_the_next_episode_first() {
    let _config = ConfigDir::new("touch-show-shelf");
    let server = FixtureServer::start();
    server.json("GET", "/Items/129db440ee6554a42e5d8f1350516bab", "item_series");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", "seasons");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes", "episodes");
    let mut ui = phone_page(
        &server,
        Route::Item {
            id: "129db440ee6554a42e5d8f1350516bab".into(),
            name: "Test Show".into(),
        },
    );
    ui.step_until("the open season's episodes", |harness| {
        harness.query_by_role_and_label(Role::Button, "Season 2").is_some()
            && harness.query_all_by_label_contains("S01E02").next().is_some()
    });
    // The next episode (S01E02) is first: further left than the watched S01E01, and at the
    // page's own edge, while its neighbours are scrolled past it.
    let harness = ui.harness();
    let next = harness
        .get_by_role_and_label(Role::Button, "2. Test Show S01E02")
        .rect();
    let first = harness
        .get_by_role_and_label(Role::Button, "1. Test Show S01E01")
        .rect();
    assert!(
        first.left() < next.left(),
        "the next episode is scrolled first: {next:?}, {first:?}"
    );
    assert!(
        (next.left() - (8. + 16.)).abs() < 2.,
        "the next episode at the page's left: {next:?}"
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Play 2. Test Show S01E02")
            .is_some(),
        "the next episode carries the play disc"
    );

    // Another season switches the shelf in place.
    harness.get_by_role_and_label(Role::Button, "Season 2").click();
    ui.step_until("Season 2 open", |harness| {
        harness
            .get_by_role_and_label(Role::Button, "Season 2")
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    });
    assert!(ui.state().nav.is_empty(), "the season opens in place");
}

/// A phone's Settings is a page of ordinary controls: Up and Shift+Tab stay with egui, as they
/// always did, since a phone's frame is egui's own focus walk and not a bar the keyboard enters.
#[test]
fn a_phones_settings_keeps_up_and_shift_tab_for_egui() {
    let _config = config_dir("touch-settings-keys");
    let server = home_server();
    let account = session(&server);
    let label = format!(
        "{} on {}",
        account.user.name,
        account
            .server
            .server_name
            .as_deref()
            .expect("the fixture names its server")
    );
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    harness.get_by_role_and_label(Role::Button, &label).click();
    step_until(&mut harness, "the account menu", |harness| {
        harness.query_by_label("Sign out").is_some()
    });
    harness.get_by_label("Settings").click();
    step_until(&mut harness, "the sections", |harness| {
        harness.query_by_role_and_label(Role::Button, "Playback").is_some()
    });
    let ctx = harness.ctx.clone();
    let shell = harness.state().shell.as_ref().expect("the shell");
    assert_eq!(
        shell.scopes(&ctx),
        vec![crate::keys::Scope::Shell],
        "a phone's page with no cursor keeps its keys to egui and the shell"
    );
}

/// A phone's account menu is a list under the avatar: a long one (more than twelve saved accounts)
/// has a field over it that filters it by name.
#[test]
fn a_phones_long_account_menu_filters_by_name() {
    use crate::config::SavedServer;

    let _config = config_dir("touch-account-filter");
    let mut config = Config::load();
    config.accounts = (1..=14)
        .map(|index| SavedServer {
            url: format!("http://alpha-{index}"),
            server_id: format!("server-{index}"),
            user_id: format!("user-{index}"),
            username: format!("Alpha {index}"),
            server_name: Some(format!("Alpha {index}")),
        })
        .collect();
    config.save().expect("the test's config saves");
    let server = home_server();
    let account = session(&server);
    let label = format!(
        "{} on {}",
        account.user.name,
        account
            .server
            .server_name
            .as_deref()
            .expect("the fixture names its server")
    );
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    harness.get_by_role_and_label(Role::Button, &label).click();
    step_until(&mut harness, "the account menu", |harness| {
        harness.query_by_label_contains("Alpha 14").is_some()
    });
    // The field takes the keyboard with a tap (not on its own, which would raise the soft
    // keyboard over the list), and filters the rows as it's typed.
    let field = harness.get_by_role(egui::accesskit::Role::TextInput).rect().center();
    harness.hover_at(field);
    harness.step();
    harness.drag_at(field);
    harness.step();
    harness.drop_at(field);
    for _ in 0..3 {
        harness.step();
    }
    harness.input_mut().events.push(Event::Text("Alpha 13".to_owned()));
    for _ in 0..3 {
        harness.step();
    }
    assert!(
        harness.query_by_label_contains("Alpha 13").is_some(),
        "the name typed is still there"
    );
    assert!(
        harness.query_by_label_contains("Alpha 5").is_none(),
        "the others are filtered out"
    );
}

/// A person on a phone opens Spotlight's person page, headed by the film it was opened from
/// rather than the first of their works with a picture.
#[test]
fn a_phones_person_is_headed_by_the_film_it_was_opened_from() {
    let _config = ConfigDir::new("touch-person");
    let server = FixtureServer::start();
    let person = "390da78b6dc3e04b14278f448a6be5ac";
    server.json_value(
        "GET",
        "/Items/390da78b6dc3e04b14278f448a6be5ac",
        &serde_json::json!({
            "Id": person,
            "Name": "Robert De Niro",
            "Type": "Person",
            "PremiereDate": "1943-08-17T00:00:00.0000000Z",
            "Overview": "One of the greatest actors of all time.",
        }),
    );
    // Both films have a picture: the first would head the page without a `from`.
    let mut works: serde_json::Value = crate::ui_tests::fixture_json("items_movies");
    works["Items"][0]["BackdropImageTags"] = serde_json::json!(["tag"]);
    let (first, opened_from) = (
        works["Items"][0]["Id"].as_str().expect("an id").to_owned(),
        works["Items"][1]["Id"].as_str().expect("an id").to_owned(),
    );
    server.json_value("GET", "/Items", &works);
    let route = Route::Person {
        id: person.into(),
        name: "Robert De Niro".into(),
        from: Some(opened_from.clone()),
    };
    let mut ui = phone_page(&server, route);
    ui.step_until("the page", |harness| {
        harness.query_by_label_contains("Actor ·").is_some() && harness.query_by_label("In your library · 2").is_some()
    });
    ui.step_until("the band's picture", |_| {
        server.requests("GET", &format!("/Items/{opened_from}/Images/Backdrop")) > 0
    });
    assert_eq!(
        server.requests("GET", &format!("/Items/{first}/Images/Backdrop")),
        0,
        "the first film with a picture doesn't head the page"
    );
}

/// A phone's Favorites is a shelf per kind with *See all*, and a kind with none has no shelf.
#[test]
fn a_phones_favorites_shelves_see_all() {
    let _config = ConfigDir::new("touch-favorites");
    let server = FixtureServer::start();
    let films: serde_json::Value = crate::ui_tests::fixture_json("items_movies");
    let series: serde_json::Value = crate::ui_tests::fixture_json("item_series");
    server.json_value_for_query("GET", "/Items", "includeItemTypes", "Movie", &films);
    server.json_value_for_query(
        "GET",
        "/Items",
        "includeItemTypes",
        "Series",
        &serde_json::json!({ "Items": [series], "TotalRecordCount": 1 }),
    );
    server.json_value_for_query(
        "GET",
        "/Items",
        "includeItemTypes",
        "Episode",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 0 }),
    );
    let mut ui = phone_page(&server, Route::Favorites);
    ui.step_until("the shelves", |harness| {
        harness.query_by_label("Films").is_some() && harness.query_by_label("Shows").is_some()
    });
    assert!(
        ui.harness().query_by_label("2 films \u{b7} 1 show").is_some(),
        "the count per kind under the title"
    );
    assert!(
        ui.harness().query_by_label("Episodes").is_none(),
        "a kind with none has no shelf"
    );
    ui.harness().get_by_role_and_label(Role::Link, "See all favorite films");
    ui.harness()
        .get_by_role_and_label(Role::Link, "See all favorite films")
        .click();
    ui.step();
    assert!(
        ui.state()
            .nav
            .iter()
            .any(|nav| matches!(nav, NavRequest::Push(Route::FavoritesOf(BaseItemKind::Movie)))),
        "See all opens the kind's list: {:?}",
        ui.state().nav
    );
}

/// A phone's cast keeps a long name inside the page: its cell starts at the 16-point margin, so
/// the centred name can't run past it.
#[test]
fn a_phones_cast_keeps_its_names_inside_the_page() {
    let _config = ConfigDir::new("touch-cast-name");
    let server = FixtureServer::start();
    server.json("GET", "/Items/d265861eae31cee1d44b13adac305eac", "item_movie");
    let mut ui = movie_page(&server);
    ui.step_until("the cast", |harness| {
        harness.query_by_role_and_label(Role::Button, "Ada Lovelace").is_some()
    });
    let cast = ui.harness().get_by_role_and_label(Role::Button, "Ada Lovelace").rect();
    assert!(
        (cast.left() - 24.).abs() < 1.,
        "the first cast cell at the page's 16: {cast:?}"
    );
}

/// The grid makes its cards three across the phone, the letter bar in the page's right margin,
/// rather than one 150-point card a row.
#[test]
fn a_phones_library_grid_fills_its_rows() {
    let _config = ConfigDir::new("touch-grid");
    let server = home_server();
    let mut ui = phone_page(&server, movies_route());
    ui.step_until("the grid", |harness| harness.query_by_label("2 items").is_some());
    let first = ui
        .harness()
        .get_by_role_and_label(Role::Button, "Second Movie (2025)")
        .rect();
    let second = ui
        .harness()
        .get_by_role_and_label(Role::Button, "Test Movie (2024)")
        .rect();
    assert!((first.top() - second.top()).abs() < 1., "both on the first row");
    let width = first.width();
    assert!((90.0..97.0).contains(&width), "a third of the row each, not {width}");
}

/// A phone's library toolbar fits the width: the sort pill naming its choice, its order
/// button and a Filters pill at the right, with no sideways row and no filter pills off screen.
#[test]
fn a_phones_library_toolbar_fits_sort_and_filters() {
    let _config = ConfigDir::new("touch-library-pills");
    let server = home_server();
    let mut ui = phone_page(&server, movies_route());
    ui.step_until("the grid", |harness| harness.query_by_label("2 items").is_some());
    let harness = ui.harness();
    let sort = harness.get_by_role_and_label(Role::ComboBox, "Sort");
    let order = harness.get_by_label("Sort descending").rect();
    let filters = harness.get_by_role_and_label(Role::Button, "Filters").rect();
    let sort_rect = sort.rect();
    assert_eq!(
        sort.accesskit_node().value().as_deref(),
        Some("Name"),
        "the sort pill names its choice"
    );
    assert!(sort_rect.left() < order.left(), "the sort first, then its order");
    assert!(
        order.left() + order.width() <= filters.left(),
        "then Filters at the right"
    );
    let window = harness.ctx.content_rect();
    assert!(
        filters.right() <= window.left() + 369. - 16. + 1.,
        "Filters inside the page's 16-point margin: {filters:?}"
    );
    for name in ["Progress", "Rating", "Year", "Resolution", "Genres and tags"] {
        assert!(
            harness.query_by_label(name).is_none(),
            "{name} moves into the Filters sheet"
        );
    }
    assert!(
        harness.query_by_label("Clear filters").is_none(),
        "nothing to clear yet"
    );
}

/// The Filters pill opens a sheet of the filters this library offers; picking one opens its
/// choices, a pick applies at once and lights the pill, and *Clear filters* clears it.
#[test]
fn a_phones_library_filters_sheet_filters_the_grid() {
    let _config = ConfigDir::new("touch-library-pill-filter");
    let server = home_server();
    let mut ui = phone_page(&server, movies_route());
    ui.step_until("the grid", |harness| harness.query_by_label("2 items").is_some());
    ui.harness().get_by_role_and_label(Role::Button, "Filters").click();
    ui.step_until("the filters sheet", |harness| {
        harness.query_by_label("Progress, Any progress").is_some()
    });
    for _ in 0..6 {
        ui.step();
    }
    ui.harness().get_by_label("Progress, Any progress").click();
    ui.step_until("the progress choices", |harness| {
        harness.query_by_label("Unwatched").is_some()
    });
    for _ in 0..6 {
        ui.step();
    }
    ui.harness().get_by_label("Unwatched").click();
    ui.step_until("the pill on", |harness| {
        harness
            .get_by_role_and_label(Role::Button, "Filters")
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
            && harness.query_by_label("Unwatched").is_none()
    });
    ui.harness().get_by_role_and_label(Role::Button, "Filters").click();
    ui.step_until("the sheet with Clear", |harness| {
        harness.query_by_label("Progress, Unwatched").is_some()
    });
    // Let the sheet finish rising before tapping its last row.
    for _ in 0..6 {
        ui.step();
    }
    ui.harness().get_by_label("Clear filters").click();
    ui.step_until("the filter cleared", |harness| {
        harness
            .get_by_role_and_label(Role::Button, "Filters")
            .accesskit_node()
            .toggled()
            != Some(Toggled::True)
            && harness.query_by_label("Clear filters").is_none()
    });
}

/// The Filters sheet's *Genres and tags* row opens their sheet; a tap on a value includes it and
/// lights the Filters pill.
#[test]
fn a_phones_library_genres_and_tags_open_a_sheet() {
    let _config = ConfigDir::new("touch-library-values");
    let server = home_server();
    let mut ui = phone_page(&server, movies_route());
    ui.step_until("the grid", |harness| harness.query_by_label("2 items").is_some());
    ui.harness().get_by_role_and_label(Role::Button, "Filters").click();
    ui.step_until("the filters sheet", |harness| {
        harness.query_by_label("Genres and tags").is_some()
    });
    for _ in 0..6 {
        ui.step();
    }
    ui.harness().get_by_label("Genres and tags").click();
    ui.step_until("the genres", |harness| harness.query_by_label("Comedy").is_some());
    for _ in 0..6 {
        ui.step();
    }
    ui.harness().get_by_label("Comedy").click();
    ui.step_until("Comedy chosen", |harness| {
        harness
            .get_by_role_and_label(Role::Button, "Filters")
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
            && harness.query_by_label("Comedy").is_none()
    });
}

/// A phone's library cards reserve two lines for their titles: the room under a poster is
/// taller than a single title and subtitle line.
#[test]
fn a_phones_library_cards_wrap_their_titles() {
    let _config = ConfigDir::new("touch-grid-wrap");
    let server = home_server();
    let mut ui = phone_page(&server, movies_route());
    ui.step_until("the grid", |harness| harness.query_by_label("2 items").is_some());
    let card = ui
        .harness()
        .get_by_role_and_label(Role::Button, "Test Movie (2024)")
        .rect();
    let poster_h = card.width() * 1.5;
    assert!(
        card.height() - poster_h > 50.,
        "room for two title lines under the poster (one line takes 44): {card:?}"
    );
}

/// A phone's letter bar jumps the grid to a name's letter.
#[test]
fn a_phones_letter_bar_jumps_to_a_name() {
    let _config = ConfigDir::new("touch-letters");
    let server = FixtureServer::start();
    let films: Vec<serde_json::Value> = ('A'..='Z')
        .map(|letter| {
            serde_json::json!({
                "Id": format!("film-{letter}"),
                "Name": format!("{letter} Movie"),
                "Type": "Movie",
                "ImageTags": {}
            })
        })
        .collect();
    // The names before M, which the jump asks the server to count.
    server.json_value_for_query(
        "GET",
        "/Items",
        "nameLessThan",
        "M",
        &serde_json::json!({ "Items": [], "TotalRecordCount": 12 }),
    );
    server.json_value(
        "GET",
        "/Items",
        &serde_json::json!({ "Items": films, "TotalRecordCount": 26 }),
    );
    server.json("GET", "/Items/Filters", "item_filters");
    let mut ui = phone_page(&server, movies_route());
    ui.step_until("the grid", |harness| harness.query_by_label("26 items").is_some());
    ui.harness().get_by_role_and_label(Role::Button, "Jump to #");
    ui.harness().get_by_label("Jump to M").click();
    ui.step_until("M at the top", |harness| {
        harness.query_by_role_and_label(Role::Button, "M Movie").is_some()
    });
    let m = ui.harness().get_by_role_and_label(Role::Button, "M Movie").rect();
    assert!(m.top() < 300., "the grid jumped to M: {m:?}");
    assert!(ui.harness().query_by_label("A Movie").is_none(), "A scrolled away");
    assert_eq!(
        ui.harness().get_by_label("Jump to M").accesskit_node().toggled(),
        Some(Toggled::True),
        "the bar marks the row's letter"
    );
}

/// A long press on a card opens its menu, as a right click does with a mouse, and doesn't open
/// the card.
#[test]
fn a_long_press_on_a_card_opens_its_menu() {
    let _config = ConfigDir::new("touch-long-press");
    let server = home_server();
    let mut ui = phone_page(&server, movies_route());
    ui.step_until("the grid", |harness| harness.query_by_label("2 items").is_some());
    let at = ui
        .harness()
        .get_by_role_and_label(Role::Button, "Test Movie (2024)")
        .rect()
        .center();
    press(ui.harness_mut(), at, true);
    ui.step_until("the card's menu", |harness| harness.query_by_label("Watched").is_some());
    press(ui.harness_mut(), at, false);
    ui.step();
    assert!(ui.state().nav.is_empty(), "the press didn't open the card");
    assert!(ui.harness().query_by_label("Watched").is_some(), "the menu stays open");
}

/// A finger down at `pos` (or up again), as Android reports it: a touch, and the pointer egui
/// makes of it.
fn press(harness: &mut Harness<'static, crate::ui_tests::PageRun>, pos: Pos2, down: bool) {
    let input = harness.input_mut();
    input.events.push(Event::Touch {
        device_id: TouchDeviceId(0),
        id: TouchId(0),
        phase: if down { TouchPhase::Start } else { TouchPhase::End },
        pos,
        force: None,
    });
    if down {
        input.events.push(Event::PointerMoved(pos));
    }
    input.events.push(Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: down,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
}

/// The movie the fixtures give.
const MOVIE: &str = "d265861eae31cee1d44b13adac305eac";

fn movie_page(server: &FixtureServer) -> PageHarness {
    phone_page(
        server,
        Route::Item {
            id: MOVIE.into(),
            name: "Test Movie (2024)".into(),
        },
    )
}

/// An item page on a phone is Spotlight's: Resume (or Play) across the page less the More button
/// and the gap before it, More as a 44 round button, and no other action on the page itself.
#[test]
fn a_phones_item_page_has_resume_and_more() {
    let _config = ConfigDir::new("touch-item");
    let server = FixtureServer::start();
    server.json("GET", "/Items/d265861eae31cee1d44b13adac305eac", "item_movie");
    let mut ui = movie_page(&server);
    ui.step_until("the item", |harness| harness.query_by_label("More").is_some());
    let play = ui.harness().get_by_label_contains("Play").rect();
    // The page's 16 either side, inside the harness's own 8, less More and the 14 before it.
    let across = PHONE.x - 2. * 8. - 2. * 16.;
    assert!(
        (play.width() - (across - 58.)).abs() < 1.,
        "Play across the page less More, not {}",
        play.width()
    );
    let more = ui.harness().get_by_role_and_label(Role::Button, "More").rect();
    // The drawn circle is 44; its hit area is a finger's 48.
    assert!((more.width() - 48.).abs() < 1., "More a 44 round button: {more:?}");
    assert!(
        (more.center().x - (PHONE.x - 8. - 16. - 22.)).abs() < 2.,
        "More's centre 22 in from the page's right edge: {more:?}"
    );
    // The page's only actions: everything else is in More's sheet.
    for name in ["Watched", "Favorite", "From start", "Download", "Shuffle"] {
        assert!(
            ui.harness().query_by_role_and_label(Role::Button, name).is_none(),
            "{name} is in the sheet, not on the page"
        );
    }
    // The words are left-aligned at the page's 16, not centred under a poster.
    let title = ui.harness().get_by_label("Test Movie (2024)").rect();
    assert!(
        (title.left() - (8. + 16.)).abs() < 2.,
        "the title at the page's left: {title:?}"
    );
}

/// Resume plays the item the page shows.
#[test]
fn a_phones_resume_plays_the_item() {
    let _config = ConfigDir::new("touch-item-play");
    let server = FixtureServer::start();
    server.json("GET", "/Items/d265861eae31cee1d44b13adac305eac", "item_movie");
    let mut ui = movie_page(&server);
    ui.step_until("the item's Resume", |harness| {
        harness.query_by_role_and_label(Role::Button, "Play").is_some()
    });
    ui.harness().get_by_role_and_label(Role::Button, "Play").click();
    ui.step_until("the negotiation", |_| {
        server.requests("POST", "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo") == 1
    });
}

/// A movie part watched, with a trailer, for its sheet: Resume on the page and everything else in
/// More.
fn resumable_movie_server() -> FixtureServer {
    let server = FixtureServer::start();
    let mut movie: serde_json::Value = crate::ui_tests::fixture_json("item_movie");
    movie["LocalTrailerCount"] = serde_json::json!(1);
    movie["UserData"]["PlaybackPositionTicks"] = serde_json::json!(60_000_000i64);
    movie["UserData"]["Played"] = serde_json::json!(false);
    movie["UserData"]["IsFavorite"] = serde_json::json!(false);
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    server
}

/// More opens the sheet with every action the page left out, in its three groups; a row that
/// toggles says its state, and the one picked is carried out on the server.
#[test]
fn a_phones_more_sheet_carries_the_items_actions() {
    let _config = ConfigDir::new("touch-item-sheet");
    let server = resumable_movie_server();
    server.status("POST", "/UserPlayedItems/d265861eae31cee1d44b13adac305eac", 204);
    let mut ui = movie_page(&server);
    ui.step_until("the page's Resume", |harness| {
        harness.query_by_label("Resume").is_some()
    });
    ui.harness().get_by_role_and_label(Role::Button, "More").click();
    ui.step_until("the sheet", |harness| harness.query_by_label("Mark watched").is_some());
    // Let the sheet finish rising: its rows reach the bottom edge once it has.
    for _ in 0..6 {
        ui.step();
    }
    for name in [
        "From start",
        "Trailer",
        "Mark watched",
        "Add to favorites",
        "Add to playlist",
        "Download",
        "Sync subtitles",
        "Media info",
    ] {
        assert!(ui.harness().query_by_label(name).is_some(), "{name} is in the sheet");
    }
    // The sheet sits at the bottom of the screen, over the dimmed page, its last row in the
    // lower part of the window (above the gesture room the harness keeps).
    let media = ui.harness().get_by_label("Media info").rect();
    assert!(
        media.bottom() <= PHONE.y && media.bottom() > PHONE.y - 200.,
        "the sheet at the bottom: {media:?}"
    );

    ui.harness().get_by_label("Mark watched").click();
    ui.step_until("the mark on the server", |_| {
        server.requests("POST", "/UserPlayedItems/d265861eae31cee1d44b13adac305eac") == 1
    });
    ui.step_until("the sheet closed", |harness| {
        harness.query_by_label("Mark watched").is_none()
    });

    // And a favorite from the same sheet.
    ui.harness().get_by_role_and_label(Role::Button, "More").click();
    ui.step_until("the sheet again", |harness| {
        harness.query_by_label("Add to favorites").is_some()
    });
    ui.harness().get_by_label("Add to favorites").click();
    ui.step_until("the favorite on the server", |_| {
        server.requests("POST", "/UserFavoriteItems/d265861eae31cee1d44b13adac305eac") == 1
    });
}

/// A movie already favorite and watched: the sheet's toggles say what they would turn off.
#[test]
fn a_phones_sheet_names_its_toggles_state() {
    let _config = ConfigDir::new("touch-item-sheet-state");
    let server = FixtureServer::start();
    let mut movie: serde_json::Value = crate::ui_tests::fixture_json("item_movie");
    movie["UserData"]["IsFavorite"] = serde_json::json!(true);
    movie["UserData"]["Played"] = serde_json::json!(true);
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let mut ui = movie_page(&server);
    ui.step_until("the page", |harness| harness.query_by_label("More").is_some());
    ui.harness().get_by_role_and_label(Role::Button, "More").click();
    ui.step_until("the sheet", |harness| {
        harness.query_by_label("Mark unwatched").is_some()
    });
    assert!(ui.harness().query_by_label("Remove from favorites").is_some());
    assert_eq!(
        ui.harness()
            .get_by_role_and_label(Role::Button, "Mark unwatched")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
}

/// The item's versions: the sheet's last group lists them, the page's version checked, and a
/// pick changes what the page plays next time.
#[test]
fn a_phones_versions_are_a_group_in_the_sheet() {
    let _config = ConfigDir::new("touch-item-versions-sheet");
    let server = FixtureServer::start();
    let movie: serde_json::Value = crate::ui_tests::fixture_json("item_movie");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let mut ui = movie_page(&server);
    ui.step_until("the page", |harness| harness.query_by_label("More").is_some());
    ui.harness().get_by_role_and_label(Role::Button, "More").click();
    ui.step_until("the versions", |harness| harness.query_by_label("4K HEVC").is_some());
    for name in ["1080p", "720p", "4K HEVC"] {
        assert!(ui.harness().query_by_label(name).is_some(), "{name} is a version row");
    }
    assert_eq!(
        ui.harness()
            .get_by_role_and_label(Role::Button, "4K HEVC")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
    // The sheet fits its rows; the last version's row is in reach without a scroll.
    ui.harness().get_by_label("4K HEVC").click();
    ui.step_until("the sheet closed", |harness| {
        harness.query_by_label("4K HEVC").is_none()
    });
    // The page now plays the version picked: the picker is in the sheet, so the item's Play
    // asks the server about that source.
    ui.harness().get_by_role_and_label(Role::Button, "Play").click();
    ui.step_until("the negotiation", |_| {
        server.requests("POST", "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo") == 1
    });
    let bodies = server.bodies("POST", "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo");
    assert!(
        bodies
            .iter()
            .any(|body| body["MediaSourceId"] == serde_json::json!("206bafb9b9f224c11c729f57b93f7f08")),
        "the version picked in the sheet is the one played: {bodies:?}"
    );
}

/// A long synopsis shows its first lines with *More*, which opens the rest and becomes *Less*.
#[test]
fn a_phones_synopsis_opens_with_more() {
    let _config = ConfigDir::new("touch-overview");
    let server = FixtureServer::start();
    let mut movie: serde_json::Value = crate::ui_tests::fixture_json("item_movie");
    movie["Overview"] = "A long synopsis that goes on and on. ".repeat(12).into();
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    let mut ui = movie_page(&server);
    ui.step_until("the synopsis", |harness| {
        harness.query_by_label_contains("A long synopsis").is_some()
    });
    let closed = ui.harness().get_by_label_contains("A long synopsis").rect().height();
    ui.harness().get_by_label("Show more").click();
    ui.step_until("the whole synopsis", |harness| {
        harness.query_by_label("Show less").is_some()
    });
    let open = ui.harness().get_by_label_contains("A long synopsis").rect().height();
    assert!(open > closed * 1.5, "the synopsis grew from {closed} to {open}");
}

/// An episode's own page names the episode in its Play (or Resume): the page is about that
/// episode, not its season.
#[test]
fn a_phones_episode_page_names_the_episode() {
    let _config = ConfigDir::new("touch-episode-label");
    const EPISODE: &str = "e51152973c703b1f990b1a3e339280c8";
    let server = FixtureServer::start();
    let episodes: serde_json::Value = crate::ui_tests::fixture_json("episodes");
    let episode = episodes["Items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["Id"] == EPISODE))
        .expect("the episode")
        .clone();
    server.json_value("GET", "/Items/e51152973c703b1f990b1a3e339280c8", &episode);
    let mut ui = phone_page(
        &server,
        Route::Item {
            id: EPISODE.into(),
            name: "Test Show S01E02".into(),
        },
    );
    ui.step_until("the episode's Play", |harness| {
        harness.query_by_label("Play S1:E2").is_some()
    });
}

/// A phone's series has its seasons on a shelf, the next episode's season open from the start
/// with its episodes under the shelf; a tap on another season opens that one, and a tap on the
/// open one leaves it open.
#[test]
fn a_phones_series_picks_its_season_from_a_shelf() {
    let _config = ConfigDir::new("touch-seasons");
    let server = FixtureServer::start();
    server.json("GET", "/Items/129db440ee6554a42e5d8f1350516bab", "item_series");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Seasons", "seasons");
    server.json("GET", "/Shows/129db440ee6554a42e5d8f1350516bab/Episodes", "episodes");
    let mut ui = phone_page(
        &server,
        Route::Item {
            id: "129db440ee6554a42e5d8f1350516bab".into(),
            name: "Test Show".into(),
        },
    );
    let open = |harness: &Harness<'static, crate::ui_tests::PageRun>, name: &str| {
        harness
            .query_by_role_and_label(Role::Button, name)
            .is_some_and(|season| season.accesskit_node().toggled() == Some(Toggled::True))
    };
    ui.step_until("Season 1 open with its episodes", |harness| {
        open(harness, "Season 1") && harness.query_all_by_label_contains("S01E01").next().is_some()
    });
    assert!(!open(ui.harness(), "Season 2"));

    ui.harness().get_by_role_and_label(Role::Button, "Season 2").click();
    ui.step_until("Season 2 open", |harness| open(harness, "Season 2"));
    assert!(!open(ui.harness(), "Season 1"));

    ui.harness().get_by_role_and_label(Role::Button, "Season 2").click();
    for _ in 0..5 {
        ui.step();
    }
    assert!(open(ui.harness(), "Season 2"), "the open season stays open");
}

/// A phone in landscape, less the cutout at its left edge.
const LANDSCAPE: egui::Vec2 = egui::vec2(760., 369.);
const CUTOUT: f32 = 32.;

/// The player page over a session with no player behind it ([`crate::playback::PlaybackManager::
/// start_for_test`]): an episode with a previous and a next one, chapters, and an intro playing.
pub struct PlayerRun {
    session: Option<Session>,
    services: Option<Services>,
    player: Option<crate::views::player::PlayerPage>,
    /// What the page sent the session.
    pub sent: Option<tokio::sync::mpsc::UnboundedReceiver<crate::playback::UiCommand>>,
    /// The keys the app took, waiting for this frame, as the shell hands the player its own.
    keys: Vec<crate::keys::Press>,
}

impl PlayerRun {
    pub fn new(server: &FixtureServer) -> Self {
        Self {
            session: Some(session(server)),
            services: None,
            player: None,
            sent: None,
            keys: Vec::new(),
        }
    }

    /// The signed-in user may manage subtitles, which is what offers the subtitle search.
    pub fn with_subtitle_management(mut self) -> Self {
        if let Some(session) = &mut self.session {
            session.user.policy = Some(jellyfin::models::UserPolicy {
                enable_subtitle_management: true,
            });
        }
        self
    }

    /// Applies the settings menu's adjustments, as the page does when one is changed.
    pub fn adjust(&mut self, adjustments: crate::playback::Adjustments) {
        self.services
            .as_mut()
            .expect("the services are made")
            .adjust(adjustments);
    }

    /// Hands the services a subtitle the server downloaded, as the search dialog does.
    pub fn add_downloaded_subtitle(&mut self, item_id: &str, sources: &[jellyfin::models::MediaSourceInfo]) -> bool {
        self.services
            .as_mut()
            .expect("the services are made")
            .add_downloaded_subtitle(item_id, sources)
    }

    /// Queues the presses `keys::take` gave the shell for the next frame.
    pub fn presses(&mut self, presses: impl IntoIterator<Item = crate::keys::Press>) {
        self.keys.extend(presses);
    }

    /// The services the player draws with.
    pub fn services(&mut self) -> &mut Services {
        self.services.as_mut().expect("the services are made")
    }

    /// The running session's state, as the page reads it.
    pub fn now_playing(&self) -> Option<&crate::playback::NowPlaying> {
        self.services.as_ref()?.playback.now_playing()
    }

    /// The services, for a test that moves what the page only reads (the sleep timer's clock).
    pub fn services_mut(&mut self) -> Option<&mut Services> {
        self.services.as_mut()
    }

    /// The running session's state, to move it as a test needs (near the end, say).
    pub fn now_playing_mut(&mut self) -> Option<&mut crate::playback::NowPlaying> {
        self.services.as_mut()?.playback.now_playing_mut()
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        use std::time::Duration;

        use crate::markers::{Chapter, Segment, SegmentKind};

        let ctx = ui.ctx().clone();
        if self.services.is_none() {
            let session = self.session.take().expect("the session is taken once");
            super::assert_config_dir();
            let mut services = Services::new(session, &ctx);
            let episodes: serde_json::Value = crate::ui_tests::fixture_json("episodes");
            let item = |index: usize| -> jellyfin::models::BaseItemDto {
                serde_json::from_value(episodes["Items"][index].clone()).expect("an episode")
            };
            let movie: jellyfin::models::BaseItemDto = crate::ui_tests::fixture_json("item_movie");
            let source = movie.media_sources[0].clone();
            self.sent = Some(services.playback.start_for_test(item(1), source));
            let state = services.playback.now_playing_mut().expect("the session");
            state.previous = Some(item(0));
            state.next = Some(item(2));
            state.chapters = ["Cold open", "The wreck", "Night boat"]
                .iter()
                .enumerate()
                .map(|(index, name)| Chapter {
                    start: Duration::from_secs(index as u64 * 15 * 60),
                    name: Some((*name).to_owned()),
                    image_tag: None,
                    index,
                })
                .collect();
            state.segments = vec![Segment {
                kind: SegmentKind::Intro,
                start: Duration::from_secs(11 * 60),
                end: Duration::from_secs(13 * 60),
            }];
            self.services = Some(services);
        }
        let services = self.services.as_mut().expect("the services are made");
        let mut nav = Vec::new();
        let mut cx = PageCx {
            ctx: &ctx,
            services,
            nav: &mut nav,
            render_state: None,
        };
        let presses = std::mem::take(&mut self.keys);
        let player = self.player.get_or_insert_with(crate::views::player::PlayerPage::new);
        // As the shell routes them: the player's keys are the player's, before anything is drawn.
        for press in presses {
            if let Some(action) = press.action(crate::keys::Scope::Player) {
                player.on_key(action, &mut cx);
            }
        }
        player.show(ui, &mut cx);
    }

    /// The commands the page has sent since this was last asked.
    pub fn commands(&mut self) -> Vec<crate::playback::UiCommand> {
        let sent = self.sent.as_mut().expect("the session started");
        std::iter::from_fn(|| sent.try_recv().ok()).collect()
    }
}

/// The player on a phone in landscape with a cutout at its left edge, controls up.
fn phone_player(server: &FixtureServer) -> Harness<'static, PlayerRun> {
    let mut harness = build_harness(LANDSCAPE, PlayerRun::new(server), |ui, run| run.show(ui));
    crate::layout::set_touch(&harness.ctx, true);
    harness.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: CUTOUT,
        ..Default::default()
    }));
    for _ in 0..3 {
        harness.step();
    }
    harness
}

/// The controls keep clear of the cutout, as far in from both sides so they stay centred on the
/// picture, with play/pause in the middle between the skips and the episodes.
#[test]
fn a_phones_player_keeps_its_controls_in_the_safe_area() {
    let _config = ConfigDir::new("touch-player-safe");
    let server = FixtureServer::start();
    let harness = phone_player(&server);
    let window = harness.ctx.viewport_rect();
    let rect = |name: &str| harness.get_by_label(name).rect();
    let left = rect("Back").left() - window.left();
    let right = window.right() - rect("Settings").right();
    assert!(left >= CUTOUT, "Back clear of the cutout ({left})");
    assert!(
        (left - right).abs() < 1.,
        "as far in from both sides: {left} and {right}"
    );
    let seek = rect("Seek");
    assert!(seek.left() >= window.left() + CUTOUT && seek.right() <= window.right() - CUTOUT);
    let middle = window.center().x;
    let play = rect("Pause");
    assert!((play.center().x - middle).abs() < 1., "play/pause in the middle");
    let order = ["Previous episode", "Back 10 s", "Pause", "Forward 10 s", "Next episode"];
    let xs: Vec<f32> = order.iter().map(|name| rect(name).center().x).collect();
    assert!(xs.windows(2).all(|pair| pair[0] < pair[1]), "left to right: {order:?}");
    for name in ["Chapters", "Subtitles", "Settings"] {
        assert!(rect(name).top() < play.top(), "{name} along the top");
    }
}

/// Media3 on a phone still offers the aspect modes in the full-screen settings' General tab,
/// and picking one updates the session and the player.
#[test]
fn a_phones_player_settings_choose_the_aspect_ratio_on_media3() {
    use crate::playback::{Aspect, UiCommand};

    let _config = ConfigDir::new("touch-player-aspect");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    harness.state_mut().now_playing_mut().expect("the session").mpv = false;
    harness.step();
    harness.get_by_label("Settings").click();
    for _ in 0..3 {
        harness.step();
    }
    harness.state_mut().commands();
    harness.get_by_role_and_label(Role::ComboBox, "Aspect ratio").click();
    for _ in 0..3 {
        harness.step();
    }
    harness.get_by_label("Fill").click();
    for _ in 0..3 {
        harness.step();
    }
    let sent = harness.state_mut().commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SetAspect(Aspect::Fill)]),
        "{sent:?}"
    );
    assert_eq!(harness.state().now_playing().unwrap().aspect, Aspect::Fill);
}

/// The top bar's aspect button cycles Fit, Fill, Stretch, 16:9 and 4:3 on a phone.
#[test]
fn a_phones_player_aspect_button_cycles_the_modes() {
    use crate::playback::{Aspect, UiCommand};

    let _config = ConfigDir::new("touch-player-aspect-button");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    harness.state_mut().now_playing_mut().expect("the session").mpv = false;
    harness.state_mut().commands();
    for expected in [
        Aspect::Fill,
        Aspect::Stretch,
        Aspect::Widescreen,
        Aspect::Standard,
        Aspect::Fit,
    ] {
        harness.get_by_label("Aspect ratio").click();
        for _ in 0..2 {
            harness.step();
        }
        let sent = harness.state_mut().commands();
        assert!(
            matches!(sent.as_slice(), [UiCommand::SetAspect(a)] if *a == expected),
            "{sent:?}"
        );
        assert_eq!(harness.state().now_playing().unwrap().aspect, expected);
    }
}

/// Settings opened over an already paused video doesn't pause or resume it.
#[test]
fn a_phones_player_settings_leave_a_paused_video_paused() {
    let _config = ConfigDir::new("touch-player-settings-paused");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    harness.state_mut().now_playing_mut().expect("the session").paused = true;
    harness.step();
    harness.state_mut().commands();
    harness.get_by_label("Settings").click();
    for _ in 0..3 {
        harness.step();
    }
    assert!(
        harness.state_mut().commands().is_empty(),
        "opening settings doesn't send a pause over a paused picture"
    );
    harness.key_press(egui::Key::Escape);
    for _ in 0..3 {
        harness.step();
    }
    assert!(
        harness.state_mut().commands().is_empty(),
        "closing settings leaves it paused"
    );
}

/// The middle's buttons pause and skip, and the skip pill shows over an intro.
#[test]
fn a_phones_player_buttons_pause_and_skip() {
    use crate::playback::UiCommand;

    let _config = ConfigDir::new("touch-player-buttons");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    harness.state_mut().commands();
    harness.get_by_label("Back 10 s").click();
    harness.step();
    harness.get_by_label("Pause").click();
    harness.step();
    let sent = harness.state_mut().commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SeekBy(by), UiCommand::TogglePause] if *by == -10.),
        "{sent:?}"
    );
    harness.get_by_label("Skip intro");
}

/// Near the end the up-next card comes up over the clock, below the middle's buttons rather than
/// over them.
#[test]
fn a_phones_up_next_card_keeps_clear_of_the_middle() {
    let _config = ConfigDir::new("touch-player-up-next");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    {
        let services = harness.state_mut().services.as_mut().expect("the services");
        let state = services.playback.now_playing_mut().expect("the session");
        state.position = std::time::Duration::from_secs(47 * 60 + 50);
        state.position_at = std::time::Instant::now();
    }
    for _ in 0..3 {
        harness.step();
    }
    // The buttons, and the card's padding round them.
    let card = harness
        .get_by_label("Play now")
        .rect()
        .union(harness.get_by_label("Cancel").rect())
        .expand(8.);
    for name in ["Back 10 s", "Pause", "Forward 10 s", "Next episode"] {
        let button = harness.get_by_label(name).rect();
        assert!(
            !card.intersects(button),
            "the card clear of {name}: {card:?} and {button:?}"
        );
    }
    assert!(
        card.bottom() < harness.get_by_label("Seek").rect().top(),
        "the card over the seek bar"
    );
}

/// The skip and up-next prompts stay put when a tap on the video toggles the controls.
#[test]
fn a_phones_prompt_does_not_move_with_the_controls() {
    let _config = ConfigDir::new("touch-player-prompt-still");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    {
        let services = harness.state_mut().services.as_mut().expect("the services");
        let state = services.playback.now_playing_mut().expect("the session");
        state.position = std::time::Duration::from_secs(47 * 60 + 50);
        state.position_at = std::time::Instant::now();
    }
    for _ in 0..3 {
        harness.step();
    }
    let before = harness.get_by_label("Play now").rect();
    let player = harness.state_mut().player.as_mut().expect("the player");
    player.set_controls_visible_for_test(false);
    for _ in 0..3 {
        harness.step();
    }
    let after = harness.get_by_label("Play now").rect();
    assert_eq!(after, before, "the prompt moved when the controls hid");
    harness
        .state_mut()
        .player
        .as_mut()
        .expect("the player")
        .set_controls_visible_for_test(true);
    for _ in 0..3 {
        harness.step();
    }
    assert_eq!(
        harness.get_by_label("Play now").rect(),
        before,
        "the prompt moved when the controls came back"
    );
}

/// The subtitles button turns the default track off, and the same one back on.
#[test]
fn a_phones_subtitles_button_turns_them_off_and_on() {
    use crate::playback::{SubtitleChoice, UiCommand};

    let _config = ConfigDir::new("touch-player-subtitles");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    harness.state_mut().commands();
    let toggled = |harness: &Harness<'static, PlayerRun>| harness.get_by_label("Subtitles").accesskit_node().toggled();
    assert_eq!(toggled(&harness), Some(Toggled::True), "the default track shows");
    harness.get_by_label("Subtitles").click();
    harness.step();
    harness.step();
    assert_eq!(toggled(&harness), Some(Toggled::False));
    harness.get_by_label("Subtitles").click();
    harness.step();
    let sent = harness.state_mut().commands();
    assert!(
        matches!(
            sent.as_slice(),
            [
                UiCommand::Subtitle(SubtitleChoice::Off),
                UiCommand::Subtitle(SubtitleChoice::Stream(3))
            ]
        ),
        "{sent:?}"
    );
}

/// Settings opens full screen with its tabs on the left; opening pauses the video, a track
/// picked there goes to the session, and Back (Escape) closes it and resumes without leaving
/// the player.
#[test]
fn a_phones_player_settings_open_full_screen_and_pause() {
    use crate::playback::UiCommand;

    let _config = ConfigDir::new("touch-player-sheet");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    harness.state_mut().commands();
    harness.get_by_label("Settings").click();
    for _ in 0..3 {
        harness.step();
    }
    let sent = harness.state_mut().commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SetPause(true)]),
        "opening settings paused the video: {sent:?}"
    );
    let content = harness.ctx.content_rect();
    let audio = harness.get_by_role_and_label(Role::Tab, "Audio");
    assert!(audio.rect().left() < content.center().x, "the tabs are down the left");
    assert!(
        harness.query_by_role_and_label(Role::Button, "Search").is_none()
            && harness.query_by_role_and_label(Role::Button, "Subtitles").is_none(),
        "the player's controls are not drawn behind the full-screen settings"
    );
    audio.click();
    for _ in 0..2 {
        harness.step();
    }
    harness.state_mut().commands();
    harness.get_by_label_contains("Japanese").click();
    for _ in 0..2 {
        harness.step();
    }
    let sent = harness.state_mut().commands();
    assert!(matches!(sent.as_slice(), [UiCommand::Audio(2)]), "{sent:?}");

    harness.key_press(egui::Key::Escape);
    for _ in 0..2 {
        harness.step();
    }
    assert!(
        harness.query_by_role_and_label(Role::Tab, "Audio").is_none(),
        "the settings closed"
    );
    let sent = harness.state_mut().commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SetPause(false)]),
        "closing settings resumed playback: {sent:?}"
    );
    assert!(
        !sent.iter().any(|command| matches!(command, UiCommand::Stop)),
        "{sent:?}"
    );
}

/// The sheet's General tab steps the sleep timer from its plus, and puts it back from reset, and
/// shows the playback info from its switch.
#[test]
fn a_phones_settings_sheet_sets_the_sleep_timer_and_the_info() {
    use crate::playback::SleepTimer;

    let _config = ConfigDir::new("touch-player-sleep");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    // A phone plays through Media3, which has no deinterlace row; it still has the aspect row,
    // and the full-screen settings scroll to the timer.
    harness.state_mut().now_playing_mut().expect("the session").mpv = false;
    harness.get_by_label("Settings").click();
    for _ in 0..3 {
        harness.step();
    }
    harness.get_by_role_and_label(Role::Tab, "General").click();
    for _ in 0..2 {
        harness.step();
    }
    harness.get_by_label("Increase sleep timer").click();
    for _ in 0..2 {
        harness.step();
    }
    let sleep = harness
        .state_mut()
        .services_mut()
        .expect("the services")
        .playback
        .sleep();
    assert!(matches!(sleep, Some(SleepTimer::In(_))), "{sleep:?}");
    harness.get_by_label("Reset sleep timer").click();
    for _ in 0..2 {
        harness.step();
    }
    let sleep = harness
        .state_mut()
        .services_mut()
        .expect("the services")
        .playback
        .sleep();
    assert_eq!(sleep, None);

    assert!(harness.query_by_label("Because").is_none());
    harness.get_by_label("On").click();
    for _ in 0..4 {
        harness.step();
    }
    // The overlay shows once the full-screen settings close.
    harness.key_press(egui::Key::Escape);
    for _ in 0..4 {
        harness.step();
    }
    harness.get_by_label("Direct play");
}

/// A SyncPlay group has no sleep timer in its settings.
#[test]
fn a_phones_settings_sheet_has_no_sleep_timer_in_a_syncplay_group() {
    let _config = ConfigDir::new("touch-player-sleep-group");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    let state = harness.state_mut().now_playing_mut().expect("the session");
    state.mpv = false;
    state.group_item = Some("queue-item".into());
    harness.get_by_label("Settings").click();
    for _ in 0..3 {
        harness.step();
    }
    harness.get_by_role_and_label(Role::Tab, "General").click();
    for _ in 0..2 {
        harness.step();
    }
    assert!(harness.query_by_label("Increase sleep timer").is_none());
}

/// With a group joined the settings have no sleep timer even while this session is a solo one:
/// the page's `set_sleep` refuses it either way, so the row would do nothing.
#[test]
fn a_phones_settings_sheet_has_no_sleep_timer_while_a_group_is_joined() {
    let _config = ConfigDir::new("touch-player-sleep-joined");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    harness.state_mut().now_playing_mut().expect("the session").mpv = false;
    let services = harness.state_mut().services_mut().expect("the services");
    services.syncplay.group =
        Some(serde_json::from_value(serde_json::json!({"GroupId": "g", "GroupName": "Movie night"})).expect("a group"));
    harness.get_by_label("Settings").click();
    for _ in 0..3 {
        harness.step();
    }
    harness.get_by_role_and_label(Role::Tab, "General").click();
    for _ in 0..2 {
        harness.step();
    }
    assert!(harness.query_by_label("Increase sleep timer").is_none());
}

/// Chapters opens its sheet, and a chapter picked there seeks to it and closes the sheet.
#[test]
fn a_phones_chapters_sheet_seeks() {
    use crate::playback::UiCommand;

    let _config = ConfigDir::new("touch-player-chapters");
    let server = FixtureServer::start();
    let mut harness = phone_player(&server);
    harness.get_by_label("Chapters").click();
    for _ in 0..3 {
        harness.step();
    }
    harness.state_mut().commands();
    harness.get_by_label_contains("Night boat").click();
    for _ in 0..2 {
        harness.step();
    }
    let sent = harness.state_mut().commands();
    assert!(
        matches!(sent.as_slice(), [UiCommand::SeekTo(at)] if at.as_secs() == 30 * 60),
        "{sent:?}"
    );
    assert!(
        harness.query_by_label_contains("Night boat").is_none(),
        "the sheet closed"
    );
}

/// A phone's Downloads page over one download in `state`.
fn phone_downloads(server: &FixtureServer, state: crate::downloads::DownloadState) -> PageHarness {
    let mut ui = PageHarness::compact(PHONE, session(server), move |cx| {
        let item = jellyfin::models::BaseItemDto {
            id: "one".to_owned(),
            name: "Heat".to_owned(),
            kind: BaseItemKind::Movie,
            ..Default::default()
        };
        cx.services.downloads.seed(item, state);
        crate::views::open(Route::Downloads, cx)
    });
    ui.step();
    ui
}

/// A phone's Downloads row has the two round buttons its state offers, and each does what it
/// says: Play and Delete for a finished download, Pause and Cancel for one on its way, Resume and
/// Cancel for a paused one, Retry and Remove for one that failed.
#[test]
fn a_phones_download_rows_offer_what_their_state_allows() {
    use crate::downloads::DownloadState;

    let server = FixtureServer::start();
    let going = DownloadState::Downloading {
        done: 1_000,
        total: Some(4_000),
    };
    let failed = DownloadState::Failed("No room.".to_owned());
    let cases = [
        (DownloadState::Done { size: 3_100 }, "Delete", None),
        (going.clone(), "Pause", Some(DownloadState::Paused)),
        (going, "Cancel download", None),
        (DownloadState::Paused, "Resume", Some(DownloadState::Queued)),
        (DownloadState::Paused, "Cancel download", None),
        (failed.clone(), "Retry download", Some(DownloadState::Queued)),
        (failed, "Remove from downloads", None),
    ];
    // Each case in a config of its own: the downloads it seeds are saved there.
    for (index, (state, button, after)) in cases.into_iter().enumerate() {
        let _config = config_dir(&format!("touch-downloads-{index}"));
        let mut ui = phone_downloads(&server, state.clone());
        assert_eq!(
            ui.harness().query_all_by_role(Role::Button).count(),
            3,
            "{state:?}: the row and its two buttons"
        );
        ui.harness().get_by_role_and_label(Role::Button, button).click();
        ui.step();
        assert_eq!(ui.services().downloads.state("one"), after, "{button} on {state:?}");
    }

    // Play starts the finished download's item.
    let _config = config_dir("touch-downloads-play");
    let mut ui = phone_downloads(&server, DownloadState::Done { size: 3_100 });
    ui.harness().get_by_role_and_label(Role::Button, "Play").click();
    for _ in 0..10 {
        ui.step();
    }
    assert_eq!(ui.services().last_started_for_test().0.as_deref(), Some("one"));
}

/// A setting changed on a phone's section page saves to the config, as the desktop's does.
#[test]
fn a_phones_settings_section_saves_a_change() {
    let _config = config_dir("touch-settings-save");
    let server = FixtureServer::start();
    let mut ui = phone_page(
        &server,
        Route::SettingsSection(crate::views::settings::Section::Appearance),
    );
    ui.step_until("the Appearance page", |harness| {
        harness.query_by_role_and_label(Role::Switch, "Animations").is_some()
    });
    assert_eq!(Config::load().animations, None, "animations follow the default");
    ui.harness().get_by_role_and_label(Role::Switch, "Animations").click();
    ui.step();
    assert_eq!(Config::load().animations, Some(false), "the switch saved its change");
}

/// A folder pushed inside a library is not the dock's tab: the top row shows Back, and it
/// returns to the library's grid.
#[test]
fn a_pushed_folder_shows_back() {
    let _config = config_dir("touch-folder-back");
    let server = home_server();
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    tap(&mut harness, "Collections");
    step_until(&mut harness, "the Collections grid", |harness| {
        harness.query_by_label("2 items").is_some()
    });
    assert!(
        harness.query_by_label("Back").is_none(),
        "a tab's own grid shows the mascot"
    );
    {
        let ctx = harness.ctx.clone();
        let run = harness.state_mut();
        let services = run.services.as_mut().expect("the services");
        let mut nav = Vec::new();
        let mut cx = PageCx {
            ctx: &ctx,
            services,
            nav: &mut nav,
            render_state: None,
        };
        run.shell.as_mut().expect("the shell").push_for_test(
            Route::Library {
                id: "inside-collections".into(),
                name: "Inside".into(),
                collection_type: Some(CollectionType::Movies),
                newest_first: false,
            },
            &mut cx,
        );
    }
    for _ in 0..3 {
        harness.step();
    }
    assert!(
        harness.query_by_label("Back").is_some(),
        "a folder over the tab has Back, not the mascot"
    );
}

/// A phone's page runs edge to edge under the dock (no strip left when it slides away), and its
/// content keeps room at the end so the last row clears the dock.
#[test]
fn a_phones_page_runs_edge_to_edge_under_the_dock() {
    let _config = config_dir("touch-page-under-dock");
    let server = home_server();
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "Home", |harness| {
        harness.query_by_label("Continue Watching").is_some()
    });
    let window = harness.ctx.content_rect();
    let page = harness
        .state()
        .shell
        .as_ref()
        .and_then(Shell::page_rect)
        .expect("the page's rect");
    // The harness's own 8-point margin is the only room between the page and the window.
    let expected_bottom = window.bottom() - 8.;
    assert!(
        (page.bottom() - expected_bottom).abs() < 1.,
        "the page stops at {} above the window's {expected_bottom}: {page:?}",
        expected_bottom - page.bottom(),
    );
    // To the end of Home, then the last row is well clear of where the dock sits, because the
    // page keeps the dock's room at its end.
    harness.hover_at(window.center());
    for _ in 0..90 {
        harness.input_mut().events.push(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -300.),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    let last_row = harness
        .query_all_by_role(Role::Button)
        .filter(|node| node.rect().center().y > 56.)
        .map(|node| node.rect().bottom())
        .fold(f32::NEG_INFINITY, f32::max);
    let dock_top = window.bottom() - 8. - crate::layout::PHONE_DOCK_ROOM;
    assert!(
        last_row <= dock_top,
        "the page's last row ends at {last_row}, under the dock at {dock_top}"
    );
}

/// The bar's library tabs are asked for again (backing off) when the request fails, so the dock
/// fills in once the server answers.
#[test]
fn the_dock_retries_the_views_it_could_not_read() {
    let _config = config_dir("touch-dock-retry");
    // Home's other requests answer; the views fail until the test lets them through.
    let server = FixtureServer::start();
    server.status("GET", "/UserViews", 503);
    server.json("GET", "/UserItems/Resume", "resume");
    server.json("GET", "/Shows/NextUp", "next_up");
    server.json("GET", "/Items/Latest", "latest");
    server.json("GET", "/Items", "items_movies");
    server.json("GET", "/Items/Filters", "item_filters");
    let mut harness = phone_shell(&server);
    step_until(&mut harness, "the dock", |harness| {
        harness.query_by_role_and_label(Role::Tab, "Home").is_some()
    });
    assert!(
        harness.query_by_role_and_label(Role::Tab, "Collections").is_none(),
        "the failed views leave Home and Favorites only"
    );
    server.json_value_now(
        "GET",
        "/UserViews",
        &crate::ui_tests::fixture_json::<serde_json::Value>("user_views"),
    );
    step_until(&mut harness, "the dock's library", |harness| {
        harness.query_by_role_and_label(Role::Tab, "Collections").is_some()
    });
    assert!(
        server.requests("GET", "/UserViews") >= 2,
        "the views were asked for again"
    );
}

/// More's sheet takes the keyboard: its first row has the focus, arrows walk the rows and Enter
/// picks one, as the menu it replaced did. Escape closes it.
#[test]
fn a_phones_more_sheet_takes_the_keyboard() {
    let _config = ConfigDir::new("touch-item-sheet-keys");
    let server = resumable_movie_server();
    server.status("POST", "/UserPlayedItems/d265861eae31cee1d44b13adac305eac", 204);
    let mut ui = movie_page(&server);
    ui.step_until("the page's Resume", |harness| {
        harness.query_by_label("Resume").is_some()
    });
    ui.harness().get_by_role_and_label(Role::Button, "More").click();
    ui.step_until("the sheet", |harness| harness.query_by_label("Mark watched").is_some());
    // A tap opens it with nothing focused, so no ring shows; the first Down lands on *From
    // start*, two more reach *Mark watched*.
    for _ in 0..6 {
        ui.step();
    }
    assert!(ui.harness().ctx.memory(|memory| memory.focused()).is_none());
    ui.press(egui::Key::ArrowDown);
    ui.press(egui::Key::ArrowDown);
    ui.press(egui::Key::ArrowDown);
    ui.press(egui::Key::Enter);
    ui.step_until("the mark on the server", |_| {
        server.requests("POST", "/UserPlayedItems/d265861eae31cee1d44b13adac305eac") == 1
    });
    ui.step_until("the sheet closed", |harness| {
        harness.query_by_label("Mark watched").is_none()
    });

    ui.harness().get_by_role_and_label(Role::Button, "More").click();
    ui.step_until("the sheet again", |harness| {
        harness.query_by_label("From start").is_some()
    });
    for _ in 0..3 {
        ui.step();
    }
    ui.press(egui::Key::Escape);
    ui.step_until("the sheet closed by Escape", |harness| {
        harness.query_by_label("From start").is_none()
    });
}

/// The Download row fetches the version the page shows: its request names that media source.
#[test]
fn a_phones_download_takes_the_version_it_shows() {
    let _config = ConfigDir::new("touch-item-download-version");
    let server = FixtureServer::start();
    let movie: serde_json::Value = crate::ui_tests::fixture_json("item_movie");
    server.json_value("GET", "/Items/d265861eae31cee1d44b13adac305eac", &movie);
    server.json_value(
        "POST",
        "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo",
        &serde_json::json!({ "MediaSources": [movie["MediaSources"][0].clone()] }),
    );
    let mut ui = movie_page(&server);
    ui.step_until("the page", |harness| harness.query_by_label("More").is_some());
    ui.harness().get_by_role_and_label(Role::Button, "More").click();
    ui.step_until("the versions", |harness| harness.query_by_label("4K HEVC").is_some());
    ui.harness().get_by_label("4K HEVC").click();
    ui.step_until("the sheet closed", |harness| {
        harness.query_by_label("4K HEVC").is_none()
    });
    ui.harness().get_by_role_and_label(Role::Button, "More").click();
    ui.step_until("the sheet again", |harness| {
        harness.query_by_label("Download").is_some()
    });
    ui.harness().get_by_label("Download").click();
    ui.step_until("the download's negotiation", |_| {
        server.requests("POST", "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo") == 1
    });
    let bodies = server.bodies("POST", "/Items/d265861eae31cee1d44b13adac305eac/PlaybackInfo");
    assert!(
        bodies
            .iter()
            .any(|body| body["MediaSourceId"] == serde_json::json!("206bafb9b9f224c11c729f57b93f7f08")),
        "the version the page shows is the one downloaded: {bodies:?}"
    );
}

/// A person's works open the same card menu the other shelves do: a long press offers the item's
/// actions instead of opening it.
#[test]
fn a_phones_persons_works_open_their_menu() {
    let _config = ConfigDir::new("touch-person-works-menu");
    let server = FixtureServer::start();
    server.json_value(
        "GET",
        "/Items/390da78b6dc3e04b14278f448a6be5ac",
        &serde_json::json!({
            "Id": "390da78b6dc3e04b14278f448a6be5ac",
            "Name": "Robert De Niro",
            "Type": "Person",
            "Overview": "One of the greatest actors of all time.",
        }),
    );
    server.json_value(
        "GET",
        "/Items",
        &crate::ui_tests::fixture_json::<serde_json::Value>("items_movies"),
    );
    let mut ui = phone_page(
        &server,
        Route::Person {
            id: "390da78b6dc3e04b14278f448a6be5ac".into(),
            name: "Robert De Niro".into(),
            from: None,
        },
    );
    ui.step_until("the works", |harness| {
        harness
            .query_by_role_and_label(Role::Button, "Test Movie (2024)")
            .is_some()
    });
    let at = ui
        .harness()
        .get_by_role_and_label(Role::Button, "Test Movie (2024)")
        .rect()
        .center();
    press(ui.harness_mut(), at, true);
    ui.step_until("the card's menu", |harness| harness.query_by_label("Watched").is_some());
    assert!(
        ui.harness().query_by_label_contains("Add to playlist").is_some(),
        "the works carry the shelves' actions, not just their cards"
    );
    press(ui.harness_mut(), at, false);
    ui.step();
    assert!(ui.state().nav.is_empty(), "the long press didn't open the card");
}
