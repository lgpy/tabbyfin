use std::sync::mpsc;
use std::time::Duration;

use serde_json::json;
use tabbyfin_engine::testing::{ConfigDir, FixtureServer, block_on, session};

use super::*;

/// Sends on what the session tells.
struct Heard(Mutex<mpsc::Sender<SessionEvent>>);

impl SessionListener for Heard {
    fn on_player(&self, _: Option<PlayerState>) {}

    fn on_subtitles(&self, _: Subtitles) {}

    fn on_event(&self, event: SessionEvent) {
        let _ = self.0.lock().unwrap().send(event);
    }
}

fn open(server: &FixtureServer) -> (Arc<LiveSession>, mpsc::Receiver<SessionEvent>) {
    let (heard, events) = mpsc::channel();
    (
        LiveSession::open(session(server), Arc::new(Heard(Mutex::new(heard)))),
        events,
    )
}

/// Waits for an event `wanted` takes.
fn wait_for(events: &mpsc::Receiver<SessionEvent>, wanted: impl Fn(&SessionEvent) -> bool) {
    loop {
        let event = events.recv_timeout(Duration::from_secs(20)).expect("the event comes");
        if wanted(&event) {
            return;
        }
    }
}

fn film() -> serde_json::Value {
    json!({
        "Id": "film", "Name": "A Film", "Type": "Movie", "ProductionYear": 2001,
        "ImageTags": {"Primary": "tag"}, "RunTimeTicks": 72_000_000_000_i64,
        "UserData": {"PlaybackPositionTicks": 36_000_000_000_i64, "PlayedPercentage": 50.0, "PlayCount": 0, "IsFavorite": true, "Played": false, "Key": "film"},
    })
}

#[test]
fn a_search_lists_only_the_kinds_with_a_match() {
    let _config = ConfigDir::new("bridge-a-search-lists-only-the-kinds-with-a-match");
    let server = FixtureServer::start();
    server.json_value("GET", "/Items", &json!({"Items": [film()], "TotalRecordCount": 1}));
    server.json_value("GET", "/Persons", &json!({"Items": [], "TotalRecordCount": 0}));
    let (live, _events) = open(&server);
    let found = block_on(async move { live.search("film".into()).await }).unwrap();
    assert_eq!(found.shelves.len(), 1, "the film's kind; the empty kinds are left out");
    let card = &found.shelves[0].cards[0];
    assert_eq!((card.title.as_str(), card.line.as_str()), ("A Film", "2001"));
    assert_eq!(card.progress, Some(0.5));
    assert!(card.favorite && card.playable);
    let poster = card.poster.as_deref().unwrap();
    assert!(poster.contains("/Items/film/Images/Primary"), "{poster}");
    assert!(
        !poster.to_lowercase().contains("key"),
        "a picture's address has no token: {poster}"
    );
}

#[test]
fn an_empty_search_asks_for_nothing() {
    let _config = ConfigDir::new("bridge-an-empty-search-asks-for-nothing");
    let server = FixtureServer::start();
    let (live, _events) = open(&server);
    let found = block_on(async move { live.search("  ".into()).await }).unwrap();
    assert!(found.shelves.is_empty());
    assert_eq!(server.requests("GET", "/Items"), 0);
}

#[test]
fn a_refused_token_ends_the_session() {
    let _config = ConfigDir::new("bridge-a-refused-token-ends-the-session");
    let server = FixtureServer::start();
    server.status("GET", "/Items", 401);
    let (live, events) = open(&server);
    let library = Arc::clone(&live);
    let error = block_on(async move { library.favorites().await }).unwrap_err();
    assert!(matches!(error, BridgeError::Coded { .. }));
    wait_for(&events, |event| *event == SessionEvent::Expired);
}

#[test]
fn marking_watched_tells_the_shell_to_ask_again() {
    let _config = ConfigDir::new("bridge-marking-watched-tells-the-shell-to-ask-again");
    let server = FixtureServer::start();
    server.json_value("POST", "/UserPlayedItems/film", &json!({"Played": true}));
    let (live, events) = open(&server);
    live.set_watched("film".into(), true);
    wait_for(&events, |event| *event == SessionEvent::UserData);
    assert_eq!(server.requests("POST", "/UserPlayedItems/film"), 1);
}

/// The pages against the dev server (docs/RUNE_PORT.md), which the fixtures can't stand in for:
/// `cargo test -p tabbyfin-android-bridge -- --ignored`.
#[test]
#[ignore = "needs the dev Jellyfin server on localhost:8096"]
fn the_dev_servers_pages() {
    let _config = ConfigDir::new("bridge-the-dev-servers-pages");
    let bridge = crate::AndroidBridge::with_store(
        Arc::new(crate::api::tests::FakeStore::default()),
        "test".into(),
        "test".into(),
    );
    block_on(async move {
        let server = bridge.probe_server(1, "http://localhost:8096".into()).await.unwrap();
        let signed_in = bridge
            .sign_in_with_password(2, server.client_handle, "dev".into(), "dev".into())
            .await
            .unwrap();
        let (heard, _events) = mpsc::channel();
        let live = bridge
            .open_session(signed_in.session_handle, Arc::new(Heard(Mutex::new(heard))))
            .unwrap();
        let home = live.home().await.unwrap();
        println!("libraries {:?}", home.libraries);
        for shelf in &home.shelves {
            println!("{}: {}", shelf.title, shelf.cards.len());
        }
        assert!(home.libraries.iter().any(|library| library.filters));
        for library in home.libraries {
            let query = LibraryQuery {
                id: library.id.clone(),
                sort: "name".into(),
                descending: false,
                progress: "all".into(),
                genre: None,
                tag: None,
                rating: None,
                year: None,
                resolution: None,
            };
            let page = live.library(query, 0).await.unwrap();
            let filters = live.library_filters(library.id).await.unwrap();
            println!(
                "{}: {} of {}, {} genres",
                page.name,
                page.cards.len(),
                page.total,
                filters.genres.len()
            );
            for card in page.cards.iter().take(3) {
                let item = live.item_page(card.id.clone()).await.unwrap();
                println!(
                    "  {} {:?} sources {} seasons {} children {}/{} cast {} similar {}",
                    item.card.title,
                    item.card.facts,
                    item.sources.len(),
                    item.seasons.len(),
                    item.children.len(),
                    item.children_total,
                    item.cast.len(),
                    item.similar.len()
                );
                if let Some(season) = item.season_id {
                    assert_eq!(live.item_children(season, 0).await.unwrap().len(), item.children.len());
                }
            }
        }
        live.end();
    });
}
