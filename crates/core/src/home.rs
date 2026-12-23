//! What Home shows, and the requests that fetch it.
//!
//! Every shell's Home is the same page: what you're watching (Continue Watching, then Next Up),
//! the latest films and shows, and a random few unwatched ones for the hero. This module owns the
//! requests, their order and the merging; shells own layout, titles and when to load again.

use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType, ItemField, ItemFilter, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};

use crate::config::HomeSettings;
use crate::hero::ITEM_LIMIT as HERO_ITEMS;

/// How many items each shelf asks for.
pub const SHELF_LIMIT: u32 = 24;
const FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];
/// Latest's fields: when a film or show was added, to merge several libraries of a kind by it, and
/// what the hero says of the ones it takes, so that it doesn't have to ask again.
const LATEST_FIELDS: &[ItemField] = &[
    ItemField::PrimaryImageAspectRatio,
    ItemField::CanDownload,
    ItemField::DateCreated,
    ItemField::Overview,
    ItemField::Genres,
];
/// The hero's own picks, with the same words.
const HERO_FIELDS: &[ItemField] = &[
    ItemField::PrimaryImageAspectRatio,
    ItemField::CanDownload,
    ItemField::Overview,
    ItemField::Genres,
];

/// Home's items, by shelf.
#[derive(Debug, Clone, Default)]
pub struct Home {
    /// Continue Watching, then the Next Up episodes not already in it.
    pub watching: Vec<BaseItemDto>,
    pub movies: Latest,
    pub shows: Latest,
    /// Films and shows not watched yet, in a random order, for the hero.
    pub unwatched: Vec<BaseItemDto>,
    /// The server's libraries, in its order, for the shell's tabs.
    pub libraries: Vec<BaseItemDto>,
}

/// What's newest in the libraries of one kind.
#[derive(Debug, Clone, Default)]
pub struct Latest {
    pub items: Vec<BaseItemDto>,
    /// The library the shelf's title opens, when there's exactly one of its kind.
    pub library: Option<BaseItemDto>,
}

/// Fetches everything Home shows. The hero's unwatched items are a nicety, so failing to get
/// them isn't a failure; anything else is.
pub async fn load(client: &Client, settings: &HomeSettings) -> jellyfin::Result<Home> {
    // A few more than the hero takes, since it passes over what has no backdrop.
    let unwatched = ItemsQuery {
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
        recursive: true,
        filters: vec![ItemFilter::IsUnplayed],
        sort_by: vec![ItemSortBy::Random],
        fields: HERO_FIELDS.to_vec(),
        limit: Some(3 * HERO_ITEMS as u32),
        ..Default::default()
    };
    let unwatched = async {
        let items = client.items(&unwatched).await;
        Ok(items
            .inspect_err(|err| tracing::warn!("couldn't pick unwatched items for the hero: {err}"))
            .map(|result| result.items)
            .unwrap_or_default())
    };
    let (views, resume, next_up, unwatched) = tokio::try_join!(
        client.user_views(),
        client.resume(SHELF_LIMIT, FIELDS),
        client.next_up(SHELF_LIMIT, FIELDS),
        unwatched,
    )?;
    let (movies, shows) = tokio::try_join!(
        latest(client, &views.items, CollectionType::Movies, settings),
        latest(client, &views.items, CollectionType::TvShows, settings),
    )?;
    let mut watching = resume.items;
    for item in next_up.items {
        if watching.iter().all(|other| other.id != item.id) {
            watching.push(item);
        }
    }
    Ok(Home {
        watching,
        movies,
        shows,
        unwatched,
        libraries: views.items,
    })
}

/// What's newest in the libraries of one `kind` that the settings don't leave out: films by when
/// they were added, shows by when an episode last was (so a show with a new episode comes back up
/// as the show, never as that episode), and none already watched unless the settings say
/// otherwise. Several libraries of a kind are asked one after another (so a server with many
/// isn't asked for all at once) and merged by those dates.
async fn latest(
    client: &Client,
    views: &[BaseItemDto],
    kind: CollectionType,
    settings: &HomeSettings,
) -> jellyfin::Result<Latest> {
    let libraries: Vec<&BaseItemDto> = views
        .iter()
        .filter(|view| view.collection_type == Some(kind) && !settings.latest_hidden.contains(&view.id))
        .collect();
    let (item_kind, sort) = match kind {
        CollectionType::Movies => (BaseItemKind::Movie, ItemSortBy::DateCreated),
        _ => (BaseItemKind::Series, ItemSortBy::DateLastContentAdded),
    };
    let mut items = Vec::new();
    for library in &libraries {
        let query = ItemsQuery {
            parent_id: Some(library.id.clone()),
            include_item_types: vec![item_kind],
            recursive: true,
            filters: if settings.hide_watched_in_latest() {
                vec![ItemFilter::IsUnplayed]
            } else {
                Vec::new()
            },
            sort_by: vec![sort],
            sort_order: Some(SortOrder::Descending),
            fields: LATEST_FIELDS.to_vec(),
            limit: Some(SHELF_LIMIT),
            ..Default::default()
        };
        items.extend(client.items(&query).await?.items);
    }
    if libraries.len() > 1 {
        let added = |item: &BaseItemDto| {
            item.date_last_media_added
                .clone()
                .or_else(|| item.date_created.clone())
                .unwrap_or_default()
        };
        items.sort_by_key(|item| std::cmp::Reverse(added(item)));
        items.truncate(SHELF_LIMIT as usize);
    }
    let library = match libraries.as_slice() {
        [library] => Some((*library).clone()),
        _ => None,
    };
    Ok(Latest { items, library })
}
