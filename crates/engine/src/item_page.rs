//! What an item's page shows, and the requests that fetch it.
//!
//! Every shell's item page is the same data: the item, what's in it, what's next to play and
//! what's like it. Shells own the layout and when to load again.

use std::time::{Duration, SystemTime};

use jellyfin::models::{
    BaseItemDto, BaseItemKind, ItemField, ItemSortBy, MediaSourceInfo, MediaStream, MediaStreamType, QueryResult,
};
use jellyfin::{Client, ItemsQuery, Ticks};
use tabbyfin_core::item_menu::{
    can_add_to_playlist, can_search_subtitles, first_unwatched, is_playable, is_played, progress, resume_point,
};

use crate::i18n::{self, item_text, tr};
use crate::item_menu::episodes_of;

/// How many of a collection's or a playlist's children one page fetches.
pub const CHILDREN_PAGE: u32 = 100;
/// How many items "More like this" shows.
pub const SIMILAR_LIMIT: u32 = 12;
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

/// What the page loads for an item: the item itself, what's under it, and the shelves below.
#[derive(Debug, Default)]
pub struct ItemData {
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
pub struct PagedChildren {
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
pub async fn children_page(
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
pub async fn all_children(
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
pub async fn season_episodes(client: &Client, series_id: &str, season_id: &str) -> jellyfin::Result<Vec<BaseItemDto>> {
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
pub fn own_episodes(mut episodes: Vec<BaseItemDto>, season_id: &str) -> Vec<BaseItemDto> {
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
pub async fn load(client: Client, item_id: String) -> jellyfin::Result<ItemData> {
    let item = client.item(&item_id, FIELDS).await?;
    let (mut children, mut children_paged) = (Vec::new(), None);
    match item.kind {
        BaseItemKind::Series => children = client.seasons(&item.id, &[ItemField::ChildCount]).await?.items,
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
    let mut next = up_next(&client, &item, &children).await;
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
    // The next episode comes from a list of them all, which goes without their overviews.
    if let (Some(next), Some((_, _, episodes))) = (&mut next, &preloaded)
        && next.overview.is_none()
        && let Some(episode) = episodes.iter().find(|episode| episode.id == next.id)
    {
        next.overview.clone_from(&episode.overview);
    }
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
                    .seasons(&series_id, &[ItemField::ChildCount])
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

/// What a version is called in a picker: its own name, or its place in the list.
pub fn version_label(source: &MediaSourceInfo, index: usize) -> String {
    source
        .name
        .clone()
        .unwrap_or_else(|| tr!("item-version-number", number = (index + 1)))
}

/// The meta line's parts before the star and the genres: the year, the runtime (unless the
/// line is a show's plain one) and the age rating. A phone's episode names its label in the
/// title, so it leaves it out here.
pub fn meta_parts(item: &BaseItemDto, runtime: Option<Ticks>, plain: bool) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    if let Some(ticks) = runtime.filter(|ticks| ticks.0 > 0).filter(|_| !plain) {
        parts.push(item_text::runtime_text(ticks));
    }
    if let Some(rating) = item.official_rating.as_deref().filter(|rating| !rating.is_empty()) {
        parts.push(rating.to_owned());
    }
    parts
}

/// A show's meta line tail: how many seasons it has. Its genres are under its synopsis.
pub fn series_tail(seasons: usize) -> String {
    match seasons {
        0 => String::new(),
        _ => tr!("item-season-count", count = seasons),
    }
}

/// "7 films" when everything in it is a film, "7 items" otherwise.
fn count_line(children: &[&BaseItemDto], total: usize) -> String {
    let films = children.iter().all(|child| child.kind == BaseItemKind::Movie);
    match films {
        true => tr!("item-film-count", count = total),
        false => tr!("library-item-count", count = total),
    }
}

/// What the items run for together, `15h 40m`.
fn total_runtime(items: &[&BaseItemDto]) -> Option<String> {
    let total: i64 = items
        .iter()
        .filter_map(|item| item.run_time_ticks)
        .map(|ticks| ticks.0.max(0))
        .sum();
    (total > 0).then(|| item_text::runtime_text(Ticks(total)))
}

/// A collection's line: `7 films · 1993–2023 · 15h 40m`. The count is the whole list; the
/// years and runtime come from the entries loaded so far.
pub fn collection_meta(loaded: &[&BaseItemDto], total: usize) -> String {
    let mut parts = vec![count_line(loaded, total)];
    let years: Vec<i32> = loaded.iter().filter_map(|child| child.production_year).collect();
    match (years.iter().min(), years.iter().max()) {
        (Some(first), Some(last)) if first == last => parts.push(first.to_string()),
        (Some(first), Some(last)) => parts.push(format!("{first}–{last}")),
        _ => {}
    }
    if let Some(total) = total_runtime(loaded) {
        parts.push(total);
    }
    parts.join(" · ")
}

/// A playlist's line: `5 films · 10h 25m`.
pub fn playlist_meta(loaded: &[&BaseItemDto], total: usize) -> String {
    let mut parts = vec![count_line(loaded, total)];
    if let Some(total) = total_runtime(loaded) {
        parts.push(total);
    }
    parts.join(" · ")
}

/// A season's facts: `2026 · 19 episodes · 1 under way, 18 to watch` and how far it's been
/// watched. `episodes` are its own; an empty list means it has none.
pub struct SeasonFacts {
    pub line: String,
    pub progress: Option<f32>,
}

pub fn season_facts(
    season: &BaseItemDto,
    episodes: &[BaseItemDto],
    series_year: Option<i32>,
    with_runtime: bool,
) -> SeasonFacts {
    let year = episodes
        .iter()
        .filter_map(|episode| episode.production_year)
        .max()
        .or(season.production_year)
        .or(series_year);
    let count = episodes.len();
    let total: i64 = episodes
        .iter()
        .filter_map(|episode| episode.run_time_ticks)
        .map(|ticks| ticks.0.max(0))
        .sum();
    let under_way = episodes.iter().filter(|episode| progress(episode).is_some()).count();
    let to_watch = match episodes.is_empty() {
        true => None,
        false => Some(
            episodes
                .iter()
                .filter(|episode| !is_played(episode) && progress(episode).is_none())
                .count(),
        ),
    };
    let fraction = match episodes.is_empty() {
        true => None,
        false => {
            let played = episodes.iter().filter(|episode| is_played(episode)).count() as f32;
            let partial: f32 = episodes.iter().filter_map(progress).sum();
            Some(((played + partial) / episodes.len() as f32).clamp(0., 1.))
        }
    };
    let mut parts = Vec::new();
    if let Some(year) = year {
        parts.push(year.to_string());
    }
    parts.push(tr!("item-episode-count", count = count));
    if with_runtime && total > 0 {
        parts.push(item_text::runtime_text(Ticks(total)));
    }
    let mut watching = Vec::new();
    if under_way > 0 {
        watching.push(tr!("item-under-way", count = under_way));
    }
    match to_watch {
        Some(0) if watching.is_empty() => watching.push(tr!("item-watched")),
        Some(0) => {}
        Some(left) => watching.push(tr!("item-to-watch", count = left)),
        None => {}
    }
    if !watching.is_empty() {
        parts.push(watching.join(", "));
    }
    SeasonFacts {
        line: parts.join(" · "),
        progress: fraction,
    }
}

/// A phone episode card's title: its number and name, or the name where Jellyfin only
/// numbered it "Episode 3".
pub fn episode_title(episode: &BaseItemDto) -> String {
    match episode.index_number {
        Some(number) if !item_text::is_placeholder_episode_name(&episode.name) => {
            format!("{number}. {}", episode.name)
        }
        _ => episode.name.clone(),
    }
}

/// An episode's own name in a page's heading: `S4:E1 · Name`, or the name where it has no
/// numbering.
pub fn episode_heading(item: &BaseItemDto) -> String {
    if item.kind != BaseItemKind::Episode {
        return item.name.clone();
    }
    let label = item_text::episode_label(item);
    if label.is_empty() {
        item.name.clone()
    } else {
        format!("{label} · {}", item.name)
    }
}

/// What an episode card says at its right: what's left when it's the next one and partway
/// through, otherwise its length.
pub fn episode_length(episode: &BaseItemDto, next: bool) -> Option<String> {
    (next && resume_point(episode).is_some())
        .then(|| item_text::time_left(episode, episode.run_time_ticks))
        .flatten()
        .or_else(|| episode.run_time_ticks.map(item_text::runtime_text))
}

/// A playlist row's heading and the line under it, on a phone: an episode's number and name
/// over its runtime; a film's name over its year and runtime.
pub fn playlist_row_text(item: &BaseItemDto) -> (String, String) {
    let is_episode = item.kind == BaseItemKind::Episode;
    let heading = match is_episode {
        true => episode_title(item),
        false => item.name.clone(),
    };
    let detail = [
        item.production_year
            .filter(|_| !is_episode)
            .map(|year| year.to_string()),
        item.run_time_ticks.map(item_text::runtime_text),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    (heading, detail)
}

/// What the More sheet's header says at its right: `1995 · 2h 50m`, a show's year and
/// seasons (one season says nothing extra).
pub fn sheet_detail(item: &BaseItemDto, seasons: usize, runtime: Option<Ticks>) -> String {
    let mut parts = Vec::new();
    if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    match item.kind {
        BaseItemKind::Series | BaseItemKind::Season => {
            if seasons > 1 {
                parts.push(tr!("item-season-count", count = seasons));
            }
        }
        _ => {
            if let Some(ticks) = runtime.filter(|ticks| ticks.0 > 0) {
                parts.push(item_text::runtime_text(ticks));
            }
        }
    }
    parts.join(" · ")
}

/// What an item page's one main button plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimaryAction {
    Resume(Ticks),
    Play,
    PlayAll,
}

/// The item page's one main button: Play or Resume (a show's is its next episode), or Play all
/// for a collection or a playlist. None when there's nothing to play.
pub fn primary_action(item: &BaseItemDto, up_next: Option<&BaseItemDto>) -> Option<PrimaryAction> {
    if matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist) {
        return Some(PrimaryAction::PlayAll);
    }
    let (playable, resume_at) = match up_next {
        Some(episode) => (true, resume_point(episode)),
        None => (is_playable(item), resume_point(item)),
    };
    match (playable, resume_at) {
        (false, _) => None,
        (true, Some(position)) => Some(PrimaryAction::Resume(position)),
        (true, None) => Some(PrimaryAction::Play),
    }
}

/// The main button's label: Resume S4:E1 (or Play S4:E1) for a show's next episode or an
/// episode with numbering, Play all for a list.
pub fn primary_label(item: &BaseItemDto, up_next: Option<&BaseItemDto>, action: PrimaryAction) -> String {
    if action == PrimaryAction::PlayAll {
        return tr!("item-play-all");
    }
    let episode = match item.kind {
        BaseItemKind::Episode => Some(item_text::episode_label(item)).filter(|label| !label.is_empty()),
        _ => up_next.map(item_text::episode_label).filter(|label| !label.is_empty()),
    };
    match (action, episode) {
        (PrimaryAction::Resume(_), Some(episode)) => tr!("item-resume-episode", episode = episode.as_str()),
        (PrimaryAction::Resume(_), None) => tr!("item-resume"),
        (PrimaryAction::Play, Some(episode)) => tr!("item-play-episode", episode = episode.as_str()),
        (PrimaryAction::Play, None) => tr!("item-play"),
        (PrimaryAction::PlayAll, _) => tr!("item-play-all"),
    }
}

/// When the item will be over if it's started now, from what's left of it after its resume
/// point.
pub fn ends_at(item: &BaseItemDto, runtime: Option<Ticks>, now: SystemTime) -> Option<SystemTime> {
    let runtime = runtime.filter(|ticks| ticks.0 > 0)?;
    let position = item
        .user_data
        .as_ref()
        .map_or(Ticks(0), |data| data.playback_position_ticks.min(Ticks(runtime.0)));
    let left = Duration::from(Ticks((runtime.0 - position.0).max(0)));
    Some(now + left)
}

/// What the main button says at its right: what's left (Resume) and/or when it will end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactNote {
    pub left: Option<String>,
    pub ends_at: Option<SystemTime>,
}

/// The phone main button's note. A show's Resume says only what's left, its Play when it will
/// end; a film's Resume says both (`1h 2m left · ends 22:24`), its Play only when it ends.
pub fn compact_note(
    item: &BaseItemDto,
    up_next: Option<&BaseItemDto>,
    action: Option<PrimaryAction>,
    runtime: Option<Ticks>,
    now: SystemTime,
) -> CompactNote {
    let Some(action) = action.filter(|action| *action != PrimaryAction::PlayAll) else {
        return CompactNote::default();
    };
    let show = matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season);
    let target = up_next.unwrap_or(item);
    match action {
        PrimaryAction::Resume(_) => {
            let left = item_text::time_left(target, runtime);
            let ends = ends_at(target, runtime, now);
            CompactNote {
                left,
                ends_at: if show { None } else { ends },
            }
        }
        PrimaryAction::Play => CompactNote {
            left: None,
            ends_at: ends_at(target, runtime, now),
        },
        PrimaryAction::PlayAll => CompactNote::default(),
    }
}

/// Whether the item's own Download button is offered: a series or a season downloads its
/// episodes, whatever its own CanDownload says.
pub fn downloadable(item: &BaseItemDto) -> bool {
    match item.kind {
        BaseItemKind::Series | BaseItemKind::Season => true,
        BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video => item.can_download,
        _ => false,
    }
}

/// What the phone More sheet offers, in its three groups and its versions; the page lays the
/// rows out in the sheet's order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SheetActions {
    pub from_start: bool,
    pub shuffle: bool,
    pub trailer: bool,
    pub toggle_played: bool,
    pub toggle_favorite: bool,
    pub add_to_playlist: bool,
    pub edit_playlist: bool,
    pub delete_playlist: bool,
    pub download: bool,
    pub search_subtitles: bool,
    pub sync_subtitles: bool,
    pub media_info: bool,
    pub versions: bool,
}

pub fn sheet_actions(item: &BaseItemDto, up_next: Option<&BaseItemDto>, subtitles: bool) -> SheetActions {
    let list = matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist);
    let (playable, resume_at) = match up_next {
        Some(episode) => (true, resume_point(episode)),
        None => (is_playable(item), resume_point(item)),
    };
    SheetActions {
        from_start: !list && playable && resume_at.is_some(),
        shuffle: list,
        trailer: item.local_trailer_count.unwrap_or(0) > 0 || !item.remote_trailers.is_empty(),
        toggle_played: true,
        toggle_favorite: true,
        add_to_playlist: can_add_to_playlist(item),
        edit_playlist: item.kind == BaseItemKind::Playlist,
        delete_playlist: item.kind == BaseItemKind::Playlist && item.can_delete == Some(true),
        download: downloadable(item),
        search_subtitles: subtitles && can_search_subtitles(item),
        sync_subtitles: is_playable(item),
        media_info: is_playable(item) && !item.media_sources.is_empty(),
        versions: item.media_sources.len() > 1,
    }
}

/// The chapters worth a shelf: a playable item's, when it has more than one.
pub fn chapters(item: &BaseItemDto) -> &[jellyfin::models::ChapterInfo] {
    let playable = matches!(
        item.kind,
        BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video
    );
    if playable && item.chapters.len() > 1 {
        &item.chapters
    } else {
        &[]
    }
}

/// *Media info*'s sections for a version: Video, Audio, Subtitles and File, each with its
/// finished lines; sections with nothing to say are left out.
pub struct MediaInfo {
    pub subtitle: String,
    pub sections: Vec<(String, Vec<String>)>,
}

pub fn media_info(name: &str, source: &MediaSourceInfo) -> MediaInfo {
    // A version's name has the item's in it, or is what tells it from the others.
    let version = source.name.as_deref().filter(|version| !version.is_empty());
    MediaInfo {
        subtitle: version.unwrap_or(name).to_owned(),
        sections: media_sections(source),
    }
}

fn media_sections(source: &MediaSourceInfo) -> Vec<(String, Vec<String>)> {
    let of = |kind: MediaStreamType, line: fn(&MediaStream) -> String| -> Vec<String> {
        source
            .media_streams
            .iter()
            .filter(|stream| stream.kind == kind)
            .map(line)
            .collect()
    };
    let file = file_line(source);
    [
        (tr!("media-info-video"), of(MediaStreamType::Video, video_line)),
        (tr!("media-info-audio"), of(MediaStreamType::Audio, audio_line)),
        (tr!("media-info-subtitles"), subtitle_lines(source)),
        (tr!("media-info-file"), file.into_iter().collect()),
    ]
    .into_iter()
    .filter(|(_, lines)| !lines.is_empty())
    .collect()
}

/// `1080p · H264 · SDR · 23.976 fps · 8.2 Mb/s`.
fn video_line(stream: &MediaStream) -> String {
    let mut parts = Vec::new();
    if let Some(resolution) = resolution(stream) {
        parts.push(resolution);
    }
    parts.extend(codec(stream));
    if let Some(range) = stream.video_range_type.as_deref().filter(|range| !range.is_empty()) {
        parts.push(range.to_owned());
    }
    if let Some(rate) = stream
        .real_frame_rate
        .or(stream.average_frame_rate)
        .filter(|rate| *rate > 0.)
    {
        let rate = format!("{rate:.3}");
        let rate = rate.trim_end_matches('0').trim_end_matches('.');
        parts.push(format!("{} fps", i18n::decimal(rate)));
    }
    parts.extend(stream.bit_rate.and_then(bitrate));
    parts.join(" · ")
}

/// `English · 5.1 · AC3 · 640 kb/s · Default`.
fn audio_line(stream: &MediaStream) -> String {
    let mut parts = Vec::new();
    parts.extend(language(stream));
    if let Some(layout) = stream.channel_layout.as_deref().filter(|layout| !layout.is_empty()) {
        parts.push(layout.to_owned());
    } else if let Some(channels) = stream.channels {
        parts.push(tr!("media-info-channels", count = channels));
    }
    parts.extend(codec(stream));
    parts.extend(stream.bit_rate.and_then(bitrate));
    parts.extend(flags(stream));
    if parts.is_empty() {
        parts.push(tr!("player-track-number", index = stream.index));
    }
    parts.join(" · ")
}

/// Subtitle tracks of the same format and flags on one line: `Portuguese · SRT · Forced ·
/// External` for one, `English ×2, Bulgarian · SRT` for several.
fn subtitle_lines(source: &MediaSourceInfo) -> Vec<String> {
    let mut groups: Vec<(String, Vec<(String, usize)>)> = Vec::new();
    for stream in source
        .media_streams
        .iter()
        .filter(|stream| stream.kind == MediaStreamType::Subtitle)
    {
        let tail = codec(stream)
            .into_iter()
            .chain(flags(stream))
            .collect::<Vec<_>>()
            .join(" · ");
        let name = language(stream).unwrap_or_else(|| tr!("player-track-number", index = stream.index));
        let index = match groups.iter().position(|(other, _)| *other == tail) {
            Some(index) => index,
            None => {
                groups.push((tail, Vec::new()));
                groups.len() - 1
            }
        };
        let names = &mut groups[index].1;
        match names.iter_mut().find(|(other, _)| *other == name) {
            Some((_, count)) => *count += 1,
            None => names.push((name, 1)),
        }
    }
    groups
        .into_iter()
        .map(|(tail, names)| {
            let names = names
                .into_iter()
                .map(|(name, count)| if count > 1 { format!("{name} ×{count}") } else { name })
                .collect::<Vec<_>>()
                .join(", ");
            if tail.is_empty() {
                names
            } else {
                format!("{names} · {tail}")
            }
        })
        .collect()
}

fn subtitle_codec(codec: &str) -> &str {
    match codec {
        "subrip" => "srt",
        "hdmv_pgs_subtitle" | "pgssub" => "pgs",
        "dvd_subtitle" | "dvdsub" => "vobsub",
        "webvtt" => "vtt",
        "mov_text" => "tx3g",
        other => other,
    }
}

/// `MKV · 6.1 GB · 9.1 Mb/s`, or None when the server says none of it.
fn file_line(source: &MediaSourceInfo) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(container) = source.container.as_deref().filter(|container| !container.is_empty()) {
        parts.push(container.split(',').next().unwrap_or(container).to_uppercase());
    }
    if let Some(size) = source.size.filter(|size| *size > 0) {
        parts.push(crate::downloads::bytes(size as u64));
    }
    parts.extend(source.bitrate.and_then(bitrate));
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn language(stream: &MediaStream) -> Option<String> {
    stream
        .language
        .as_deref()
        .filter(|code| !code.is_empty() && !code.eq_ignore_ascii_case("und"))
        .map(language_name)
        .or_else(|| stream.title.clone().filter(|title| !title.is_empty()))
}

fn codec(stream: &MediaStream) -> Option<String> {
    stream
        .codec
        .as_deref()
        .filter(|codec| !codec.is_empty())
        .map(|codec| subtitle_codec(&codec.to_ascii_lowercase()).to_uppercase())
}

fn flags(stream: &MediaStream) -> Vec<String> {
    let mut flags = Vec::new();
    if stream.is_default {
        flags.push(tr!("media-info-default"));
    }
    if stream.is_forced {
        flags.push(tr!("media-info-forced"));
    }
    if stream.is_external {
        flags.push(tr!("media-info-external"));
    }
    flags
}

fn resolution(stream: &MediaStream) -> Option<String> {
    let (width, height) = (stream.width.unwrap_or(0), stream.height.unwrap_or(0));
    let lines = match (width, height) {
        (0, 0) => return None,
        (w, _) if w >= 3800 => 2160,
        (w, _) if w >= 2500 => 1440,
        (w, _) if w >= 1900 => 1080,
        (w, _) if w >= 1200 => 720,
        (_, h) => h,
    };
    let scan = if stream.is_interlaced { "i" } else { "p" };
    Some(format!("{lines}{scan}"))
}

fn bitrate(bits: i64) -> Option<String> {
    match bits {
        ..=0 => None,
        1_000_000.. => Some(format!(
            "{} Mb/s",
            i18n::decimal(format!("{:.1}", bits as f64 / 1_000_000.))
        )),
        _ => Some(format!("{} kb/s", (bits as f64 / 1000.).round())),
    }
}

/// A stream language code in its own name: `eng` is English, `pt-br` Brazilian Portuguese,
/// and a code this doesn't know is upper-cased.
pub fn language_name(code: &str) -> String {
    match code.to_ascii_lowercase().as_str() {
        "eng" | "en" | "en-us" | "en-gb" => "English",
        "spa" | "es" | "es-es" => "Spanish",
        "por" | "pt" => "Portuguese",
        "pt-br" => "Brazilian Portuguese",
        "fra" | "fre" | "fr" => "French",
        "deu" | "ger" | "de" => "German",
        "ita" | "it" => "Italian",
        "jpn" | "ja" => "Japanese",
        "kor" | "ko" => "Korean",
        "zho" | "chi" | "zh" => "Chinese",
        "rus" | "ru" => "Russian",
        "nld" | "dut" | "nl" => "Dutch",
        "swe" | "sv" => "Swedish",
        "nor" | "no" => "Norwegian",
        "dan" | "da" => "Danish",
        "fin" | "fi" => "Finnish",
        "pol" | "pl" => "Polish",
        "tur" | "tr" => "Turkish",
        "ara" | "ar" => "Arabic",
        "hin" | "hi" => "Hindi",
        "heb" | "he" => "Hebrew",
        "ell" | "gre" | "el" => "Greek",
        "ces" | "cze" | "cs" => "Czech",
        "hun" | "hu" => "Hungarian",
        "ron" | "rum" | "ro" => "Romanian",
        "ukr" | "uk" => "Ukrainian",
        "cat" | "ca" => "Catalan",
        "glg" | "gl" => "Galician",
        "eus" | "baq" | "eu" => "Basque",
        "bul" | "bg" => "Bulgarian",
        "hrv" | "scr" | "hr" => "Croatian",
        "srp" | "scc" | "sr" => "Serbian",
        "slk" | "slo" | "sk" => "Slovak",
        "slv" | "sl" => "Slovenian",
        "est" | "et" => "Estonian",
        "lav" | "lv" => "Latvian",
        "lit" | "lt" => "Lithuanian",
        "isl" | "ice" | "is" => "Icelandic",
        "ind" | "id" => "Indonesian",
        "msa" | "may" | "ms" => "Malay",
        "tha" | "th" => "Thai",
        "vie" | "vi" => "Vietnamese",
        "fil" | "tl" | "tgl" => "Filipino",
        "fas" | "per" | "fa" => "Persian",
        "ben" | "bn" => "Bengali",
        "tam" | "ta" => "Tamil",
        "tel" | "te" => "Telugu",
        other => return other.to_uppercase(),
    }
    .to_owned()
}

#[cfg(test)]
mod header_tests {
    use std::time::{Duration, UNIX_EPOCH};

    use jellyfin::Ticks;
    use jellyfin::models::{BaseItemDto, MediaSourceInfo};

    use super::{
        PrimaryAction, SheetActions, collection_meta, compact_note, episode_heading, episode_length, episode_title,
        media_info, meta_parts, playlist_meta, primary_action, primary_label, season_facts, sheet_actions,
        version_label,
    };

    fn item(value: serde_json::Value) -> BaseItemDto {
        serde_json::from_value(value).expect("an item")
    }

    fn episode(
        id: &str,
        number: i32,
        season: i32,
        played: bool,
        position: i64,
        percentage: Option<f64>,
    ) -> BaseItemDto {
        item(serde_json::json!({
            "Id": id, "Name": format!("Episode {id}"), "Type": "Episode",
            "ParentIndexNumber": season, "IndexNumber": number,
            "RunTimeTicks": 36_000_000_000_i64,
            "UserData": {
                "Played": played,
                "PlaybackPositionTicks": position,
                "PlayedPercentage": percentage,
            },
        }))
    }

    #[test]
    fn season_facts_say_the_year_count_and_watching() {
        let season =
            item(serde_json::json!({ "Id": "s", "Name": "Season 1", "Type": "Season", "ProductionYear": 2026 }));
        let watched = episode("a", 1, 1, true, 0, Some(100.));
        let started = episode("b", 2, 1, false, 18_000_000_000, Some(50.));
        let fresh = episode("c", 3, 1, false, 0, None);
        let facts = season_facts(&season, &[watched, started, fresh], None, false);
        assert_eq!(facts.line, "2026 · 3 episodes · 1 under way, 1 to watch");
        let progress = facts.progress.expect("a fraction");
        assert!((progress - (1. + 0.5) / 3.).abs() < 0.001, "{progress}");

        let none = season_facts(&season, &[], None, false);
        assert!(none.line.contains("0 episodes"), "{}", none.line);
        assert_eq!(none.progress, None);

        let finished = season_facts(&season, &[episode("w", 1, 1, true, 0, Some(100.))], None, false);
        assert!(finished.line.ends_with("Watched"), "{}", finished.line);
        assert_eq!(finished.progress, Some(1.));
    }

    #[test]
    fn the_primary_action_resumes_or_plays_the_next_episode() {
        let film = item(serde_json::json!({
            "Id": "film", "Name": "A Film", "Type": "Movie",
            "RunTimeTicks": 72_000_000_000_i64,
            "UserData": { "PlaybackPositionTicks": 36_000_000_000_i64 },
        }));
        assert_eq!(
            primary_action(&film, None),
            Some(PrimaryAction::Resume(Ticks(36_000_000_000)))
        );
        assert_eq!(primary_label(&film, None, PrimaryAction::Resume(Ticks(0))), "Resume");

        let mut fresh = film.clone();
        fresh.user_data.as_mut().unwrap().playback_position_ticks = Ticks(0);
        assert_eq!(primary_action(&fresh, None), Some(PrimaryAction::Play));
        assert_eq!(primary_label(&fresh, None, PrimaryAction::Play), "Play");

        let series = item(serde_json::json!({ "Id": "show", "Name": "A Show", "Type": "Series" }));
        let next = episode("e", 2, 4, false, 0, None);
        assert_eq!(primary_action(&series, Some(&next)), Some(PrimaryAction::Play));
        assert_eq!(primary_label(&series, Some(&next), PrimaryAction::Play), "Play S4:E2");
        assert_eq!(primary_action(&series, None), None);

        let list = item(serde_json::json!({ "Id": "list", "Name": "A List", "Type": "Playlist" }));
        assert_eq!(primary_action(&list, None), Some(PrimaryAction::PlayAll));
        assert_eq!(primary_label(&list, None, PrimaryAction::PlayAll), "Play all");
    }

    #[test]
    fn the_note_says_what_is_left_and_when_it_ends() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let film = item(serde_json::json!({
            "Id": "film", "Name": "A Film", "Type": "Movie",
            "RunTimeTicks": 72_000_000_000_i64,
            "UserData": { "PlaybackPositionTicks": 36_000_000_000_i64 },
        }));
        let runtime = Some(Ticks(72_000_000_000));
        let resume = compact_note(
            &film,
            None,
            Some(PrimaryAction::Resume(Ticks(36_000_000_000))),
            runtime,
            now,
        );
        assert_eq!(resume.left.as_deref(), Some("1h left"));
        assert_eq!(resume.ends_at, Some(now + Duration::from_secs(3600)));
        let play = compact_note(&film, None, Some(PrimaryAction::Play), runtime, now);
        assert_eq!(play.left, None);
        assert_eq!(play.ends_at, Some(now + Duration::from_secs(3600)));

        let series = item(serde_json::json!({ "Id": "show", "Name": "A Show", "Type": "Series" }));
        let next = episode("e", 2, 4, false, 18_000_000_000, Some(50.));
        let show_resume = compact_note(
            &series,
            Some(&next),
            Some(PrimaryAction::Resume(Ticks(18_000_000_000))),
            next.run_time_ticks,
            now,
        );
        assert_eq!(show_resume.left.as_deref(), Some("30m left"));
        assert_eq!(show_resume.ends_at, None, "a show's Resume says only what's left");
        let show_play = compact_note(
            &series,
            Some(&next),
            Some(PrimaryAction::Play),
            next.run_time_ticks,
            now,
        );
        assert_eq!(show_play.left, None);
        assert_eq!(show_play.ends_at, Some(now + Duration::from_secs(1800)));
    }

    #[test]
    fn episode_titles_and_lengths_match_the_phone() {
        let mut titled = episode("a", 2, 1, false, 0, None);
        titled.name = "The Long Tide".into();
        assert_eq!(episode_title(&titled), "2. The Long Tide");
        assert_eq!(episode_heading(&titled), "S1:E2 · The Long Tide");
        let mut placeholder = titled.clone();
        placeholder.name = "Episode 3".into();
        assert_eq!(episode_title(&placeholder), "Episode 3");
        assert_eq!(
            episode_heading(&item(
                serde_json::json!({ "Id": "x", "Name": "A Film", "Type": "Movie" })
            )),
            "A Film"
        );

        let next = episode("n", 2, 1, false, 18_000_000_000, Some(50.));
        assert_eq!(episode_length(&next, true).as_deref(), Some("30m left"));
        assert_eq!(episode_length(&titled, false).as_deref(), Some("1h"));
        assert_eq!(
            episode_length(&titled, true).as_deref(),
            Some("1h"),
            "the next one isn't under way until it's started"
        );
    }

    #[test]
    fn list_and_show_meta_count_the_whole_list() {
        let films = [
            item(
                serde_json::json!({ "Id": "a", "Name": "A", "Type": "Movie", "ProductionYear": 1993, "RunTimeTicks": 36_000_000_000_i64 }),
            ),
            item(
                serde_json::json!({ "Id": "b", "Name": "B", "Type": "Movie", "ProductionYear": 2023, "RunTimeTicks": 18_000_000_000_i64 }),
            ),
        ];
        let refs: Vec<&BaseItemDto> = films.iter().collect();
        assert_eq!(collection_meta(&refs, 7), "7 films · 1993–2023 · 1h 30m");
        assert_eq!(playlist_meta(&refs, 2), "2 films · 1h 30m");

        let show = item(serde_json::json!({
            "Id": "show", "Name": "A Show", "Type": "Series", "ProductionYear": 2016,
            "Genres": ["Horror", "Fantasy", "Drama", "Extra"],
        }));
        assert_eq!(meta_parts(&show, Some(Ticks(3_600_000_000)), true), ["2016"]);
        assert_eq!(meta_parts(&show, Some(Ticks(3_600_000_000)), false), ["2016", "6m"]);
        assert_eq!(super::series_tail(3), "3 seasons");
        assert_eq!(super::series_tail(0), "");
    }

    #[test]
    fn the_more_sheet_offers_each_kind_its_own_actions() {
        let film = item(serde_json::json!({
            "Id": "film", "Name": "A Film", "Type": "Movie", "CanDownload": true,
            "LocalTrailerCount": 1,
            "MediaSources": [{ "Id": "one" }, { "Id": "two" }],
            "UserData": { "PlaybackPositionTicks": 100 },
        }));
        assert_eq!(
            sheet_actions(&film, None, true),
            SheetActions {
                from_start: true,
                shuffle: false,
                trailer: true,
                toggle_played: true,
                toggle_favorite: true,
                add_to_playlist: true,
                edit_playlist: false,
                delete_playlist: false,
                download: true,
                search_subtitles: true,
                sync_subtitles: true,
                media_info: true,
                versions: true,
            }
        );
        let playlist = item(serde_json::json!({
            "Id": "list", "Name": "List", "Type": "Playlist", "CanDelete": true,
        }));
        let list = sheet_actions(&playlist, None, true);
        assert!(list.shuffle && list.edit_playlist && list.delete_playlist);
        assert!(
            !list.from_start && !list.download && !list.search_subtitles && !list.sync_subtitles && !list.media_info
        );
        let not_mine = item(serde_json::json!({ "Id": "list2", "Name": "List", "Type": "Playlist" }));
        assert!(!sheet_actions(&not_mine, None, true).delete_playlist);
        let plain = item(serde_json::json!({ "Id": "m", "Name": "M", "Type": "Movie" }));
        assert!(!sheet_actions(&plain, None, false).search_subtitles);
        assert!(sheet_actions(&plain, None, false).sync_subtitles);
    }

    #[test]
    fn media_info_describes_the_version() {
        let source: MediaSourceInfo = serde_json::from_value(serde_json::json!({
            "Id": "film",
            "Container": "mov,mp4,m4a",
            "Size": 6_100_000_000_i64,
            "Bitrate": 9_100_000,
            "MediaStreams": [
                { "Type": "Video", "Index": 0, "Codec": "h264", "Width": 1920, "Height": 800,
                  "VideoRangeType": "SDR", "RealFrameRate": 23.976, "BitRate": 8_200_000 },
                { "Type": "Audio", "Index": 1, "Language": "eng", "ChannelLayout": "5.1",
                  "Codec": "ac3", "BitRate": 640_000, "IsDefault": true },
                { "Type": "Subtitle", "Index": 2, "Language": "por", "Codec": "srt",
                  "IsForced": true, "IsExternal": true },
                { "Type": "Subtitle", "Index": 3, "Language": "eng", "Codec": "subrip" },
                { "Type": "Subtitle", "Index": 4, "Language": "bul", "Codec": "subrip" },
                { "Type": "Subtitle", "Index": 5, "Language": "eng", "Codec": "subrip" },
                { "Type": "Subtitle", "Index": 6, "Codec": "hdmv_pgs_subtitle" }
            ]
        }))
        .expect("a version");
        let info = media_info("Film", &source);
        assert_eq!(info.subtitle, "Film");
        let lines: Vec<(&str, Vec<&str>)> = info
            .sections
            .iter()
            .map(|(name, lines)| (name.as_str(), lines.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(
            lines,
            [
                ("Video", vec!["1080p · H264 · SDR · 23.976 fps · 8.2 Mb/s"]),
                ("Audio", vec!["English · 5.1 · AC3 · 640 kb/s · Default"]),
                (
                    "Subtitles",
                    vec![
                        "Portuguese · SRT · Forced · External",
                        "English ×2, Bulgarian · SRT",
                        "Track 6 · PGS",
                    ]
                ),
                ("File", vec!["MOV · 6.1 GB · 9.1 Mb/s"]),
            ]
        );

        let mut named = source.clone();
        named.name = Some("1080p".into());
        assert_eq!(media_info("Film", &named).subtitle, "1080p");
        let bare: MediaSourceInfo = serde_json::from_value(serde_json::json!({
            "Id": "bare",
            "MediaStreams": [{ "Type": "Audio", "Index": 3 }]
        }))
        .expect("a bare version");
        let described = media_info("Bare", &bare);
        assert_eq!(described.sections.len(), 1);
        assert_eq!(described.sections[0].1, ["Track 3"]);
    }

    #[test]
    fn labels_fall_back_to_the_place_in_the_list() {
        let unnamed: MediaSourceInfo = serde_json::from_value(serde_json::json!({ "Id": "s" })).unwrap();
        assert_eq!(version_label(&unnamed, 1), "Version 2");
        let mut named = unnamed;
        named.name = Some("720p".into());
        assert_eq!(version_label(&named, 1), "720p");
    }
}
