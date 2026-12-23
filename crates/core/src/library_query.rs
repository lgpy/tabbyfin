//! The library grid's requests: what a library lists, and how the remembered view (sort,
//! progress, genres, year…) maps onto the server's query. Shells own the controls and their
//! words, paging as rows come into view, and saving the view.

use jellyfin::models::{BaseItemKind, CollectionType, ItemField, ItemFilter, ItemSortBy};
use jellyfin::{ItemsQuery, SortOrder};

use crate::config::LibraryView;
use crate::library_menu::years_of;

/// Items per request: rows show placeholders until the page holding them arrives.
pub const PAGE_SIZE: usize = 100;

/// A sort choice: its config key, the server's sort, and whether it starts descending.
#[derive(Debug, Clone, Copy)]
pub struct Sort {
    pub key: &'static str,
    pub by: ItemSortBy,
    pub descending: bool,
}

pub const SORTS: [Sort; 6] = [
    sort("name", ItemSortBy::SortName, false),
    sort("added", ItemSortBy::DateCreated, true),
    sort("released", ItemSortBy::PremiereDate, true),
    sort("rating", ItemSortBy::CommunityRating, true),
    sort("runtime", ItemSortBy::Runtime, false),
    sort("random", ItemSortBy::Random, false),
];

const fn sort(key: &'static str, by: ItemSortBy, descending: bool) -> Sort {
    Sort { key, by, descending }
}

/// Progress choices: config key and server filter.
pub const PROGRESS: [(&str, Option<ItemFilter>); 4] = [
    ("all", None),
    ("unwatched", Some(ItemFilter::IsUnplayed)),
    ("watched", Some(ItemFilter::IsPlayed)),
    ("in-progress", Some(ItemFilter::IsResumable)),
];

/// Resolution choices: config key and video width bounds (4K from 3800 wide, HD from 1200, which
/// 720p's 1280 clears). 12.2 goes by an item's widest version, 10.11 by its first.
pub const RESOLUTIONS: [(&str, Option<u32>, Option<u32>); 4] = [
    ("any", None, None),
    ("4k", Some(3800), None),
    ("hd", Some(1200), Some(3799)),
    ("sd", None, Some(1199)),
];

/// What a library's filter values are asked for with. Only film and show libraries have one:
/// anything else is browsed folder by folder, where only the progress filter applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterScope {
    pub parent_id: String,
    pub item_types: Vec<BaseItemKind>,
    /// Whether the resolution filter applies (films only).
    pub resolution: bool,
}

/// A library or folder's items. Film and show libraries list their top-level items across all
/// folders; anything else lists its own children.
pub fn folder(id: &str, collection_type: Option<CollectionType>) -> (ItemsQuery, Option<FilterScope>) {
    let (item_types, recursive) = match collection_type {
        Some(CollectionType::Movies) => (vec![BaseItemKind::Movie], true),
        Some(CollectionType::TvShows) => (vec![BaseItemKind::Series], true),
        _ => (Vec::new(), false),
    };
    let scope = recursive.then(|| FilterScope {
        parent_id: id.to_owned(),
        item_types: item_types.clone(),
        resolution: collection_type == Some(CollectionType::Movies),
    });
    let query = ItemsQuery {
        parent_id: Some(id.to_owned()),
        include_item_types: item_types,
        recursive,
        ..paged()
    };
    (query, scope)
}

/// The favorites of one kind, across every library.
pub fn favorites(kind: BaseItemKind) -> ItemsQuery {
    ItemsQuery {
        include_item_types: vec![kind],
        recursive: true,
        filters: vec![ItemFilter::IsFavorite],
        ..paged()
    }
}

fn paged() -> ItemsQuery {
    ItemsQuery {
        fields: vec![ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
        limit: Some(PAGE_SIZE as u32),
        ..Default::default()
    }
}

/// The view a library starts with: everything, by name.
pub fn default_view() -> LibraryView {
    LibraryView {
        sort: SORTS[0].key.into(),
        descending: SORTS[0].descending,
        filter: PROGRESS[0].0.into(),
        ..Default::default()
    }
}

/// Sorts by when things were added, newest first, as a Latest shelf's title opens its library.
pub fn newest_first(view: &mut LibraryView) {
    view.sort = SORTS[1].key.into();
    view.descending = SORTS[1].descending;
}

/// Puts the view's sort and filters into `query`. `fixed` is what the page lists whatever the
/// progress filter says (favorites). A key this version doesn't know counts as the default.
pub fn apply_view(query: &mut ItemsQuery, view: &LibraryView, fixed: &[ItemFilter], scope: Option<&FilterScope>) {
    let sort = SORTS.iter().find(|sort| sort.key == view.sort).unwrap_or(&SORTS[0]);
    // Ties (same date, rating…) fall back to the name.
    query.sort_by = vec![sort.by, ItemSortBy::SortName];
    query.sort_order = Some(if view.descending {
        SortOrder::Descending
    } else {
        SortOrder::Ascending
    });
    let progress = PROGRESS
        .iter()
        .find(|(key, _)| *key == view.filter)
        .and_then(|choice| choice.1);
    query.filters = fixed.iter().copied().chain(progress).collect();
    let Some(scope) = scope else {
        return;
    };
    // The server matches any of the genres given; a shell intersects the rest itself.
    query.genres = view.genres.iter().take(1).cloned().collect();
    query.tags = view.tags.iter().take(1).cloned().collect();
    query.official_ratings = view.rating.iter().cloned().collect();
    query.years = view.year.as_deref().map(years_of).unwrap_or_default();
    let resolution = RESOLUTIONS
        .iter()
        .find(|(key, ..)| scope.resolution && view.resolution.as_deref() == Some(key))
        .unwrap_or(&RESOLUTIONS[0]);
    (query.min_width, query.max_width) = (resolution.1, resolution.2);
}

/// Whether the view leaves anything out (the sort aside).
pub fn filtered(view: &LibraryView) -> bool {
    view.filter != PROGRESS[0].0
        || !view.genres.is_empty()
        || !view.tags.is_empty()
        || !view.exclude_genres.is_empty()
        || !view.exclude_tags.is_empty()
        || view.rating.is_some()
        || view.year.is_some()
        || view.resolution.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn film_and_show_libraries_list_across_folders_and_others_their_children() {
        let (films, scope) = folder("lib", Some(CollectionType::Movies));
        assert_eq!(films.include_item_types, [BaseItemKind::Movie]);
        assert!(films.recursive);
        assert_eq!(films.limit, Some(100));
        assert!(scope.expect("films filter by value").resolution);

        let (shows, scope) = folder("lib", Some(CollectionType::TvShows));
        assert_eq!(shows.include_item_types, [BaseItemKind::Series]);
        assert!(!scope.expect("shows filter by value").resolution);

        let (other, scope) = folder("lib", None);
        assert!(other.include_item_types.is_empty() && !other.recursive);
        assert_eq!(scope, None);
    }

    #[test]
    fn a_view_maps_onto_the_query() {
        let (mut query, scope) = folder("lib", Some(CollectionType::Movies));
        let view = LibraryView {
            sort: "rating".into(),
            descending: true,
            filter: "unwatched".into(),
            genres: vec!["Drama".into(), "Comedy".into()],
            year: Some("1990s".into()),
            resolution: Some("hd".into()),
            ..Default::default()
        };
        apply_view(&mut query, &view, &[], scope.as_ref());
        assert_eq!(query.sort_by, [ItemSortBy::CommunityRating, ItemSortBy::SortName]);
        assert_eq!(query.sort_order, Some(SortOrder::Descending));
        assert_eq!(query.filters, [ItemFilter::IsUnplayed]);
        assert_eq!(query.genres, ["Drama"]);
        assert_eq!(query.years, (1990..2000).collect::<Vec<_>>());
        assert_eq!((query.min_width, query.max_width), (Some(1200), Some(3799)));
        assert!(filtered(&view));
        assert!(!filtered(&default_view()));
    }

    #[test]
    fn a_folder_only_filters_by_progress_and_favorites_stay_favorites() {
        let view = LibraryView {
            sort: "from-the-future".into(),
            filter: "watched".into(),
            genres: vec!["Drama".into()],
            ..Default::default()
        };
        let mut query = favorites(BaseItemKind::Movie);
        let fixed = query.filters.clone();
        apply_view(&mut query, &view, &fixed, None);
        assert_eq!(query.sort_by[0], ItemSortBy::SortName);
        assert_eq!(query.filters, [ItemFilter::IsFavorite, ItemFilter::IsPlayed]);
        assert!(query.genres.is_empty());
    }
}
