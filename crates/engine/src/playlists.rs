//! Playlists: choosing one for an item, changing one, and saving the queue as a playlist.

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, ItemSortBy};
use jellyfin::{Client, ItemsQuery};
use tabbyfin_core::CoreError;
use tabbyfin_i18n::tr;

use crate::item_page::CHILDREN_PAGE;
use crate::playback::PlaybackManager;
use crate::toast::Toast;

/// A playlist as the chooser lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Existing {
    pub id: String,
    pub name: String,
    pub entries: Option<u32>,
}

/// A line of the chooser: an existing playlist, or a new one named by what's typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// `None` for a new playlist, which is made with the typed name.
    pub playlist_id: Option<String>,
    pub name: String,
    /// The playlist's entry count, when the server gave one.
    pub entries: Option<u32>,
}

/// How adding to a playlist went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Added,
    Created,
    AlreadyThere,
}

/// A movie or episode is looked for in the playlist first, since 12.2 would add it a second
/// time. (A series or season adds its episodes; the server sorts those out.)
pub fn checks_duplicate(kind: BaseItemKind) -> bool {
    matches!(kind, BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video)
}

/// The chooser's lines for what's typed: every playlist whose name contains it (ignoring case),
/// then a new playlist named by it unless one already has that name.
pub fn rows(playlists: &[Existing], typed: &str) -> Vec<Row> {
    let typed = typed.trim();
    let needle = typed.to_lowercase();
    let mut rows: Vec<Row> = playlists
        .iter()
        .filter(|playlist| playlist.name.to_lowercase().contains(&needle))
        .map(|playlist| Row {
            playlist_id: Some(playlist.id.clone()),
            name: playlist.name.clone(),
            entries: playlist.entries,
        })
        .collect();
    if !typed.is_empty()
        && !playlists
            .iter()
            .any(|playlist| playlist.name.eq_ignore_ascii_case(typed))
    {
        rows.push(Row {
            playlist_id: None,
            name: typed.to_owned(),
            entries: None,
        });
    }
    rows
}

/// A chooser line's main text.
pub fn row_title(row: &Row) -> String {
    match row.playlist_id {
        Some(_) => row.name.clone(),
        None => tr!("dialog-new-playlist", name = row.name.as_str()),
    }
}

/// A chooser line's entry count.
pub fn entry_detail(entries: u32) -> String {
    // A second, plain argument: Fluent formats a number with the locale's digit grouping, which
    // would add a separator the count never had.
    tr!("dialog-item-count", count = entries, digits = entries.to_string())
}

/// One page of a playlist's entries, with their entry ids for moving and removing.
pub async fn entries_page(
    client: &Client,
    playlist_id: &str,
    page: u32,
) -> jellyfin::Result<(Vec<BaseItemDto>, u32)> {
    let result = client
        .playlist_items_page(playlist_id, &[ItemField::Overview], page.saturating_mul(CHILDREN_PAGE), CHILDREN_PAGE)
        .await?;
    let total = result.total_record_count.max(result.items.len() as u32);
    Ok((result.items, total))
}

/// The user's playlists, by name.
pub async fn load(client: &Client) -> jellyfin::Result<Vec<Existing>> {
    let query = ItemsQuery {
        include_item_types: vec![BaseItemKind::Playlist],
        recursive: true,
        sort_by: vec![ItemSortBy::SortName],
        ..Default::default()
    };
    let result = client.items(&query).await?;
    Ok(result
        .items
        .into_iter()
        .map(|playlist| Existing {
            id: playlist.id,
            name: playlist.name,
            entries: playlist.child_count,
        })
        .collect())
}

/// Adds `item` to the chosen playlist, or makes the playlist and puts the item in it.
pub async fn add(client: &Client, item: &BaseItemDto, choice: &Row) -> jellyfin::Result<(String, Outcome)> {
    let name = if choice.playlist_id.is_none() {
        choice.name.trim().to_owned()
    } else {
        choice.name.clone()
    };
    let ids = [item.id.clone()];
    let Some(playlist_id) = &choice.playlist_id else {
        client.create_playlist(&name, &ids).await?;
        return Ok((name, Outcome::Created));
    };
    if checks_duplicate(item.kind) {
        let entries = client.playlist_items(playlist_id, &[]).await?;
        if entries.items.iter().any(|entry| entry.id == item.id) {
            return Ok((name, Outcome::AlreadyThere));
        }
    }
    client.add_to_playlist(playlist_id, &ids).await?;
    Ok((name, Outcome::Added))
}

/// The toast that says a playlist was made.
pub fn created_toast(name: &str) -> Toast {
    Toast::success(tr!("dialog-created", name = name))
}

/// The toast that says a playlist was deleted.
pub fn deleted_toast(name: &str) -> Toast {
    Toast::success(tr!("dialog-deleted", name = name))
}

/// The toast that says how adding went.
pub fn outcome_toast(name: &str, item: &str, outcome: Outcome) -> Toast {
    match outcome {
        Outcome::Added => Toast::success(tr!("dialog-added", name = name)),
        Outcome::Created => created_toast(name),
        Outcome::AlreadyThere => Toast::info(tr!("dialog-already-there", item = item, name = name)),
    }
}

/// Another user's playlist, shared for viewing only.
pub fn add_error(err: &jellyfin::Error, name: &str) -> CoreError {
    match err {
        jellyfin::Error::Forbidden => CoreError::new("forbidden", "dialog-cant-change").with_arg("name", name),
        err => CoreError::from_jellyfin(err),
    }
}

/// Another user's playlist answers 404 to changes (and 403 to some reads).
pub fn change_error(err: &jellyfin::Error) -> CoreError {
    match err {
        jellyfin::Error::NotFound | jellyfin::Error::Forbidden => {
            CoreError::new("forbidden", "dialog-playlist-forbidden")
        }
        err => CoreError::from_jellyfin(err),
    }
}

/// Deleting someone else's playlist is refused.
pub fn delete_error(err: &jellyfin::Error, name: &str) -> CoreError {
    match err {
        jellyfin::Error::Forbidden => CoreError::new("forbidden", "dialog-delete-forbidden").with_arg("name", name),
        err => CoreError::from_jellyfin(err),
    }
}

pub async fn is_public(client: &Client, playlist_id: &str) -> jellyfin::Result<bool> {
    client.playlist_is_public(playlist_id).await
}

pub async fn update(
    client: &Client,
    playlist_id: &str,
    name: Option<&str>,
    public: Option<bool>,
) -> jellyfin::Result<()> {
    client.update_playlist(playlist_id, name, public).await
}

pub async fn delete(client: &Client, playlist_id: &str) -> jellyfin::Result<()> {
    client.delete_item(playlist_id).await
}

pub async fn create(client: &Client, name: &str, ids: &[String]) -> jellyfin::Result<()> {
    client.create_playlist(name, ids).await.map(|_| ())
}

/// The name a saved queue starts with: its show's, or the playing item's.
pub fn queue_name(item: &BaseItemDto) -> String {
    item.series_name.clone().unwrap_or_else(|| item.name.clone())
}

/// The items a saved queue holds, in order: what's playing, then what's queued.
pub fn queue_items(current: &BaseItemDto, queued: &[BaseItemDto]) -> (String, Vec<String>) {
    let ids = std::iter::once(current)
        .chain(queued)
        .map(|item| item.id.clone())
        .collect();
    (queue_name(current), ids)
}

/// The queue to save while something plays.
pub fn queue_snapshot(playback: &PlaybackManager) -> Option<(String, Vec<String>)> {
    let state = playback.now_playing()?;
    let queued: Vec<BaseItemDto> = playback.queued().cloned().collect();
    Some(queue_items(&state.item, &queued))
}

/// "A playlist of 3 items: what's playing and what's queued."
pub fn queue_subtitle(count: usize) -> String {
    tr!("dialog-save-queue-count", count = count)
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{BaseItemDto, BaseItemKind};

    use super::{
        Existing, Outcome, Row, add_error, change_error, checks_duplicate, delete_error, outcome_toast, queue_items,
        rows,
    };

    fn playlist(id: &str, name: &str, entries: u32) -> Existing {
        Existing {
            id: id.into(),
            name: name.into(),
            entries: Some(entries),
        }
    }

    fn lines(rows: &[Row]) -> Vec<(&str, Option<&str>, Option<u32>)> {
        rows.iter()
            .map(|row| (row.name.as_str(), row.playlist_id.as_deref(), row.entries))
            .collect()
    }

    #[test]
    fn every_playlist_until_something_is_typed() {
        let playlists = [playlist("a", "Action", 3), playlist("b", "Best of", 1)];
        assert_eq!(
            lines(&rows(&playlists, "")),
            [("Action", Some("a"), Some(3)), ("Best of", Some("b"), Some(1))]
        );
    }

    #[test]
    fn typing_filters_without_regard_to_case_and_offers_a_new_one() {
        let playlists = [playlist("a", "Action", 3), playlist("b", "Best of", 1)];
        assert_eq!(
            lines(&rows(&playlists, "  be ")),
            [("Best of", Some("b"), Some(1)), ("be", None, None)]
        );
        assert_eq!(
            lines(&rows(&playlists, "ACT")),
            [("Action", Some("a"), Some(3)), ("ACT", None, None)]
        );
        assert_eq!(lines(&rows(&playlists, "action")), [("Action", Some("a"), Some(3))]);
        assert!(rows(&[], "").is_empty());
    }

    #[test]
    fn only_films_episodes_and_videos_are_checked_for_duplicates() {
        for (kind, checked) in [
            (BaseItemKind::Movie, true),
            (BaseItemKind::Episode, true),
            (BaseItemKind::Video, true),
            (BaseItemKind::Series, false),
            (BaseItemKind::Season, false),
            (BaseItemKind::BoxSet, false),
        ] {
            assert_eq!(checks_duplicate(kind), checked, "{kind:?}");
        }
    }

    #[test]
    fn errors_name_what_could_not_be_changed() {
        let add = add_error(&jellyfin::Error::Forbidden, "Watch later");
        assert_eq!(add.message_id, "dialog-cant-change");
        assert_eq!(add.args.get("name").map(String::as_str), Some("Watch later"));
        let edit = change_error(&jellyfin::Error::NotFound);
        assert_eq!(edit.message_id, "dialog-playlist-forbidden");
        let delete = delete_error(&jellyfin::Error::Forbidden, "Watch later");
        assert_eq!(delete.message_id, "dialog-delete-forbidden");
        let generic = add_error(&jellyfin::Error::Forbidden, "x");
        assert_eq!(generic.code, "forbidden");
    }

    #[test]
    fn toasts_say_how_adding_went() {
        let added = outcome_toast("Watch later", "Film", Outcome::Added);
        assert_eq!(
            (added.kind, added.text.as_str()),
            (crate::toast::Kind::Success, "Added to Watch later.")
        );
        let created = outcome_toast("Watch later", "Film", Outcome::Created);
        assert_eq!(
            (created.kind, created.text.as_str()),
            (crate::toast::Kind::Success, "Made the playlist Watch later.")
        );
        let there = outcome_toast("Watch later", "Film", Outcome::AlreadyThere);
        assert_eq!(
            (there.kind, there.text.as_str()),
            (crate::toast::Kind::Info, "Film is already in Watch later.")
        );
    }

    #[test]
    fn a_queue_is_named_for_its_show_and_lists_the_playing_item_first() {
        let current: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "episode", "Name": "Pilot", "Type": "Episode", "SeriesName": "Show",
        }))
        .expect("an episode");
        let queued: Vec<BaseItemDto> = serde_json::from_value(serde_json::json!([
            {"Id": "next", "Name": "Two", "Type": "Episode"},
            {"Id": "film", "Name": "Film", "Type": "Movie"},
        ]))
        .expect("queued items");
        let (name, ids) = queue_items(&current, &queued);
        assert_eq!(name, "Show");
        assert_eq!(ids, ["episode", "next", "film"]);
        let film: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "film", "Name": "Film", "Type": "Movie",
        }))
        .expect("a film");
        assert_eq!(queue_items(&film, &[]).0, "Film");
    }
}
