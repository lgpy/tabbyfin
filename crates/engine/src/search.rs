//! Search requests and the words of their kinds.

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};
use tabbyfin_core::search::{Found, SearchKind};
use tabbyfin_i18n::tr;

/// How many results to ask for, all kinds together, and how many people.
pub const LIMIT: u32 = 60;
pub const PEOPLE_LIMIT: u32 = 24;
/// How many people the server is asked for: it gives them by name, not by how well they match.
const PEOPLE_ASKED: u32 = 100;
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
        .persons(term, PEOPLE_ASKED)
        .await
        .map(|result| best_first(result.items, term))
        .inspect_err(|err| tracing::warn!("couldn't search for people: {err}"))
        .unwrap_or_default();
    Ok(Found { items, people })
}

/// People whose name starts with `term` before those with another word that does, then the
/// rest, as many as are shown.
fn best_first(mut people: Vec<BaseItemDto>, term: &str) -> Vec<BaseItemDto> {
    let term = term.to_lowercase();
    people.sort_by_cached_key(|person| {
        let name = person.name.to_lowercase();
        if name.starts_with(&term) {
            0
        } else if name.split_whitespace().any(|word| word.starts_with(&term)) {
            1
        } else {
            2
        }
    });
    people.truncate(PEOPLE_LIMIT as usize);
    people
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
    fn people_whose_name_starts_with_the_term_come_first() {
        let people = ["Haruka Tomatsu", "Satomi Arai", "Tim Tomlin", "Tom Burke", "Tom Cruise"]
            .map(|name| {
                serde_json::from_value(serde_json::json!({ "Id": name, "Name": name, "Type": "Person" })).unwrap()
            })
            .to_vec();
        let names: Vec<String> = super::best_first(people, "tom")
            .into_iter()
            .map(|person| person.name)
            .collect();
        assert_eq!(
            names,
            ["Tom Burke", "Tom Cruise", "Haruka Tomatsu", "Tim Tomlin", "Satomi Arai"]
        );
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
