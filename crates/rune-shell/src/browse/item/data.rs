//! An item page's data and the pure rules for what its actions offer.

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, ItemSortBy, QueryResult};
use jellyfin::{Client, ItemsQuery, Ticks};
use tabbyfin_engine::item_menu::{
    can_add_to_playlist, can_search_subtitles, episodes_of, first_unwatched, is_playable, resume_point,
};

/// How many of a collection's or a playlist's children one page fetches.
pub(super) const CHILDREN_PAGE: u32 = 100;
/// How many items "More like this" shows.
pub(super) const SIMILAR_LIMIT: u32 = 12;
const CARD_FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];
const FIELDS: &[ItemField] = &[
    ItemField::Overview,
    ItemField::Genres,
    ItemField::MediaSources,
    ItemField::People,
    ItemField::Studios,
    ItemField::Tags,
    ItemField::Taglines,
    ItemField::RemoteTrailers,
    ItemField::CanDelete,
    ItemField::CanDownload,
    ItemField::Chapters,
];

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

/// What the page loads for an item: the item itself, what's under it, and the shelves below.
#[derive(Debug, Default)]
pub(super) struct ItemData {
    pub item: BaseItemDto,
    /// Seasons of a series, episodes of a season.
    pub children: Vec<BaseItemDto>,
    /// A collection's or a playlist's paginated children.
    pub children_paged: Option<PagedChildren>,
    /// Local trailers, then featurettes and other special features.
    pub extras: Vec<BaseItemDto>,
    /// "More like this".
    pub similar: Vec<BaseItemDto>,
    /// The episode a series' or season's Play starts.
    pub up_next: Option<BaseItemDto>,
    /// A season's series, whose picture, logo and facts its page leads with.
    pub series: Option<BaseItemDto>,
    /// A season page's series' seasons, the line under its hero.
    pub seasons: Vec<BaseItemDto>,
    /// A series' open season episodes, loaded with the page so it draws whole.
    pub preloaded: Option<(String, String, Vec<BaseItemDto>)>,
}

/// A paged list of children: a slot per child, the loaded ones filled, so the cursor's positions
/// and the rows' keys don't shift as a page arrives.
#[derive(Clone, Debug)]
pub(super) struct PagedChildren {
    pub slots: Vec<Option<BaseItemDto>>,
    pub total: usize,
}

impl PagedChildren {
    /// `total` slots, the first page's entries in them. A server that under-reports its count
    /// still shows what came.
    pub fn first_page(result: QueryResult<BaseItemDto>) -> Self {
        let total = (result.total_record_count as usize).max(result.items.len());
        let mut slots = vec![None; total];
        for (slot, item) in slots.iter_mut().zip(result.items) {
            *slot = Some(item);
        }
        Self { slots, total }
    }

    /// Whether any slot past `from` on is still waiting for its page.
    pub fn missing_after(&self, from: usize) -> bool {
        let end = self.total.min(self.slots.len());
        self.slots
            .get(from..end)
            .is_some_and(|tail| tail.iter().any(|slot| slot.is_none()))
    }
}

impl ItemData {
    /// The show a page leads with: a season's series, or the item itself.
    pub fn series_item(&self) -> &BaseItemDto {
        self.series.as_ref().unwrap_or(&self.item)
    }

    /// A show's seasons: a series' own children, or the ones a season's page loaded for it.
    pub fn seasons(&self) -> &[BaseItemDto] {
        match self.item.kind {
            BaseItemKind::Series => &self.children,
            _ => &self.seasons,
        }
    }

    /// The child at `index`, when it has loaded.
    pub fn child_at(&self, index: usize) -> Option<&BaseItemDto> {
        match &self.children_paged {
            Some(paged) => paged.slots.get(index).and_then(|slot| slot.as_ref()),
            None => self.children.get(index),
        }
    }

    /// How many children the item has, counting the ones whose pages haven't loaded.
    pub fn children_total(&self) -> usize {
        match &self.children_paged {
            Some(paged) => paged.total,
            None => self.children.len(),
        }
    }

    /// The children that have loaded, in order.
    pub fn loaded_children(&self) -> Vec<&BaseItemDto> {
        match &self.children_paged {
            Some(paged) => paged.slots.iter().flatten().collect(),
            None => self.children.iter().collect(),
        }
    }
}

async fn collection_items_page(
    client: &Client,
    collection_id: &str,
    fields: &[ItemField],
    start_index: u32,
    limit: u32,
) -> jellyfin::Result<QueryResult<BaseItemDto>> {
    let query = ItemsQuery {
        parent_id: Some(collection_id.to_owned()),
        sort_by: vec![ItemSortBy::PremiereDate, ItemSortBy::SortName],
        fields: fields.to_vec(),
        start_index: Some(start_index),
        limit: Some(limit),
        ..Default::default()
    };
    client.items(&query).await
}

/// Page `page` of a collection's or a playlist's children, in the whole list's order.
pub(super) async fn children_page(
    client: &Client,
    kind: BaseItemKind,
    id: &str,
    page: usize,
) -> jellyfin::Result<Vec<BaseItemDto>> {
    let start = (page as u32) * CHILDREN_PAGE;
    let result = match kind {
        BaseItemKind::BoxSet => collection_items_page(client, id, CARD_FIELDS, start, CHILDREN_PAGE).await?,
        BaseItemKind::Playlist => {
            client
                .playlist_items_page(id, &[ItemField::Overview], start, CHILDREN_PAGE)
                .await?
        }
        _ => return Ok(Vec::new()),
    };
    Ok(result.items)
}

/// Every child of a collection or playlist from `start` on: what a *Play all* (or a *Play from
/// here* past the loaded pages) plays.
pub(super) async fn all_children(
    client: &Client,
    kind: BaseItemKind,
    id: &str,
    start: usize,
) -> jellyfin::Result<Vec<BaseItemDto>> {
    let mut out = Vec::new();
    let mut at = start;
    loop {
        let result = match kind {
            BaseItemKind::BoxSet => collection_items_page(client, id, CARD_FIELDS, at as u32, CHILDREN_PAGE).await?,
            BaseItemKind::Playlist => {
                client
                    .playlist_items_page(id, &[ItemField::Overview], at as u32, CHILDREN_PAGE)
                    .await?
            }
            _ => return Ok(out),
        };
        let came = result.items.len();
        out.extend(result.items);
        if came < CHILDREN_PAGE as usize {
            return Ok(out);
        }
        at += came;
    }
}

/// A season's own episodes. Jellyfin also lists specials airing within the season among them;
/// those belong to the Specials season.
pub(super) async fn season_episodes(
    client: &Client,
    series_id: &str,
    season_id: &str,
) -> jellyfin::Result<Vec<BaseItemDto>> {
    let episodes = client
        .episodes(
            series_id,
            Some(season_id),
            &[ItemField::Overview, ItemField::CanDownload],
        )
        .await?;
    Ok(own_episodes(episodes.items, season_id))
}

/// `episodes` without those of another season (an episode that names no season stays).
pub(super) fn own_episodes(mut episodes: Vec<BaseItemDto>, season_id: &str) -> Vec<BaseItemDto> {
    episodes.retain(|episode| episode.season_id.as_deref().is_none_or(|id| id == season_id));
    episodes
}

async fn up_next(client: &Client, item: &BaseItemDto, children: &[BaseItemDto]) -> Option<BaseItemDto> {
    match item.kind {
        BaseItemKind::Season => first_unwatched(children).cloned(),
        BaseItemKind::Series => episodes_of(client, item)
            .await
            .inspect_err(|err| tracing::warn!("couldn't load the series' episodes: {err}"))
            .ok()
            .and_then(|episodes| first_unwatched(&episodes).cloned()),
        _ => None,
    }
}

async fn extras(client: &Client, item: &BaseItemDto) -> Vec<BaseItemDto> {
    let count = |count: Option<u32>| count.unwrap_or(0) > 0;
    let trailers = match count(item.local_trailer_count) {
        true => client
            .local_trailers(&item.id)
            .await
            .inspect_err(|err| tracing::warn!("couldn't load trailers: {err}"))
            .unwrap_or_default(),
        false => Vec::new(),
    };
    let features = match count(item.special_feature_count) {
        true => client
            .special_features(&item.id)
            .await
            .inspect_err(|err| tracing::warn!("couldn't load extras: {err}"))
            .unwrap_or_default(),
        false => Vec::new(),
    };
    trailers.into_iter().chain(features).collect()
}

async fn similar(client: &Client, item: &BaseItemDto) -> Vec<BaseItemDto> {
    if !matches!(item.kind, BaseItemKind::Movie | BaseItemKind::Series) {
        return Vec::new();
    }
    client
        .similar(&item.id, SIMILAR_LIMIT, &[ItemField::PrimaryImageAspectRatio])
        .await
        .map(|result| result.items)
        .inspect_err(|err| tracing::warn!("couldn't load similar items: {err}"))
        .unwrap_or_default()
}

/// Loads the item, its children (or first page of them), its extras, what's like it, the next
/// episode to play and, for a season, its series and seasons.
pub(super) async fn load(client: Client, item_id: String) -> jellyfin::Result<ItemData> {
    let item = client.item(&item_id, FIELDS).await?;
    let (mut children, mut children_paged) = (Vec::new(), None);
    match item.kind {
        BaseItemKind::Series => children = client.seasons(&item.id, &[]).await?.items,
        BaseItemKind::Season => {
            let series_id = item.series_id.as_deref().unwrap_or_default();
            children = season_episodes(&client, series_id, &item.id).await?;
        }
        BaseItemKind::BoxSet => {
            children_paged = Some(PagedChildren::first_page(
                collection_items_page(&client, &item.id, CARD_FIELDS, 0, CHILDREN_PAGE).await?,
            ));
        }
        BaseItemKind::Playlist => {
            children_paged = Some(PagedChildren::first_page(
                client
                    .playlist_items_page(&item.id, &[ItemField::Overview], 0, CHILDREN_PAGE)
                    .await?,
            ));
        }
        _ => {}
    }
    let next = up_next(&client, &item, &children).await;
    let extras = extras(&client, &item).await;
    let similar = similar(&client, &item).await;
    let preloaded = match item.kind {
        BaseItemKind::Series => {
            let open = next
                .as_ref()
                .and_then(|episode| episode.season_id.as_deref())
                .and_then(|id| children.iter().find(|season| season.id == id))
                .or_else(|| children.first());
            match open {
                Some(season) => {
                    let episodes = season_episodes(&client, &item.id, &season.id).await?;
                    Some((season.id.clone(), season.name.clone(), episodes))
                }
                None => None,
            }
        }
        _ => None,
    };
    let (series, seasons) = match item.kind {
        BaseItemKind::Season => match item.series_id.clone() {
            Some(series_id) => {
                let series = client
                    .item(
                        &series_id,
                        &[
                            ItemField::Overview,
                            ItemField::Genres,
                            ItemField::Studios,
                            ItemField::Taglines,
                        ],
                    )
                    .await
                    .inspect_err(|err| tracing::warn!("couldn't load a season's series: {err}"))
                    .ok();
                let seasons = client
                    .seasons(&series_id, &[])
                    .await
                    .inspect_err(|err| tracing::warn!("couldn't load a season's series' seasons: {err}"))
                    .map(|result| result.items)
                    .unwrap_or_default();
                (series, seasons)
            }
            None => (None, Vec::new()),
        },
        _ => (None, Vec::new()),
    };
    Ok(ItemData {
        item,
        children,
        children_paged,
        extras,
        similar,
        up_next: next,
        series,
        seasons,
        preloaded,
    })
}
