//! Playlists: adding to them, and changing them.

use tabbyfin_core::CoreError;
use tabbyfin_engine::item_menu::PlaylistEdit;
use tabbyfin_engine::playlists as engine_playlists;

use super::LiveSession;
use super::cards::Card;
use crate::error::BridgeError;

/// A playlist as the chooser lists it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    /// How many entries it has, when the server said.
    pub entries: Option<u32>,
}

/// A line of the chooser: an existing playlist, or a new one named by what's typed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlaylistChoice {
    /// `None` for a new playlist, which is made with the typed name.
    pub playlist_id: Option<String>,
    /// The playlist's name, or the trimmed name to make.
    pub name: String,
    /// What the row says: the playlist's name, or `New playlist "…"`.
    pub title: String,
    /// "3 items", when the server gave the count.
    pub detail: Option<String>,
    pub is_new: bool,
}

/// How adding a card to a playlist went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlaylistAddOutcome {
    Added,
    Created,
    AlreadyThere,
}

impl From<engine_playlists::Outcome> for PlaylistAddOutcome {
    fn from(outcome: engine_playlists::Outcome) -> Self {
        match outcome {
            engine_playlists::Outcome::Added => PlaylistAddOutcome::Added,
            engine_playlists::Outcome::Created => PlaylistAddOutcome::Created,
            engine_playlists::Outcome::AlreadyThere => PlaylistAddOutcome::AlreadyThere,
        }
    }
}

/// An entry of a playlist: the card and the id to move or remove it by.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlaylistEntry {
    /// The entry's id; `None` when the server didn't give one, and it can't be edited.
    pub entry_id: Option<String>,
    pub card: Card,
}

/// One page of a playlist's entries.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlaylistEntries {
    pub entries: Vec<PlaylistEntry>,
    pub total: u32,
}

/// The queue as *Save the queue as a playlist* opens on it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QueueSnapshot {
    /// The name typed in already: the show's, or the playing item's.
    pub name: String,
    /// The items to put in it, in order: what's playing, then what's queued.
    pub ids: Vec<String>,
    pub count: u32,
    /// "A playlist of 3 items: what's playing and what's queued."
    pub subtitle: String,
}

#[uniffi::export]
impl LiveSession {
    /// The user's playlists, by name.
    pub async fn playlists(&self) -> Result<Vec<Playlist>, BridgeError> {
        let client = self.client.clone();
        let playlists = self.ask(async move { engine_playlists::load(&client).await }).await?;
        Ok(playlists
            .into_iter()
            .map(|playlist| Playlist {
                id: playlist.id,
                name: playlist.name,
                entries: playlist.entries,
            })
            .collect())
    }

    /// One page of a playlist's entries, from `page` (0 first), with their entry ids.
    pub async fn playlist_entries(&self, playlist_id: String, page: u32) -> Result<PlaylistEntries, BridgeError> {
        let client = self.client.clone();
        let (items, total) = self
            .ask(async move { engine_playlists::entries_page(&client, &playlist_id, page).await })
            .await?;
        self.keep(&items);
        let entries = items
            .iter()
            .map(|item| PlaylistEntry {
                entry_id: item.playlist_item_id.clone(),
                card: Card::of(&self.client, item),
            })
            .collect();
        Ok(PlaylistEntries { entries, total })
    }

    /// The chooser's lines for what's typed: matching playlists, then a new one if no playlist
    /// has the name.
    pub fn playlist_choices(&self, playlists: Vec<Playlist>, typed: String) -> Vec<PlaylistChoice> {
        let existing = playlists
            .into_iter()
            .map(|playlist| engine_playlists::Existing {
                id: playlist.id,
                name: playlist.name,
                entries: playlist.entries,
            })
            .collect::<Vec<_>>();
        engine_playlists::rows(&existing, &typed)
            .into_iter()
            .map(|row| PlaylistChoice {
                playlist_id: row.playlist_id.clone(),
                name: row.name.clone(),
                title: engine_playlists::row_title(&row),
                detail: row.entries.map(engine_playlists::entry_detail),
                is_new: row.playlist_id.is_none(),
            })
            .collect()
    }

    /// Adds `item_id` to a playlist, or makes a new one with it. A film or episode already in
    /// the playlist is reported and not added twice. The toast says how it went.
    pub async fn add_to_playlist(
        &self,
        item_id: String,
        playlist_id: Option<String>,
        name: String,
    ) -> Result<PlaylistAddOutcome, BridgeError> {
        let item = self.item(&item_id).await?;
        let choice = engine_playlists::Row {
            playlist_id,
            name: name.clone(),
            entries: None,
        };
        let client = self.client.clone();
        let item_for_work = item.clone();
        let result = self
            .ask(async move { Ok::<_, jellyfin::Error>(engine_playlists::add(&client, &item_for_work, &choice).await) })
            .await?;
        match result {
            Ok((made, outcome)) => {
                let toast = engine_playlists::outcome_toast(&made, &item.name, outcome);
                self.act(move |services| {
                    services.toast(toast);
                    // Open playlist pages reload with the new entry.
                    services.user_data += 1;
                });
                Ok(outcome.into())
            }
            Err(err) => Err(BridgeError::from(engine_playlists::add_error(&err, &name))),
        }
    }

    /// Whether a playlist is shared with everyone on the server.
    pub async fn playlist_public(&self, id: String) -> Result<bool, BridgeError> {
        let client = self.client.clone();
        let result = self
            .ask(async move { Ok::<_, jellyfin::Error>(engine_playlists::is_public(&client, &id).await) })
            .await?;
        result.map_err(|err| BridgeError::from(engine_playlists::change_error(&err)))
    }

    /// Renames a playlist and/or shares it; `None` leaves that part as it is.
    pub async fn edit_playlist(
        &self,
        id: String,
        name: Option<String>,
        public: Option<bool>,
    ) -> Result<(), BridgeError> {
        let client = self.client.clone();
        let result = self
            .ask(async move {
                Ok::<_, jellyfin::Error>(engine_playlists::update(&client, &id, name.as_deref(), public).await)
            })
            .await?;
        match result {
            Ok(()) => {
                // The playlist's page and library grid show the new name.
                self.act(|services| services.user_data += 1);
                Ok(())
            }
            Err(err) => Err(BridgeError::from(engine_playlists::change_error(&err))),
        }
    }

    /// Deletes a playlist; the toast names it.
    pub async fn delete_playlist(&self, id: String, name: String) -> Result<(), BridgeError> {
        let client = self.client.clone();
        let result = self
            .ask(async move { Ok::<_, jellyfin::Error>(engine_playlists::delete(&client, &id).await) })
            .await?;
        match result {
            Ok(()) => {
                let toast = engine_playlists::deleted_toast(&name);
                self.act(move |services| {
                    services.toast(toast);
                    services.user_data += 1;
                });
                Ok(())
            }
            Err(err) => Err(BridgeError::from(engine_playlists::delete_error(&err, &name))),
        }
    }

    /// Moves a playlist entry to `to`. The engine sends edits in order whatever page is on top.
    pub fn move_playlist_entry(&self, playlist_id: String, entry_id: String, to: u32) {
        self.act(move |services| {
            services.edit_playlist(
                playlist_id,
                PlaylistEdit::Move {
                    entry_id,
                    to: to as usize,
                },
            );
        });
    }

    /// Removes a playlist entry. The engine sends edits in order whatever page is on top.
    pub fn remove_playlist_entry(&self, playlist_id: String, entry_id: String) {
        self.act(move |services| {
            services.edit_playlist(playlist_id, PlaylistEdit::Remove { entry_id });
        });
    }

    /// What *Save the queue as a playlist* opens on, while something plays.
    pub async fn queue_snapshot(&self) -> Result<Option<QueueSnapshot>, BridgeError> {
        self.see(|services| {
            engine_playlists::queue_snapshot(&services.playback).map(|(name, ids)| QueueSnapshot {
                name,
                count: ids.len() as u32,
                subtitle: engine_playlists::queue_subtitle(ids.len()),
                ids,
            })
        })
        .await
    }

    /// Makes a playlist of the queue's items. The toast names it.
    pub async fn save_queue(&self, name: String, ids: Vec<String>) -> Result<(), BridgeError> {
        let name = name.trim().to_owned();
        let client = self.client.clone();
        let payload = name.clone();
        let result = self
            .ask(async move { Ok::<_, jellyfin::Error>(engine_playlists::create(&client, &payload, &ids).await) })
            .await?;
        match result {
            Ok(()) => {
                let toast = engine_playlists::created_toast(&name);
                self.act(move |services| {
                    services.toast(toast);
                    // Playlist pages and libraries show the new one.
                    services.user_data += 1;
                });
                Ok(())
            }
            Err(err) => Err(BridgeError::from(CoreError::from_jellyfin(&err))),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    use serde_json::json;
    use tabbyfin_engine::testing::{ConfigDir, FixtureServer, block_on, session};

    use super::super::{LiveSession, NoticeKind, SessionEvent, SessionListener};
    use super::{Playlist, PlaylistAddOutcome};
    use crate::error::BridgeError;

    struct Heard(Mutex<mpsc::Sender<SessionEvent>>);

    impl SessionListener for Heard {
        fn on_player(&self, _: Option<super::super::PlayerState>) {}

        fn on_subtitles(&self, _: super::super::Subtitles) {}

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

    fn wait_for(events: &mpsc::Receiver<SessionEvent>, wanted: impl Fn(&SessionEvent) -> bool) -> SessionEvent {
        loop {
            let event = events.recv_timeout(Duration::from_secs(20)).expect("the event comes");
            if wanted(&event) {
                return event;
            }
        }
    }

    fn notice(event: SessionEvent) -> (NoticeKind, String) {
        match event {
            SessionEvent::Notice { kind, text, .. } => (kind, text),
            other => panic!("expected a notice, got {other:?}"),
        }
    }

    fn film() -> serde_json::Value {
        json!({"Id": "film", "Name": "A Film", "Type": "Movie"})
    }

    fn playlist(id: &str, name: &str, entries: u32) -> Playlist {
        Playlist {
            id: id.into(),
            name: name.into(),
            entries: Some(entries),
        }
    }

    #[test]
    fn the_chooser_filters_playlists_and_offers_a_new_one() {
        let _config = ConfigDir::new("bridge-playlists-choices");
        let server = FixtureServer::start();
        let (live, _events) = open(&server);
        let playlists = vec![playlist("a", "Action", 3), playlist("b", "Best of", 1)];
        let empty = live.playlist_choices(playlists.clone(), "  ".into());
        assert_eq!(
            empty
                .iter()
                .map(|row| (row.title.as_str(), row.detail.as_deref()))
                .collect::<Vec<_>>(),
            [("Action", Some("3 items")), ("Best of", Some("1 item"))]
        );
        let typed = live.playlist_choices(playlists.clone(), "be".into());
        assert_eq!(typed.len(), 2);
        assert_eq!(typed[0].title, "Best of");
        assert!(!typed[0].is_new);
        assert!(typed[1].is_new);
        assert_eq!(typed[1].title, "New playlist \"be\"");
        assert_eq!(typed[1].playlist_id, None);
        let exact = live.playlist_choices(playlists, "action".into());
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].playlist_id.as_deref(), Some("a"));
    }

    #[test]
    fn the_users_playlists_load_by_name() {
        let _config = ConfigDir::new("bridge-playlists-load");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items",
            &json!({"Items": [{"Id": "p", "Name": "Watch later", "Type": "Playlist", "ChildCount": 4}]}),
        );
        let (live, _events) = open(&server);
        let playlists = block_on(async move { live.playlists().await }).unwrap();
        assert_eq!(playlists, [playlist("p", "Watch later", 4)]);
        assert!(server.queries("GET", "/Items")[0].contains("includeItemTypes=Playlist"));
        assert!(server.queries("GET", "/Items")[0].contains("sortBy=SortName"));
    }

    #[test]
    fn a_film_already_in_a_playlist_is_not_added_twice() {
        let _config = ConfigDir::new("bridge-playlists-duplicate");
        let server = FixtureServer::start();
        server.json_value("GET", "/Items/film", &film());
        server.json_value("GET", "/Playlists/p/Items", &json!({"Items": [film()]}));
        server.status("POST", "/Playlists/p/Items", 204);
        let (live, events) = open(&server);
        let outcome = block_on(async move {
            live.add_to_playlist("film".into(), Some("p".into()), "Watch".into())
                .await
        })
        .unwrap();
        assert_eq!(outcome, PlaylistAddOutcome::AlreadyThere);
        assert_eq!(server.requests("POST", "/Playlists/p/Items"), 0);
        let (kind, text) = notice(wait_for(&events, |event| matches!(event, SessionEvent::Notice { .. })));
        assert_eq!((kind, text.as_str()), (NoticeKind::Info, "A Film is already in Watch."));
    }

    #[test]
    fn creating_a_playlist_adds_the_film_and_says_so() {
        let _config = ConfigDir::new("bridge-playlists-create");
        let server = FixtureServer::start();
        server.json_value("GET", "/Items/film", &film());
        server.json_value("POST", "/Playlists", &json!({"Id": "new"}));
        let (live, events) = open(&server);
        let outcome = block_on(async move { live.add_to_playlist("film".into(), None, " New ".into()).await }).unwrap();
        assert_eq!(outcome, PlaylistAddOutcome::Created);
        assert_eq!(server.requests("POST", "/Playlists"), 1);
        let body = &server.bodies("POST", "/Playlists")[0];
        assert_eq!(body["Name"], "New");
        assert_eq!(body["Ids"], json!(["film"]));
        let (kind, text) = notice(wait_for(&events, |event| matches!(event, SessionEvent::Notice { .. })));
        assert_eq!((kind, text.as_str()), (NoticeKind::Success, "Made the playlist New."));
    }

    #[test]
    fn a_series_is_added_without_a_duplicate_lookup() {
        let _config = ConfigDir::new("bridge-playlists-series");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items/show",
            &json!({"Id": "show", "Name": "A Show", "Type": "Series"}),
        );
        server.status("POST", "/Playlists/p/Items", 204);
        let (live, events) = open(&server);
        let outcome = block_on(async move {
            live.add_to_playlist("show".into(), Some("p".into()), "Shows".into())
                .await
        })
        .unwrap();
        assert_eq!(outcome, PlaylistAddOutcome::Added);
        assert_eq!(server.requests("GET", "/Playlists/p/Items"), 0);
        assert_eq!(server.requests("POST", "/Playlists/p/Items"), 1);
        let (kind, text) = notice(wait_for(&events, |event| matches!(event, SessionEvent::Notice { .. })));
        assert_eq!((kind, text.as_str()), (NoticeKind::Success, "Added to Shows."));
    }

    #[test]
    fn someone_elses_playlist_cannot_be_added_to() {
        let _config = ConfigDir::new("bridge-playlists-forbidden");
        let server = FixtureServer::start();
        server.json_value("GET", "/Items/film", &film());
        server.json_value("GET", "/Playlists/p/Items", &json!({"Items": []}));
        server.status("POST", "/Playlists/p/Items", 403);
        let (live, _events) = open(&server);
        let error = block_on(async move {
            live.add_to_playlist("film".into(), Some("p".into()), "Watch".into())
                .await
        })
        .unwrap_err();
        match error {
            BridgeError::Coded { message_id, args, .. } => {
                assert_eq!(message_id, "dialog-cant-change");
                assert_eq!(args.get("name").map(String::as_str), Some("Watch"));
            }
        }
    }

    #[test]
    fn a_playlist_can_be_read_edited_and_deleted() {
        let _config = ConfigDir::new("bridge-playlists-edit-delete");
        let server = FixtureServer::start();
        server.json_value("GET", "/Playlists/p", &json!({"OpenAccess": true}));
        server.status("POST", "/Playlists/p", 204);
        server.status("DELETE", "/Items/p", 204);
        let (live, events) = open(&server);
        let public = block_on(async move {
            let public = live.playlist_public("p".into()).await.unwrap();
            live.edit_playlist("p".into(), Some("Renamed".into()), Some(false))
                .await
                .unwrap();
            live.delete_playlist("p".into(), "Renamed".into()).await.unwrap();
            public
        });
        assert!(public);
        let bodies = server.bodies("POST", "/Playlists/p");
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0]["Name"], "Renamed");
        assert_eq!(bodies[0]["IsPublic"], false);
        assert_eq!(server.requests("DELETE", "/Items/p"), 1);
        let (kind, text) = notice(wait_for(&events, |event| matches!(event, SessionEvent::Notice { .. })));
        assert_eq!((kind, text.as_str()), (NoticeKind::Success, "Deleted Renamed."));
    }

    #[test]
    fn edits_to_someone_elses_playlist_are_worded() {
        let _config = ConfigDir::new("bridge-playlists-edit-errors");
        let server = FixtureServer::start();
        server.status("GET", "/Playlists/p", 404);
        server.status("POST", "/Playlists/p", 404);
        server.status("DELETE", "/Items/p", 403);
        let (live, _events) = open(&server);
        let public_live = Arc::clone(&live);
        let Worded { message_id, .. } =
            expect_coded(block_on(async move { public_live.playlist_public("p".into()).await }).unwrap_err());
        assert_eq!(message_id, "dialog-playlist-forbidden");
        let edit_live = Arc::clone(&live);
        let Worded { message_id, .. } = expect_coded(block_on(async move {
            edit_live
                .edit_playlist("p".into(), Some("x".into()), None)
                .await
                .unwrap_err()
        }));
        assert_eq!(message_id, "dialog-playlist-forbidden");
        let delete_live = Arc::clone(&live);
        let coded = expect_coded(
            block_on(async move { delete_live.delete_playlist("p".into(), "Mine".into()).await }).unwrap_err(),
        );
        assert_eq!(coded.message_id, "dialog-delete-forbidden");
        assert_eq!(coded.args.get("name").map(String::as_str), Some("Mine"));
    }

    struct Worded {
        message_id: String,
        args: std::collections::HashMap<String, String>,
    }

    fn expect_coded(error: BridgeError) -> Worded {
        match error {
            BridgeError::Coded { message_id, args, .. } => Worded { message_id, args },
        }
    }

    #[test]
    fn a_playlists_entries_carry_their_entry_ids() {
        let _config = ConfigDir::new("bridge-playlists-entries");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Playlists/p/Items",
            &json!({
                "Items": [
                    {"Id": "film", "Name": "A Film", "Type": "Movie", "PlaylistItemId": "entry-1"},
                    {"Id": "other", "Name": "Another", "Type": "Movie", "PlaylistItemId": "entry-2"},
                ],
                "TotalRecordCount": 12,
            }),
        );
        let (live, _events) = open(&server);
        let page = block_on(async move { live.playlist_entries("p".into(), 0).await }).unwrap();
        assert_eq!(page.total, 12);
        assert_eq!(page.entries.len(), 2);
        assert_eq!(page.entries[0].entry_id.as_deref(), Some("entry-1"));
        assert_eq!(page.entries[0].card.title, "A Film");
        assert_eq!(page.entries[1].entry_id.as_deref(), Some("entry-2"));
    }

    #[test]
    fn the_queue_saves_as_a_playlist() {
        let _config = ConfigDir::new("bridge-playlists-save-queue");
        let server = FixtureServer::start();
        server.json_value("POST", "/Playlists", &json!({"Id": "made"}));
        let (live, events) = open(&server);
        let reading = Arc::clone(&live);
        let snapshot = block_on(async move { reading.queue_snapshot().await }).unwrap();
        assert!(snapshot.is_none(), "nothing plays yet");
        let saving = Arc::clone(&live);
        block_on(async move {
            saving
                .save_queue("  Road trip ".into(), vec!["a".into(), "b".into()])
                .await
                .unwrap()
        });
        let body = &server.bodies("POST", "/Playlists")[0];
        assert_eq!(body["Name"], "Road trip");
        assert_eq!(body["Ids"], json!(["a", "b"]));
        let (kind, text) = notice(wait_for(&events, |event| matches!(event, SessionEvent::Notice { .. })));
        assert_eq!(
            (kind, text.as_str()),
            (NoticeKind::Success, "Made the playlist Road trip.")
        );
    }

    #[test]
    fn moving_and_removing_an_entry_go_through_the_engine() {
        let _config = ConfigDir::new("bridge-playlists-reorder-remove");
        let server = FixtureServer::start();
        server.status("POST", "/Playlists/p/Items/e1/Move/1", 204);
        server.status("DELETE", "/Playlists/p/Items", 204);
        let (live, events) = open(&server);
        live.move_playlist_entry("p".into(), "e1".into(), 1);
        wait_for(&events, |event| *event == SessionEvent::UserData);
        assert_eq!(server.requests("POST", "/Playlists/p/Items/e1/Move/1"), 1);
        live.remove_playlist_entry("p".into(), "e2".into());
        wait_for(&events, |event| *event == SessionEvent::UserData);
        assert_eq!(server.requests("DELETE", "/Playlists/p/Items"), 1);
    }
}
