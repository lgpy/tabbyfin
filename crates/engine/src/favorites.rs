//! Favorites: the shelves of each kind, and one kind's full grid.

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, ItemFilter, ItemSortBy, QueryResult};
use jellyfin::{Client, ItemsQuery};
use tabbyfin_core::config::{Config, LibraryView};
use tabbyfin_core::library_query::{self, PAGE_SIZE};
use tabbyfin_i18n::tr;

/// How many of each kind a shelf asks for.
pub const LIMIT: u32 = 24;
const FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];

/// The kinds the page has a shelf for, in order.
pub const KINDS: [BaseItemKind; 3] = [BaseItemKind::Movie, BaseItemKind::Series, BaseItemKind::Episode];

/// A shelf's title: Films, Shows or Episodes.
pub fn kind_title(kind: BaseItemKind) -> String {
    match kind {
        BaseItemKind::Movie => tr!("favorites-films"),
        BaseItemKind::Series => tr!("favorites-shows"),
        _ => tr!("favorites-episodes"),
    }
}

/// What one kind's favorites are: the first few for its shelf, and how many there are in all.
#[derive(Debug, Clone, Default)]
pub struct OfKind {
    pub items: Vec<BaseItemDto>,
    pub total: u32,
}

/// What the page loads: in [KINDS] order.
#[derive(Debug, Clone, Default)]
pub struct Favorites {
    pub kinds: [OfKind; 3],
}

impl Favorites {
    /// The shelves to draw: the kinds that have favorites.
    pub fn shelves(&self) -> Vec<(BaseItemKind, &OfKind)> {
        KINDS
            .into_iter()
            .zip(&self.kinds)
            .filter(|(_, of_kind)| !of_kind.items.is_empty())
            .collect()
    }

    /// "6 films · 4 shows": the count of each kind there is.
    pub fn summary(&self) -> String {
        let counts = [
            tr!("item-film-count", count = self.kinds[0].total),
            tr!("favorites-count-shows", count = self.kinds[1].total),
            tr!("item-episode-count", count = self.kinds[2].total),
        ];
        counts
            .into_iter()
            .zip(&self.kinds)
            .filter(|(_, of_kind)| of_kind.total > 0)
            .map(|(text, _)| text)
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// What a shelf asks for: each kind's favorites by name, up to a shelf's worth.
pub fn shelf_query(kind: BaseItemKind) -> ItemsQuery {
    ItemsQuery {
        include_item_types: vec![kind],
        recursive: true,
        filters: vec![ItemFilter::IsFavorite],
        sort_by: vec![ItemSortBy::SortName],
        fields: FIELDS.to_vec(),
        limit: Some(LIMIT),
        ..Default::default()
    }
}

/// Loads the first shelf of each kind of favorites.
pub async fn load(client: &Client) -> jellyfin::Result<Favorites> {
    let ask = |kind: BaseItemKind| {
        let client = client.clone();
        async move {
            let result = client.items(&shelf_query(kind)).await?;
            Ok(OfKind {
                items: result.items,
                total: result.total_record_count.max(result.items.len() as u32),
            })
        }
    };
    let (films, shows, episodes) = tokio::try_join!(ask(KINDS[0]), ask(KINDS[1]), ask(KINDS[2]))?;
    Ok(Favorites {
        kinds: [films, shows, episodes],
    })
}

/// The config key a kind's full grid remembers its sort and filter under.
pub fn view_key(kind: BaseItemKind) -> String {
    format!("favorites-{}", kind.as_str().unwrap_or_default())
}

/// The remembered sort and progress filter for one kind's grid.
pub fn view(kind: BaseItemKind) -> LibraryView {
    let mut view = Config::load()
        .library_views
        .get(&view_key(kind))
        .cloned()
        .unwrap_or_else(library_query::default_view);
    view.upgrade();
    view
}

/// Remembers the grid's sort and progress filter.
pub fn save_view(kind: BaseItemKind, view: &LibraryView) {
    let (key, view) = (view_key(kind), view.clone());
    Config::update_store(|config| {
        config.library_views.insert(key, view);
    });
}

/// One page of a kind's favorites, a page of items at a time, sorted and filtered as its grid
/// is.
pub async fn page(
    client: &Client,
    kind: BaseItemKind,
    view: &LibraryView,
    start: u32,
) -> jellyfin::Result<QueryResult<BaseItemDto>> {
    let mut query = library_query::favorites(kind);
    library_query::apply_view(&mut query, view, &[ItemFilter::IsFavorite], None);
    query.start_index = Some(start);
    query.limit = Some(PAGE_SIZE as u32);
    client.items(&query).await
}

/// "3 items" for a grid's header.
pub fn count_text(count: u32) -> String {
    tr!("library-item-count", count = count)
}

/// The ways a kind's grid can be sorted, with their names and the order they start in.
pub fn sort_choices() -> Vec<(&'static str, String, bool)> {
    library_query::SORTS
        .iter()
        .map(|sort| (sort.key, sort_name(sort.key), sort.descending))
        .collect()
}

/// The progress filters a kind's grid offers, with their names.
pub fn progress_choices() -> Vec<(&'static str, String)> {
    library_query::PROGRESS
        .iter()
        .map(|(key, _)| (*key, progress_name(key)))
        .collect()
}

pub fn sort_name(key: &str) -> String {
    match key {
        "added" => tr!("library-sort-added"),
        "released" => tr!("library-sort-released"),
        "rating" => tr!("library-sort-rating"),
        "runtime" => tr!("library-sort-runtime"),
        "random" => tr!("library-sort-random"),
        _ => tr!("library-sort-name"),
    }
}

pub fn progress_name(key: &str) -> String {
    match key {
        "unwatched" => tr!("library-progress-unwatched"),
        "watched" => tr!("library-progress-watched"),
        "in-progress" => tr!("library-progress-in-progress"),
        _ => tr!("library-progress-any"),
    }
}

/// The view as the bridge remembers it, from the grid's query parts.
pub fn view_from(kind: BaseItemKind, sort: &str, descending: bool, filter: &str) -> LibraryView {
    LibraryView {
        sort: sort.to_owned(),
        descending,
        filter: filter.to_owned(),
        ..library_query::default_view()
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{BaseItemDto, BaseItemKind, ItemFilter, ItemSortBy};

    use super::{Favorites, KINDS, OfKind, count_text, kind_title, shelf_query, view_key};

    fn film(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({"Id": id, "Name": id, "Type": "Movie"})).expect("a film")
    }

    #[test]
    fn a_shelf_asks_for_one_kinds_favorites_by_name() {
        let query = shelf_query(BaseItemKind::Series);
        assert_eq!(query.include_item_types, [BaseItemKind::Series]);
        assert!(query.recursive);
        assert_eq!(query.filters, [ItemFilter::IsFavorite]);
        assert_eq!(query.sort_by, [ItemSortBy::SortName]);
        assert_eq!(query.limit, Some(24));
    }

    #[test]
    fn the_summary_counts_each_kind_that_has_anything() {
        let favorites = Favorites {
            kinds: [
                OfKind {
                    items: vec![film("a"), film("b")],
                    total: 2,
                },
                OfKind {
                    items: vec![film("c")],
                    total: 1,
                },
                OfKind::default(),
            ],
        };
        assert_eq!(favorites.summary(), "2 films · 1 show");
        assert_eq!(favorites.shelves().len(), 2);
        let empty = Favorites::default();
        assert!(empty.shelves().is_empty());
        assert_eq!(empty.summary(), "");
        assert_eq!(KINDS.len(), 3);
        assert_eq!(kind_title(BaseItemKind::Movie), "Films");
        assert_eq!(view_key(BaseItemKind::Episode), "favorites-Episode");
        assert_eq!(count_text(3), "3 items");
    }
}
