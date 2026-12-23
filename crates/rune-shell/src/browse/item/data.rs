//! What an item page's actions offer, over the engine's [`item_page`](tabbyfin_engine::item_page) data.

use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind};
use tabbyfin_engine::item_menu::{can_add_to_playlist, can_search_subtitles, is_playable, resume_point};
pub(super) use tabbyfin_engine::item_page::{
    CHILDREN_PAGE, ItemData, all_children, children_page, load, season_episodes,
};

/// What a button, a card menu or a page's key can do with an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemAction {
    Resume(Ticks),
    PlayFromStart,
    Play,
    Trailer,
    TogglePlayed,
    ToggleFavorite,
    /// Collections and playlists: everything in order, or shuffled.
    PlayAll,
    Shuffle,
    AddToPlaylist,
    SearchSubtitles,
    SyncSubtitles,
    MediaInfo,
    EditPlaylist,
    DeletePlaylist,
    /// Start, cancel, remove or retry the download, by where it stands.
    Download,
    /// Opens the item's menu of its other actions.
    More,
}

/// The buttons under an item's title, in order. A series or season plays its next episode.
pub(super) fn item_actions(item: &BaseItemDto, up_next: Option<&BaseItemDto>, subtitles: bool) -> Vec<ItemAction> {
    let (playable, resume_at) = match up_next {
        Some(episode) => (true, resume_point(episode)),
        None => (is_playable(item), resume_point(item)),
    };
    let mut actions = match (playable, resume_at) {
        _ if matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist) => {
            vec![ItemAction::PlayAll, ItemAction::Shuffle]
        }
        (false, _) => Vec::new(),
        (true, Some(position)) => vec![ItemAction::Resume(position), ItemAction::PlayFromStart],
        (true, None) => vec![ItemAction::Play],
    };
    if item.local_trailer_count.unwrap_or(0) > 0 || !item.remote_trailers.is_empty() {
        actions.push(ItemAction::Trailer);
    }
    actions.push(ItemAction::TogglePlayed);
    actions.push(ItemAction::ToggleFavorite);
    // Offered whatever the download is doing, so the buttons after it keep their places.
    if downloadable(item) {
        actions.push(ItemAction::Download);
    }
    if !more_actions(item, subtitles, false).is_empty() {
        actions.push(ItemAction::More);
    }
    actions
}

/// Whether the item's own Download button is offered: a series or a season downloads its
/// episodes, whatever its own `CanDownload` says.
fn downloadable(item: &BaseItemDto) -> bool {
    match item.kind {
        BaseItemKind::Series | BaseItemKind::Season => true,
        BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video => item.can_download,
        _ => false,
    }
}

/// The hero's actions row: a collection or a playlist has Play all, Shuffle and More, with its
/// Watched and Favorite in More; a show has a film's row.
pub(super) fn hero_actions(item: &BaseItemDto, up_next: Option<&BaseItemDto>, subtitles: bool) -> Vec<ItemAction> {
    let list = matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist);
    let mut actions: Vec<ItemAction> = item_actions(item, up_next, subtitles)
        .into_iter()
        .filter(|action| match action {
            ItemAction::TogglePlayed | ItemAction::ToggleFavorite => !list,
            ItemAction::More => false,
            _ => true,
        })
        .collect();
    if !more_actions(item, subtitles, true).is_empty() {
        actions.push(ItemAction::More);
    }
    actions
}

/// What the More menu offers, in order. `hero` says the page is Spotlight's, whose hero leaves a
/// list's Watched and Favorite to More.
pub(super) fn more_actions(item: &BaseItemDto, subtitles: bool, hero: bool) -> Vec<ItemAction> {
    let mut actions = Vec::new();
    if hero && matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist) {
        actions.push(ItemAction::TogglePlayed);
        actions.push(ItemAction::ToggleFavorite);
    }
    if can_add_to_playlist(item) {
        actions.push(ItemAction::AddToPlaylist);
    }
    if subtitles && can_search_subtitles(item) {
        actions.push(ItemAction::SearchSubtitles);
    }
    if is_playable(item) {
        actions.push(ItemAction::SyncSubtitles);
    }
    if is_playable(item) && !item.media_sources.is_empty() {
        actions.push(ItemAction::MediaInfo);
    }
    if item.kind == BaseItemKind::Playlist {
        actions.push(ItemAction::EditPlaylist);
    }
    if item.kind == BaseItemKind::Playlist && item.can_delete == Some(true) {
        actions.push(ItemAction::DeletePlaylist);
    }
    actions
}
