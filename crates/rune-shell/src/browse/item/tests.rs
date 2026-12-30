//! Tests for the item page: what its buttons offer, what its marks and playlist edits do, and
//! how it walks a server.

use jellyfin::models::BaseItemDto;
use serde_json::{Value, json};
use tabbyfin_core::browse::Section;
use tabbyfin_core::item_menu::Mark;
use tabbyfin_engine::item_actions::RefusedMarks;
use tabbyfin_engine::item_menu::PlaylistEdit;

use super::data::{hero_actions, item_actions, more_actions};
use super::*;
use tabbyfin_engine::item_page::{PagedChildren, own_episodes};

fn movie(resume: bool, local_trailers: u32) -> BaseItemDto {
    serde_json::from_value(json!({
        "Id": "movie",
        "Name": "Movie",
        "Type": "Movie",
        "LocalTrailerCount": local_trailers,
        "UserData": {
            "Played": false,
            "PlaybackPositionTicks": if resume { 10_000_000 } else { 0 },
            "IsFavorite": false,
        },
    }))
    .expect("movie")
}

/// A collection, for the hero's row: Play all and Shuffle, with nothing to play itself.
fn collection() -> BaseItemDto {
    serde_json::from_value(json!({
        "Id": "collection",
        "Name": "Collection",
        "Type": "BoxSet",
        "UserData": { "Played": false, "PlaybackPositionTicks": 0, "IsFavorite": false },
    }))
    .expect("collection")
}

/// A show with a next episode to resume, so its hero has a Resume with From start behind it.
fn show() -> (BaseItemDto, BaseItemDto) {
    let series = serde_json::from_value(json!({
        "Id": "series",
        "Name": "Show",
        "Type": "Series",
        "UserData": { "Played": false, "PlaybackPositionTicks": 0, "IsFavorite": false },
    }))
    .expect("series");
    let episode = serde_json::from_value(json!({
        "Id": "episode",
        "Name": "Episode",
        "Type": "Episode",
        "SeriesId": "series",
        "UserData": { "Played": false, "PlaybackPositionTicks": 10_000_000, "IsFavorite": false },
    }))
    .expect("episode");
    (series, episode)
}

#[test]
fn the_heros_row_keeps_what_its_more_menu_takes() {
    let collection = collection();
    let row = hero_actions(&collection, None, false);
    assert_eq!(
        row,
        [ItemAction::PlayAll, ItemAction::Shuffle, ItemAction::More],
        "a list's Watched and Favorite go to More"
    );
    let more = more_actions(&collection, false, true);
    assert_eq!(more, [ItemAction::TogglePlayed, ItemAction::ToggleFavorite]);

    let (series, episode) = show();
    let row = hero_actions(&series, Some(&episode), false);
    assert_eq!(
        row,
        [
            ItemAction::Resume(Ticks(10_000_000)),
            ItemAction::PlayFromStart,
            ItemAction::TogglePlayed,
            ItemAction::ToggleFavorite,
            ItemAction::Download,
            ItemAction::More,
        ],
        "a show's row is a film's"
    );
    assert_eq!(more_actions(&series, false, true), [ItemAction::AddToPlaylist]);
    assert_eq!(row, item_actions(&series, Some(&episode), false));
}

#[test]
fn the_actions_follow_the_item_state() {
    let fresh = item_actions(&movie(false, 0), None, false);
    assert_eq!(
        fresh,
        [
            ItemAction::Play,
            ItemAction::TogglePlayed,
            ItemAction::ToggleFavorite,
            ItemAction::More,
        ]
    );
    let partway = item_actions(&movie(true, 1), None, false);
    assert_eq!(
        partway,
        [
            ItemAction::Resume(Ticks(10_000_000)),
            ItemAction::PlayFromStart,
            ItemAction::Trailer,
            ItemAction::TogglePlayed,
            ItemAction::ToggleFavorite,
            ItemAction::More,
        ]
    );
}

fn loaded_page(played: bool, favorite: bool, marks_seen: u64) -> ItemPage {
    let item = serde_json::from_value(json!({
        "Id": "movie",
        "Name": "Movie",
        "Type": "Movie",
        "UserData": {
            "Played": played,
            "PlaybackPositionTicks": 0,
            "IsFavorite": favorite,
        },
    }))
    .expect("movie");
    ItemPage::loaded_for_test(
        "movie",
        ItemData {
            item,
            ..Default::default()
        },
        marks_seen,
    )
}

fn shown(page: &ItemPage) -> (bool, bool) {
    let Load::Loaded(data) = &page.data else {
        panic!("the page should be loaded");
    };
    (is_played(&data.item), is_favorite(&data.item))
}

#[test]
fn a_page_takes_back_every_refusal_it_missed_once() {
    let mut refused = RefusedMarks::default();
    refused.push("movie".into(), Mark::Played(true));
    refused.push("elsewhere".into(), Mark::Favorite(true));
    refused.push("movie".into(), Mark::Favorite(true));

    // It showed both ahead of the server; the refusals came while it was off screen.
    let mut page = loaded_page(true, true, 0);
    page.take_back_refused_marks(&refused);
    assert_eq!(shown(&page), (false, false));

    // Its sequence caught up: the same log doesn't take a later mark back.
    page.show_mark("movie", Mark::Played(true), false);
    page.show_mark("movie", Mark::Favorite(true), false);
    page.take_back_refused_marks(&refused);
    assert_eq!(shown(&page), (true, true));

    // A page made after the refusals starts at the log's sequence and takes nothing back.
    let mut fresh = loaded_page(true, true, refused.sequence());
    fresh.take_back_refused_marks(&refused);
    assert_eq!(shown(&fresh), (true, true));
}

fn page_with_children(kind: &str, children: Vec<BaseItemDto>) -> ItemPage {
    let item = serde_json::from_value(json!({
        "Id": "item",
        "Name": "Item",
        "Type": kind,
    }))
    .expect("item");
    let paged = matches!(kind, "Playlist" | "BoxSet").then(|| PagedChildren {
        total: children.len(),
        slots: children.iter().cloned().map(Some).collect(),
    });
    let children = if paged.is_some() { Vec::new() } else { children };
    ItemPage::loaded_for_test(
        "item",
        ItemData {
            item,
            children,
            children_paged: paged,
            ..Default::default()
        },
        0,
    )
}

fn entry(id: &str) -> BaseItemDto {
    serde_json::from_value(json!({
        "Id": id,
        "Name": id.to_uppercase(),
        "Type": "Movie",
        "PlaylistItemId": id,
    }))
    .expect("entry")
}

fn data(page: &ItemPage) -> &ItemData {
    match &page.data {
        Load::Loaded(data) => data,
        _ => panic!("the page should be loaded"),
    }
}

fn order(page: &ItemPage) -> Vec<&str> {
    data(page)
        .loaded_children()
        .into_iter()
        .map(|entry| entry.id.as_str())
        .collect()
}

#[test]
fn a_seasons_episodes_leave_out_specials_airing_within_it() {
    let episode = |id: &str, season: Option<&str>| -> BaseItemDto {
        serde_json::from_value(json!({
            "Id": id, "Name": id, "Type": "Episode", "SeasonId": season,
        }))
        .expect("episode")
    };
    let listed = vec![
        episode("e1", Some("s1")),
        episode("special", Some("s0")),
        episode("e2", Some("s1")),
        episode("unknown", None),
    ];
    let ids: Vec<_> = own_episodes(listed, "s1").into_iter().map(|e| e.id).collect();
    assert_eq!(ids, ["e1", "e2", "unknown"]);
}

#[test]
fn a_show_lays_its_seasons_out_as_one_shelf_or_line() {
    let series = page_with_children("Series", vec![entry("s1"), entry("s2"), entry("s3"), entry("s4")]);
    assert_eq!(series.children_section(data(&series)), Section::row(4));
    let playlist = page_with_children("Playlist", vec![entry("a")]);
    assert_eq!(playlist.children_section(data(&playlist)), Section::grid(1, 1));
    let movie = page_with_children("Movie", Vec::new());
    assert_eq!(movie.children_section(data(&movie)), Section::row(0));
}

#[test]
fn a_playlist_entry_follows_its_move_and_stops_at_the_ends() {
    let mut page = page_with_children("Playlist", vec![entry("a"), entry("b"), entry("c")]);
    let children = Slots::of(false).children;
    assert_eq!(
        page.move_entry(0, EntryAction::Down, None).map(|(edit, _)| edit),
        Some(PlaylistEdit::Move {
            entry_id: "a".into(),
            to: 1,
        })
    );
    assert_eq!(order(&page), ["b", "a", "c"]);
    assert_eq!(page.move_entry(0, EntryAction::Up, None), None);
    assert_eq!(page.move_entry(2, EntryAction::Down, None), None);
    assert_eq!(order(&page), ["b", "a", "c"]);

    // A highlighted entry's selection follows it.
    let selected = Position {
        section: children,
        index: 1,
    };
    let edit = page.move_entry(1, EntryAction::Down, Some(selected));
    assert_eq!(
        edit,
        Some((
            PlaylistEdit::Move {
                entry_id: "a".into(),
                to: 2,
            },
            Some(Position {
                section: children,
                index: 2,
            }),
        ))
    );
    assert_eq!(order(&page), ["b", "c", "a"]);

    let edit = page.move_entry(
        2,
        EntryAction::Remove,
        Some(Position {
            section: children,
            index: 2,
        }),
    );
    assert_eq!(
        edit,
        Some((
            PlaylistEdit::Remove { entry_id: "a".into() },
            Some(Position {
                section: children,
                index: 1,
            }),
        ))
    );
    assert_eq!(order(&page), ["b", "c"]);
}

#[test]
fn a_paged_list_counts_unloaded_slots_as_children() {
    let result: jellyfin::models::QueryResult<BaseItemDto> = serde_json::from_value(json!({
        "Items": [{ "Id": "a", "Name": "A", "Type": "Movie" }],
        "TotalRecordCount": 150,
    }))
    .expect("a page");
    let paged = PagedChildren::first_page(result);
    assert_eq!(paged.total, 150);
    assert_eq!(paged.slots.len(), 150);
    assert!(paged.missing_after(0));
    let item = serde_json::from_value(json!({
        "Id": "item", "Name": "Item", "Type": "BoxSet",
    }))
    .expect("item");
    let data = ItemData {
        item,
        children_paged: Some(paged),
        ..Default::default()
    };
    assert_eq!(data.children_total(), 150);
    assert_eq!(data.child_at(0).map(|child| child.id.as_str()), Some("a"));
    assert!(data.child_at(1).is_none(), "the second page is a placeholder");
    assert_eq!(data.loaded_children().len(), 1);
}

#[test]
fn a_playlist_edit_skips_an_unloaded_entry() {
    let mut page = page_with_children("Playlist", vec![entry("a")]);
    if let Load::Loaded(data) = &mut page.data {
        let paged = data.children_paged.as_mut().expect("a paged playlist");
        paged.total = 2;
        paged.slots.push(None);
    }
    assert_eq!(page.move_entry(1, EntryAction::Down, None), None);
    assert_eq!(page.move_entry(1, EntryAction::Remove, None), None);
    assert_eq!(order(&page), ["a"]);
}

#[test]
fn a_mark_updates_a_loaded_paged_child() {
    let mut page = page_with_children("BoxSet", vec![entry("a")]);
    page.show_mark("a", Mark::Played(true), false);
    assert!(is_played(data(&page).child_at(0).expect("the loaded child")));
}
// --- The page over a fixture server, driven through Rune's headless runtime. ---

mod server {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    use serde_json::{Value, json};
    use wiremock::{Request, ResponseTemplate};

    /// What the fixture server knows and does for the item-page tests.
    pub(super) struct Serv {
        pub broken: AtomicBool,
        pub fail_marks: AtomicBool,
        pub mark_delay_ms: AtomicU64,
        pub fail_edits: AtomicBool,
        pub items: std::sync::Mutex<std::collections::HashMap<String, Value>>,
        pub collections: std::sync::Mutex<std::collections::HashMap<String, Vec<Value>>>,
        pub playlists: std::sync::Mutex<std::collections::HashMap<String, Vec<Value>>>,
        pub trailers: std::sync::Mutex<std::collections::HashMap<String, Vec<Value>>>,
        pub similar: std::sync::Mutex<std::collections::HashMap<String, Vec<Value>>>,
    }

    impl Default for Serv {
        fn default() -> Self {
            Self {
                broken: AtomicBool::new(false),
                fail_marks: AtomicBool::new(false),
                mark_delay_ms: AtomicU64::new(0),
                fail_edits: AtomicBool::new(false),
                items: Default::default(),
                collections: Default::default(),
                playlists: Default::default(),
                trailers: Default::default(),
                similar: Default::default(),
            }
        }
    }

    fn fixture(text: &str) -> Value {
        serde_json::from_str(text).expect("the fixture is JSON")
    }

    fn query(request: &Request, name: &str) -> Option<String> {
        request
            .url
            .query_pairs()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.into_owned())
    }

    fn page(items: &[Value], request: &Request, total: usize) -> Value {
        let start: usize = query(request, "startIndex").map_or(0, |start| start.parse().expect("a number"));
        let limit: usize =
            query(request, "limit").map_or(total.max(items.len()), |limit| limit.parse().expect("a number"));
        let end = (start + limit).min(items.len());
        let slice: Vec<Value> = items.get(start.min(items.len())..end).unwrap_or(&[]).to_vec();
        json!({ "Items": slice, "TotalRecordCount": total, "StartIndex": start })
    }

    pub(super) fn answer(serv: &Serv, request: &Request) -> ResponseTemplate {
        if serv.broken.load(Ordering::Relaxed) {
            return ResponseTemplate::new(500);
        }
        let path = request.url.path();
        let method = request.method.as_str();
        let empty = || ResponseTemplate::new(200).set_body_json(json!({ "Items": [], "TotalRecordCount": 0 }));
        if method == "POST" || method == "DELETE" {
            if path.starts_with("/UserPlayedItems/") || path.starts_with("/UserFavoriteItems/") {
                if serv.fail_marks.load(Ordering::Relaxed) {
                    let mut response = ResponseTemplate::new(500);
                    let delay = serv.mark_delay_ms.load(Ordering::Relaxed);
                    if delay > 0 {
                        response = response.set_delay(std::time::Duration::from_millis(delay));
                    }
                    return response;
                }
                return ResponseTemplate::new(204);
            }
            if path.contains("/Playlists/") {
                if serv.fail_edits.load(Ordering::Relaxed) {
                    return ResponseTemplate::new(403);
                }
                if method == "POST" && path.contains("/Move/") {
                    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
                    if parts.len() >= 6 && parts[0] == "Playlists" && parts[2] == "Items" && parts[4] == "Move" {
                        let (id, entry, to) = (parts[1], parts[3], parts[5].parse::<usize>().unwrap_or(0));
                        let mut map = serv.playlists.lock().unwrap_or_else(|err| err.into_inner());
                        if let Some(items) = map.get_mut(id)
                            && let Some(at) = items
                                .iter()
                                .position(|item| item.get("PlaylistItemId").and_then(Value::as_str) == Some(entry))
                        {
                            let moved = items.remove(at);
                            items.insert(to.min(items.len()), moved);
                        }
                    }
                } else if method == "DELETE" && path.ends_with("/Items") {
                    let id = path.trim_start_matches("/Playlists/").trim_end_matches("/Items");
                    if let Some(ids) = query(request, "entryIds") {
                        let mut map = serv.playlists.lock().unwrap_or_else(|err| err.into_inner());
                        if let Some(items) = map.get_mut(id) {
                            items.retain(|item| {
                                let item_id = item.get("PlaylistItemId").and_then(Value::as_str).unwrap_or_default();
                                !ids.split(',').any(|entry| entry == item_id)
                            });
                        }
                    }
                }
                return ResponseTemplate::new(204);
            }
            if path.ends_with("/PlaybackInfo") {
                return ResponseTemplate::new(200).set_body_json(json!({ "MediaSources": [] }));
            }
        }
        if path == "/UserViews" || path == "/UserItems/Resume" || path == "/Shows/NextUp" {
            return empty();
        }
        if path.ends_with("/Similar") {
            let id = path.trim_start_matches("/Items/").trim_end_matches("/Similar");
            let map = serv.similar.lock().unwrap_or_else(|err| err.into_inner());
            let items = map.get(id).cloned().unwrap_or_default();
            return ResponseTemplate::new(200)
                .set_body_json(json!({ "Items": items, "TotalRecordCount": items.len() }));
        }
        if path.ends_with("/LocalTrailers") {
            let id = path.trim_start_matches("/Items/").trim_end_matches("/LocalTrailers");
            let map = serv.trailers.lock().unwrap_or_else(|err| err.into_inner());
            let items = map.get(id).cloned().unwrap_or_default();
            return ResponseTemplate::new(200).set_body_json(items);
        }
        if path.ends_with("/SpecialFeatures") {
            return ResponseTemplate::new(200).set_body_json(Vec::<Value>::new());
        }
        if path.ends_with("/Seasons") {
            let series = path.trim_start_matches("/Shows/").trim_end_matches("/Seasons");
            let body = if series == "129db440ee6554a42e5d8f1350516bab" {
                fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/seasons.json"))
            } else {
                json!({ "Items": [], "TotalRecordCount": 0 })
            };
            return ResponseTemplate::new(200).set_body_json(body);
        }
        if path.ends_with("/Episodes") {
            let series = path.trim_start_matches("/Shows/").trim_end_matches("/Episodes");
            let body = if series == "129db440ee6554a42e5d8f1350516bab" {
                fixture(include_str!("../../../../jellyfin/tests/fixtures/12.2/episodes.json"))
            } else {
                json!({ "Items": [], "TotalRecordCount": 0 })
            };
            return ResponseTemplate::new(200).set_body_json(body);
        }
        if path.starts_with("/Playlists/") && path.ends_with("/Items") {
            let id = path.trim_start_matches("/Playlists/").trim_end_matches("/Items");
            let map = serv.playlists.lock().unwrap_or_else(|err| err.into_inner());
            let items = map.get(id).cloned().unwrap_or_default();
            return ResponseTemplate::new(200).set_body_json(page(&items, request, items.len()));
        }
        if path == "/Items" {
            let parent = query(request, "parentId");
            if let Some(parent) = parent {
                let map = serv.collections.lock().unwrap_or_else(|err| err.into_inner());
                if let Some(items) = map.get(&parent) {
                    return ResponseTemplate::new(200).set_body_json(page(items, request, items.len()));
                }
            }
            return empty();
        }
        if path.starts_with("/Items/") && !path.contains("/Images/") {
            let id = path.trim_start_matches("/Items/");
            let map = serv.items.lock().unwrap_or_else(|err| err.into_inner());
            if let Some(item) = map.get(id) {
                return ResponseTemplate::new(200).set_body_json(item.clone());
            }
            if id == "d265861eae31cee1d44b13adac305eac" {
                return ResponseTemplate::new(200).set_body_json(fixture(include_str!(
                    "../../../../jellyfin/tests/fixtures/12.2/item_movie.json"
                )));
            }
            if id == "129db440ee6554a42e5d8f1350516bab" {
                return ResponseTemplate::new(200).set_body_json(fixture(include_str!(
                    "../../../../jellyfin/tests/fixtures/12.2/item_series.json"
                )));
            }
        }
        ResponseTemplate::new(404)
    }

    pub(super) fn film(id: &str, name: &str, extra: Value) -> Value {
        let mut item = json!({
            "Id": id,
            "Name": name,
            "Type": "Movie",
            "CanDownload": true,
            "UserData": { "Played": false, "PlaybackPositionTicks": 0, "IsFavorite": false },
        });
        if let (Some(base), Some(extra)) = (item.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                base.insert(key.clone(), value.clone());
            }
        }
        item
    }
}

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::MutexGuard;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use rune::{Env, Key, KeyEvent};
use tabbyfin_core::config::Config;
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::session::Session;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer};

use crate::credentials::{FileOnlyStore, KeyringFileStore};
use crate::screens::{State, spec};

type Runtime = rune::Runtime<State>;

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("the fixture is JSON")
}

struct App {
    rt: Runtime,
    server: MockServer,
    serv: Arc<server::Serv>,
    dir: PathBuf,
    _serial: MutexGuard<'static, ()>,
}

impl Drop for App {
    fn drop(&mut self) {
        Config::flush_stores();
        // SAFETY: the guard is still held, see `app`.
        unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn app(name: &str) -> App {
    let server = MockServer::start().await;
    let serv = Arc::new(server::Serv::default());
    let shared = serv.clone();
    Mock::given(any())
        .respond_with(move |request: &wiremock::Request| server::answer(&shared, request))
        .mount(&server)
        .await;
    let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
    let dir = std::env::temp_dir().join(format!("tabbyfin-rune-item-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary config directory");
    // SAFETY: every test that touches the config holds the crate-wide guard while it's set.
    unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
    let store = KeyringFileStore::with_platform(Arc::new(FileOnlyStore), dir.clone());
    let state = State::new(Config::default(), Credentials::new(Arc::new(store)));
    let mut rt = spec()
        .with_state(state)
        .headless_runtime((1280., 860.), Env::new(true, 1.));
    rt.step_headless(0.);
    let auth = fixture(include_str!(
        "../../../../jellyfin/tests/fixtures/12.2/authenticate.json"
    ));
    let info = fixture(include_str!(
        "../../../../jellyfin/tests/fixtures/12.2/public_info.json"
    ));
    rt.state.signed_in(Session {
        client: jellyfin::Client::new(&server.uri(), tabbyfin_engine::session::client_info("test-device"))
            .expect("the fixture address")
            .with_token("token"),
        user: serde_json::from_value(auth["User"].clone()).expect("the fixture user"),
        server: serde_json::from_value(info).expect("the fixture server"),
    });
    App {
        rt,
        server,
        serv,
        dir,
        _serial: serial,
    }
}

impl App {
    fn open(&mut self, id: &str) {
        let id = id.to_owned();
        self.rt.update(move |state: &mut State, tx: &mut rune::Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.open_id(id.clone(), tx);
            }
        });
    }

    fn wait(&mut self, what: &str, done: impl Fn(&Runtime) -> bool) {
        let started = Instant::now();
        while !done(&self.rt) {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "timed out waiting for {what}"
            );
            self.rt.step_headless(0.016);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn wait_for(&mut self, key: &str) {
        self.wait(key, |rt| rt.find(key).is_some());
    }

    fn wait_gone(&mut self, key: &str) {
        self.wait(key, |rt| rt.find(key).is_none());
    }

    fn settle(&mut self) {
        for _ in 0..90 {
            self.rt.step_headless(1. / 60.);
        }
    }

    fn press(&mut self, key: &str) {
        self.settle();
        let (x, y) = self.rt.find(key).unwrap_or_else(|| panic!("the {key} element"));
        self.rt.pointer_move(x, y);
        self.rt.step_headless(1. / 60.);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.rt.step_headless(1. / 60.);
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent::from(key));
        self.settle();
    }

    fn key_event(&mut self, event: KeyEvent) {
        self.rt.key(event);
        self.settle();
    }

    fn focused(&self) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    }

    fn text(&self, key: &str) -> Option<String> {
        self.rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.text)
    }

    async fn requests(&self) -> Vec<wiremock::Request> {
        self.server.received_requests().await.expect("recorded requests")
    }

    fn page(&self) -> &ItemPage {
        self.rt.state.page::<ItemPage>().expect("the item page")
    }

    fn focus(&mut self, key: &str) {
        let key = key.to_owned();
        self.rt
            .update(move |_: &mut State, tx: &mut rune::Tx| tx.focus(key.clone(), true));
        self.settle();
    }
}

#[tokio::test]
async fn a_movie_loads_its_actions_versions_media_info_and_plays_the_chosen_version() {
    let mut app = app("movie").await;
    app.serv.items.lock().unwrap().insert(
        "movie".into(),
        server::film(
            "movie",
            "The Film",
            json!({
                "RunTimeTicks": 600_000_000i64,
                "LocalTrailerCount": 1,
                "Chapters": [
                    { "Name": "Intro", "StartPositionTicks": 0, "ImageTag": "tag" },
                    { "Name": "Middle", "StartPositionTicks": 100_000_000 },
                    { "Name": "End", "StartPositionTicks": 400_000_000 }
                ],
                "People": [{ "Id": "p1", "Name": "Ana Silva", "Role": "Hero", "Type": "Actor" }],
                "MediaSources": [
                    { "Id": "one", "Name": "1080p", "RunTimeTicks": 600_000_000i64 },
                    { "Id": "two", "Name": "4K", "RunTimeTicks": 600_000_000i64 }
                ],
                "UserData": {
                    "Played": false,
                    "PlaybackPositionTicks": 10_000_000i64,
                    "IsFavorite": false
                }
            }),
        ),
    );
    app.serv.trailers.lock().unwrap().insert(
        "movie".into(),
        vec![json!({ "Id": "trailer", "Name": "Trailer", "Type": "Trailer" })],
    );
    app.serv.similar.lock().unwrap().insert(
        "movie".into(),
        vec![json!({ "Id": "like", "Name": "Another Film", "Type": "Movie" })],
    );
    app.open("movie");
    app.wait_for("hero-name");
    app.wait_for("version-row");
    assert!(app.rt.find("at-0-0").is_some(), "Resume");
    assert!(app.rt.find("at-0-1").is_some(), "Play from start");
    assert!(app.rt.find("at-0-2").is_some(), "Trailer");
    assert!(app.rt.find("at-0-3").is_some(), "Watched");
    assert!(app.rt.find("at-0-4").is_some(), "Favorite");
    assert!(app.rt.find("at-0-5").is_some(), "Download");
    assert!(app.rt.find("at-0-6").is_some(), "More");
    assert!(app.rt.find("shelf-chapters").is_some());
    assert!(app.rt.find("shelf-cast").is_some());
    assert!(app.rt.find("shelf-similar").is_some());
    assert!(app.rt.find("shelf-extras").is_some());
    assert!(app.rt.find("at-4-0").is_some(), "a chapter");
    assert!(app.rt.find("at-5-0").is_some(), "a person");
    assert!(app.rt.find("at-6-0").is_some(), "a similar film");
    assert!(app.rt.find("at-7-0").is_some(), "an extra");

    // The More menu brings up Media info, and Close closes it.
    app.press("at-0-6");
    app.wait_for("item-media-info");
    app.press("item-media-info");
    app.wait_for("media-info-close");
    assert_eq!(app.text("dialog-title").as_deref(), Some("Media info"));
    app.press("media-info-close");
    app.wait_gone("media-info-close");

    // The version picker steps with Left and Right, cycles with Enter, and its menu picks one.
    app.focus("at-1-0");
    assert_eq!(app.focused().as_deref(), Some("at-1-0"));
    app.key(Key::Right);
    app.settle();
    assert_eq!(app.page().version, 1);
    app.key(Key::Enter);
    app.settle();
    assert_eq!(app.page().version, 0, "Enter cycles the version");
    app.press("at-1-0");
    app.wait_for("version-1");
    assert!(app.rt.find("version-0").is_some());
    app.press("version-1");
    app.wait_gone("version-1");
    app.settle();
    assert_eq!(app.page().version, 1);

    // Resume sends the chosen version and the resume point to playback.
    app.press("at-0-0");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let requests = app.requests().await;
        if let Some(request) = requests
            .iter()
            .find(|request| request.url.path() == "/Items/movie/PlaybackInfo")
        {
            let body: Value = serde_json::from_slice(&request.body).expect("a JSON body");
            assert_eq!(body.get("MediaSourceId").and_then(Value::as_str), Some("two"));
            assert_eq!(body.get("StartTimeTicks").and_then(Value::as_i64), Some(10_000_000));
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for PlaybackInfo");
        app.rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[tokio::test]
async fn a_playlist_plays_all_and_toggles_an_entry_without_opening_it() {
    let mut app = app("playlist-actions").await;
    app.serv.items.lock().unwrap().insert(
        "playlist".into(),
        json!({
            "Id": "playlist",
            "Name": "My List",
            "Type": "Playlist",
            "CanDelete": true,
            "UserData": { "Played": false, "PlaybackPositionTicks": 0, "IsFavorite": false }
        }),
    );
    app.serv.playlists.lock().unwrap().insert(
        "playlist".into(),
        ["a", "b"]
            .into_iter()
            .map(|id| {
                json!({
                    "Id": id,
                    "Name": id.to_uppercase(),
                    "Type": "Movie",
                    "PlaylistItemId": id,
                })
            })
            .collect(),
    );
    app.open("playlist");
    app.wait_for("hero-name");
    app.wait_for("at-2-0");

    // Watched on an entry toggles it without opening its page.
    app.press("playlist-watched-0");
    app.settle();
    assert_eq!(app.page().id, "playlist");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let requests = app.requests().await;
        if requests
            .iter()
            .any(|request| request.url.path() == "/UserPlayedItems/a")
        {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for the mark");
        app.rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(5));
    }

    // Play all starts the first entry; Shuffle starts one of them.
    app.wait("the refresh after the mark", |rt| rt.state.settled());
    app.press("at-0-0");
    app.wait("Play all", |rt| rt.state.settled());
    let deadline = Instant::now() + Duration::from_secs(5);
    let before = loop {
        let requests = app.requests().await;
        let all: Vec<&wiremock::Request> = requests
            .iter()
            .filter(|request| {
                request.method.as_str() == "POST"
                    && request.url.path().starts_with("/Items/")
                    && request.url.path().ends_with("/PlaybackInfo")
            })
            .collect();
        if all.iter().any(|request| request.url.path() == "/Items/a/PlaybackInfo") {
            break all.len();
        }
        assert!(Instant::now() < deadline, "timed out waiting for Play all");
        app.rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(5));
    };
    app.press("at-0-1");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let requests = app.requests().await;
        let all = requests
            .iter()
            .filter(|request| {
                request.method.as_str() == "POST"
                    && request.url.path().starts_with("/Items/")
                    && request.url.path().ends_with("/PlaybackInfo")
            })
            .count();
        if all > before {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for Shuffle");
        app.rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[tokio::test]
async fn an_episodes_play_disc_plays_it_without_opening_its_page() {
    let mut app = app("show-play").await;
    app.open("129db440ee6554a42e5d8f1350516bab");
    app.wait_for("shelf-seasons");
    app.wait_for("at-1-2");
    let next = match &app.page().data {
        Load::Loaded(data) => data.up_next.as_ref().expect("a next episode").id.clone(),
        _ => panic!("loaded"),
    };
    app.press(&format!("episode-play-{next}"));
    assert_eq!(app.page().id, "129db440ee6554a42e5d8f1350516bab");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let requests = app.requests().await;
        if requests
            .iter()
            .any(|request| request.url.path() == format!("/Items/{next}/PlaybackInfo"))
        {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for the episode");
        app.rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[tokio::test]
async fn a_failed_item_says_why_and_retries() {
    let mut app = app("retry").await;
    app.serv.broken.store(true, Ordering::Relaxed);
    app.open("movie");
    app.wait_for("page-error");
    app.serv.broken.store(false, Ordering::Relaxed);
    app.serv
        .items
        .lock()
        .unwrap()
        .insert("movie".into(), server::film("movie", "The Film", json!({})));
    app.press("page-retry");
    app.wait_for("hero-name");
    assert!(app.rt.find("page-error").is_none());
}

#[tokio::test]
async fn a_watched_mark_shows_at_once_and_unwinds_when_the_server_refuses_it() {
    let mut app = app("mark").await;
    app.serv
        .items
        .lock()
        .unwrap()
        .insert("movie".into(), server::film("movie", "The Film", json!({})));
    app.open("movie");
    app.wait_for("hero-name");
    app.serv.fail_marks.store(true, Ordering::Relaxed);
    app.serv.mark_delay_ms.store(200, Ordering::Relaxed);
    app.press("at-0-1");
    assert!(
        tabbyfin_engine::item_menu::is_played(&app.page_data()),
        "the mark shows at once"
    );
    app.wait("the refusal to unwind the mark", |rt| {
        let page = rt.state.page::<ItemPage>().expect("the item page");
        !tabbyfin_engine::item_menu::is_played(&page.data_item())
    });
    assert!(
        app.requests()
            .await
            .iter()
            .any(|request| request.url.path() == "/UserPlayedItems/movie")
    );
}

impl ItemPage {
    fn data_item(&self) -> BaseItemDto {
        match &self.data {
            Load::Loaded(data) => data.item.clone(),
            _ => panic!("the page should be loaded"),
        }
    }
}

impl App {
    fn page_data(&self) -> BaseItemDto {
        self.page().data_item()
    }
}

#[tokio::test]
async fn a_playlist_moves_and_removes_its_entries_with_the_keyboard() {
    let mut app = app("playlist").await;
    app.serv.items.lock().unwrap().insert(
        "playlist".into(),
        json!({
            "Id": "playlist",
            "Name": "My List",
            "Type": "Playlist",
            "CanDelete": true,
            "UserData": { "Played": false, "PlaybackPositionTicks": 0, "IsFavorite": false }
        }),
    );
    app.serv.playlists.lock().unwrap().insert(
        "playlist".into(),
        ["a", "b", "c"]
            .into_iter()
            .map(|id| {
                json!({
                    "Id": id,
                    "Name": id.to_uppercase(),
                    "Type": "Movie",
                    "PlaylistItemId": id,
                })
            })
            .collect(),
    );
    app.open("playlist");
    app.wait_for("hero-name");
    app.wait_for("at-2-0");
    assert!(app.rt.find("at-2-2").is_some());
    app.focus("at-2-0");
    assert_eq!(app.focused().as_deref(), Some("at-2-0"));
    app.key_event(KeyEvent {
        key: Key::Down,
        mods: rune::Mods::ALT,
    });
    assert_eq!(app.page().children_order(), ["b", "a", "c"]);
    app.key(Key::Delete);
    assert_eq!(app.page().children_order(), ["b", "c"]);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let requests = app.requests().await;
        let paths: Vec<String> = requests.iter().map(|request| request.url.path().to_owned()).collect();
        if paths.iter().any(|path| path == "/Playlists/playlist/Items/a/Move/1")
            && paths.iter().any(|path| path == "/Playlists/playlist/Items")
        {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for the edits: {paths:?}");
        app.rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl ItemPage {
    fn children_order(&self) -> Vec<String> {
        match &self.data {
            Load::Loaded(data) => data.loaded_children().into_iter().map(|item| item.id.clone()).collect(),
            _ => Vec::new(),
        }
    }
}

#[tokio::test]
async fn a_refused_playlist_edit_says_why_and_returns_to_the_servers_order() {
    let mut app = app("playlist-refused").await;
    app.serv.items.lock().unwrap().insert(
        "playlist".into(),
        json!({
            "Id": "playlist",
            "Name": "My List",
            "Type": "Playlist",
            "CanDelete": true,
            "UserData": { "Played": false, "PlaybackPositionTicks": 0, "IsFavorite": false }
        }),
    );
    app.serv.playlists.lock().unwrap().insert(
        "playlist".into(),
        ["a", "b"]
            .into_iter()
            .map(|id| {
                json!({
                    "Id": id,
                    "Name": id.to_uppercase(),
                    "Type": "Movie",
                    "PlaylistItemId": id,
                })
            })
            .collect(),
    );
    app.serv.fail_edits.store(true, Ordering::Relaxed);
    app.open("playlist");
    app.wait_for("hero-name");
    app.wait_for("at-2-0");
    app.focus("at-2-0");
    app.rt.key(KeyEvent {
        key: Key::Down,
        mods: rune::Mods::ALT,
    });
    app.rt.step_headless(0.0001);
    assert_eq!(app.page().children_order(), ["b", "a"]);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if app.page().children_order() == ["a", "b"]
            && app.rt.elements().iter().any(|element| {
                element.text.as_deref() == Some("This playlist belongs to someone else; it can't be changed.")
            })
        {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for the refusal");
        app.rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[tokio::test]
async fn an_episodes_w_key_toggles_it_watched() {
    let mut app = app("show-w").await;
    app.open("129db440ee6554a42e5d8f1350516bab");
    app.wait_for("shelf-seasons");
    app.wait_for("at-1-2");
    app.focus("at-1-2");
    assert_eq!(app.focused().as_deref(), Some("at-1-2"));
    app.key(Key::Text("w".into()));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let requests = app.requests().await;
        if requests
            .iter()
            .any(|request| request.url.path().starts_with("/UserPlayedItems/"))
        {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for the mark");
        app.rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[tokio::test]
async fn a_collection_fetches_its_next_page_as_its_rows_come_into_view() {
    let mut app = app("collection").await;
    app.serv.items.lock().unwrap().insert(
        "collection".into(),
        json!({
            "Id": "collection",
            "Name": "Collection",
            "Type": "BoxSet",
            "UserData": { "Played": false, "PlaybackPositionTicks": 0, "IsFavorite": false }
        }),
    );
    let items: Vec<Value> = (0..150)
        .map(|index| {
            json!({
                "Id": format!("film-{index}"),
                "Name": format!("Film {index}"),
                "Type": "Movie",
            })
        })
        .collect();
    app.serv.collections.lock().unwrap().insert("collection".into(), items);
    app.open("collection");
    app.wait_for("hero-name");
    app.wait_for("at-2-0");
    app.rt.wheel(640., 500., -1_000_000.);
    app.settle();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let requests = app.requests().await;
        if requests.iter().any(|request| {
            request.url.path() == "/Items" && request.url.query().unwrap_or_default().contains("startIndex=100")
        }) {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for page 1");
        app.rt.step_headless(0.016);
        std::thread::sleep(Duration::from_millis(5));
    }
    app.wait_for("at-2-149");
}

#[tokio::test]
async fn a_long_playlist_builds_and_asks_for_only_what_is_near_the_screen() {
    let mut app = app("long-playlist").await;
    app.serv.items.lock().unwrap().insert(
        "list".into(),
        json!({ "Id": "list", "Name": "Long", "Type": "Playlist" }),
    );
    let entries: Vec<Value> = (0..1000)
        .map(|n| json!({ "Id": format!("e{n}"), "Name": format!("E{n}"), "Type": "Movie", "PlaylistItemId": format!("e{n}") }))
        .collect();
    app.serv.playlists.lock().unwrap().insert("list".into(), entries);
    app.open("list");
    app.wait_for("at-2-0");
    app.settle();
    let nodes = app.rt.stats.layout_total_nodes;
    assert!(nodes < 1500, "{nodes} nodes");
    let asked = |requests: &[wiremock::Request]| {
        requests
            .iter()
            .filter(|request| request.url.path() == "/Playlists/list/Items")
            .count()
    };
    assert_eq!(asked(&app.requests().await), 1, "the first page alone");

    // The end is a jump away: its page is asked for, and the ones between aren't.
    app.rt
        .update(|_: &mut State, tx: &mut rune::Tx| tx.scroll_into_view("at-2-999"));
    app.wait("the last entry", |rt| {
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("E999"))
    });
    let asked = asked(&app.requests().await);
    assert!(asked <= 4, "{asked} pages of 10");
}
