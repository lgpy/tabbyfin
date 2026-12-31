//! Pure item-menu decisions live in `tabbyfin_core::item_menu` and are re-exported here. This
//! module retains the server fetches and the item page's ordered playlist edits. The menu itself
//! is `widgets/menu.rs` and the item page's own buttons are `views/item/header.rs`'s.
//!
//! The page changes its playlist rows at once and queues the change here, and [`Services`] sends
//! them one at a time in the order they were made, whatever page is on top.

use std::collections::VecDeque;

use jellyfin::Client;
use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField};

use crate::i18n::tr;
use crate::services::Services;
use crate::task;
use crate::toast::Toast;
use crate::wake::Wake;

pub use tabbyfin_core::shuffle;

pub use tabbyfin_core::item_menu::{
    Mark, can_add_to_playlist, can_mark, can_queue, can_search_subtitles, first_unwatched, is_favorite, is_playable,
    is_played, resume_point,
};

/// All of a series' episodes in order, or a season's. The list endpoint only sends
/// `CanDownload` when it's asked for it, and downloads need it to tell which episodes may go.
pub async fn episodes_of(client: &Client, item: &BaseItemDto) -> jellyfin::Result<Vec<BaseItemDto>> {
    let fields = [ItemField::CanDownload];
    Ok(match item.kind {
        BaseItemKind::Series => client.episodes(&item.id, None, &fields).await?.items,
        BaseItemKind::Season => {
            let series_id = item.series_id.as_deref().unwrap_or_default();
            client.episodes(series_id, Some(&item.id), &fields).await?.items
        }
        _ => Vec::new(),
    })
}

/// A collection's movies (and shows) by release date, as its page lists them. Playback's
/// previous and next movie follow the same order.
pub async fn collection_items(
    client: &Client,
    collection_id: &str,
    fields: &[ItemField],
) -> jellyfin::Result<Vec<BaseItemDto>> {
    let query = jellyfin::ItemsQuery {
        parent_id: Some(collection_id.to_owned()),
        sort_by: vec![
            jellyfin::models::ItemSortBy::PremiereDate,
            jellyfin::models::ItemSortBy::SortName,
        ],
        fields: fields.to_vec(),
        ..Default::default()
    };
    Ok(client.items(&query).await?.items)
}

/// The items `item` queues, in the order they play: itself, or a series' or season's episodes, a
/// collection's movies by release date, a playlist's entries. Only what plays is kept (a
/// collection may hold shows).
pub async fn items_to_queue(client: &Client, item: &BaseItemDto) -> jellyfin::Result<Vec<BaseItemDto>> {
    let mut items = match item.kind {
        BaseItemKind::Series | BaseItemKind::Season => episodes_of(client, item).await?,
        BaseItemKind::BoxSet => collection_items(client, &item.id, &[]).await?,
        BaseItemKind::Playlist => client.playlist_items(&item.id, &[]).await?.items,
        _ => vec![item.clone()],
    };
    items.retain(is_playable);
    Ok(items)
}

/// A change to a playlist's entries, by entry id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaylistEdit {
    Move { entry_id: String, to: usize },
    Remove { entry_id: String },
}

/// One playlist edit's outcome, as its request finishes: the playlist it was for, and how it
/// went.
pub type EditDone = (String, jellyfin::Result<()>);

/// The playlist changes on their way to the server: in the order they were made, one request at
/// a time, from `Services::tick` whatever page is on top. The item page shows its edits at once
/// and asks [`Services::playlist_edits_pending`] whether its playlist still has any, instead of
/// holding the requests itself.
pub struct PlaylistEdits {
    /// Edits waiting, oldest first, with the playlist each is for.
    queue: VecDeque<(String, PlaylistEdit)>,
    /// The playlist whose edit is out now, if one is.
    sending: Option<String>,
    /// What finished requests reported, for `Services::tick` to drain.
    done: task::Receiver<EditDone>,
    done_from: task::Sender<EditDone>,
}

impl PlaylistEdits {
    pub fn new(wake: &Wake) -> Self {
        let (done_from, done) = task::channel(wake);
        Self {
            queue: VecDeque::new(),
            sending: None,
            done,
            done_from,
        }
    }

    /// Queues an edit; the page has shown it already.
    pub fn push(&mut self, playlist_id: String, edit: PlaylistEdit) {
        self.queue.push_back((playlist_id, edit));
    }

    /// Whether `playlist_id` still has an edit out or waiting.
    pub fn pending(&self, playlist_id: &str) -> bool {
        self.sending.as_deref() == Some(playlist_id) || self.queue.iter().any(|(id, _)| id == playlist_id)
    }

    /// Drops what hasn't gone for `playlist_id`: the server refused one of its edits, and the
    /// page shows the server's order again.
    pub fn clear(&mut self, playlist_id: &str) {
        self.queue.retain(|(id, _)| id != playlist_id);
    }
}

impl Services {
    /// Queues a change to a playlist, which the page has shown already. A queued edit goes as
    /// soon as the one before it is done and the next [`Services::tick`] runs, so moves land in
    /// the order they were made even when the user leaves the page or minimises the window.
    pub fn edit_playlist(&mut self, playlist_id: String, edit: PlaylistEdit) {
        self.playlist_edits.push(playlist_id, edit);
        self.send_next_playlist_edit();
    }

    /// Whether edits for `playlist_id` are still on their way: the page doesn't load over them
    /// until they're done (the last one bumps `user_data`, which loads it again).
    pub fn playlist_edits_pending(&self, playlist_id: &str) -> bool {
        self.playlist_edits.pending(playlist_id)
    }

    /// Sends the oldest queued edit, unless one is still out. The result comes back through the
    /// channel and [`Services::tick`] starts the next one.
    fn send_next_playlist_edit(&mut self) {
        if self.playlist_edits.sending.is_some() {
            return;
        }
        let Some((playlist_id, edit)) = self.playlist_edits.queue.pop_front() else {
            return;
        };
        self.playlist_edits.sending = Some(playlist_id.clone());
        let client = self.session.client.clone();
        let sender = self.playlist_edits.done_from.clone();
        crate::runtime::detach(async move {
            let result = match edit {
                PlaylistEdit::Move { entry_id, to } => client.move_playlist_entry(&playlist_id, &entry_id, to).await,
                PlaylistEdit::Remove { entry_id } => client.remove_from_playlist(&playlist_id, &[entry_id]).await,
            };
            let _ = sender.send((playlist_id, result));
        });
    }

    /// A finished edit: the next queued one goes, and a playlist whose edits ran dry loads
    /// again, for its new runtime and to match what the server ended up with. A refusal drops
    /// the rest of that playlist's edits, says why, and loads it too.
    pub fn tick_playlist_edits(&mut self) {
        let done: Vec<EditDone> = self.playlist_edits.done.drain().collect();
        for (playlist_id, result) in done {
            self.playlist_edits.sending = None;
            if let Err(err) = result {
                self.playlist_edits.clear(&playlist_id);
                let message = match err {
                    jellyfin::Error::Forbidden => tr!("item-playlist-not-yours"),
                    err => self.handle_error(&err),
                };
                self.toast(Toast::error(message));
            }
            self.send_next_playlist_edit();
            // The page waits while more of its edits are pending, so the bump reaches it once
            // its queue is dry.
            if !self.playlist_edits.pending(&playlist_id) {
                self.user_data += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PlaylistEdit, PlaylistEdits};
    use crate::wake::Wake;

    fn move_edit(entry_id: &str, to: usize) -> PlaylistEdit {
        PlaylistEdit::Move {
            entry_id: entry_id.into(),
            to,
        }
    }

    fn remove(entry_id: &str) -> PlaylistEdit {
        PlaylistEdit::Remove {
            entry_id: entry_id.into(),
        }
    }

    #[test]
    fn queued_edits_keep_the_order_they_were_made_in() {
        let mut edits = PlaylistEdits::new(&Wake::default());
        edits.push("one".into(), move_edit("a", 1));
        edits.push("two".into(), remove("b"));
        edits.push("one".into(), move_edit("c", 0));
        assert!(edits.pending("one"));
        assert!(edits.pending("two"));
        assert!(!edits.pending("three"));

        // Oldest first, whichever playlist it's for.
        let queued: Vec<(String, PlaylistEdit)> = edits.queue.drain(..).collect();
        assert_eq!(
            queued,
            vec![
                ("one".into(), move_edit("a", 1)),
                ("two".into(), remove("b")),
                ("one".into(), move_edit("c", 0)),
            ]
        );
    }

    #[test]
    fn a_refusal_drops_only_that_playlists_edits() {
        let mut edits = PlaylistEdits::new(&Wake::default());
        edits.push("one".into(), move_edit("a", 1));
        edits.push("two".into(), remove("b"));
        edits.push("one".into(), move_edit("c", 0));
        edits.sending = Some("two".into());

        // The refusal came for "one"; its queued edits go, the others stay, and an edit already
        // out keeps counting as pending until its result is in.
        edits.clear("one");
        assert!(!edits.pending("one"));
        assert!(edits.pending("two"));
        let queued: Vec<(String, PlaylistEdit)> = edits.queue.drain(..).collect();
        assert_eq!(queued, vec![("two".into(), remove("b"))]);

        edits.sending = Some("one".into());
        edits.clear("one");
        assert!(edits.pending("one"));
    }
}
