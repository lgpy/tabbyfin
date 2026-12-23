//! Search requests and the words of their kinds.

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};
use tabbyfin_core::search::{Found, SearchKind};
use tabbyfin_i18n::tr;

/// How many results to ask for, all kinds together, and how many people.
pub const LIMIT: u32 = 60;
pub const PEOPLE_LIMIT: u32 = 24;
/// How many items *Recently added* shows.
pub const LATEST_LIMIT: u32 = 24;

const FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];

/// The items search asks for: films, shows and episodes.
pub fn query(term: &str) -> ItemsQuery {
    ItemsQuery {
        search_term: Some(term.to_owned()),
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series, BaseItemKind::Episode],
        recursive: true,
        sort_by: vec![ItemSortBy::SortName],
        fields: FIELDS.to_vec(),
        limit: Some(LIMIT),
        ..Default::default()
    }
}

/// What an empty search offers: what was recently added to the library.
pub fn latest_query() -> ItemsQuery {
    ItemsQuery {
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
        recursive: true,
        sort_by: vec![ItemSortBy::DateCreated],
        sort_order: Some(SortOrder::Descending),
        fields: FIELDS.to_vec(),
        limit: Some(LATEST_LIMIT),
        ..Default::default()
    }
}

/// Finds films, shows, episodes and people for `term`. People are a nicety: a server that
/// can't list them still has its films and shows.
pub async fn search(client: &Client, term: &str) -> jellyfin::Result<Found> {
    let term = term.trim();
    if term.is_empty() {
        return Ok(Found::default());
    }
    let items = client.items(&query(term)).await?.items;
    let people = client
        .persons(term, PEOPLE_LIMIT)
        .await
        .map(|result| result.items)
        .inspect_err(|err| tracing::warn!("couldn't search for people: {err}"))
        .unwrap_or_default();
    Ok(Found { items, people })
}

/// *Recently added*, for the search page without a term. Without them the page is the field
/// and the recent searches.
pub async fn latest(client: &Client) -> Vec<BaseItemDto> {
    client
        .items(&latest_query())
        .await
        .map(|result| result.items)
        .unwrap_or_default()
}

/// A result kind's chip text.
pub fn kind_name(kind: SearchKind) -> String {
    match kind {
        SearchKind::All => tr!("search-kind-all"),
        SearchKind::Titles => tr!("search-kind-titles"),
        SearchKind::Episodes => tr!("search-kind-episodes"),
        SearchKind::People => tr!("search-kind-people"),
    }
}

/// A result group's heading: films and shows under one title.
pub fn group_title(kind: SearchKind) -> String {
    kind_name(kind)
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{BaseItemKind, ItemField, ItemSortBy};

    use super::{LATEST_LIMIT, LIMIT, latest_query, query};
    use jellyfin::SortOrder;

    #[test]
    fn search_asks_for_each_kind_and_limits_the_answer() {
        let query = query("  film ");
        assert_eq!(query.search_term.as_deref(), Some("  film "));
        assert_eq!(
            query.include_item_types,
            [BaseItemKind::Movie, BaseItemKind::Series, BaseItemKind::Episode]
        );
        assert!(query.recursive);
        assert_eq!(query.sort_by, [ItemSortBy::SortName]);
        assert!(query.fields.contains(&ItemField::PrimaryImageAspectRatio));
        assert_eq!(query.limit, Some(LIMIT));
    }

    #[test]
    fn an_empty_search_lists_recently_added_films_and_shows() {
        let query = latest_query();
        assert_eq!(query.include_item_types, [BaseItemKind::Movie, BaseItemKind::Series]);
        assert_eq!(query.sort_by, [ItemSortBy::DateCreated]);
        assert_eq!(query.sort_order, Some(SortOrder::Descending));
        assert_eq!(query.limit, Some(LATEST_LIMIT));
        assert!(query.search_term.is_none());
    }
}
