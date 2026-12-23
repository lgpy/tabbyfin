//! The ids of a library's items in the grid's order when genres or tags are excluded, or more
//! than one of a kind is required: the server matches any of them, so this lists the items and
//! keeps those with every required value and none excluded.

use std::collections::HashSet;

use jellyfin::{Client, ItemsQuery};

/// The ids of what `query` lists, in order, less the items with any of the excluded `genres` or
/// `tags`, and only those that also have every one of the `required` genres and tags, each
/// given as the genres and tags to ask the server for.
pub(super) async fn order(
    client: &Client,
    query: ItemsQuery,
    required: Vec<(Vec<String>, Vec<String>)>,
    genres: Vec<String>,
    tags: Vec<String>,
) -> jellyfin::Result<Vec<String>> {
    let ids = |query: ItemsQuery| {
        let client = client.clone();
        async move {
            client
                .items(&query)
                .await
                .map(|result| result.items.into_iter().map(|item| item.id).collect::<Vec<_>>())
        }
    };
    let apart = |genres: Vec<String>, tags: Vec<String>| ItemsQuery {
        genres,
        tags,
        sort_by: Vec::new(),
        sort_order: None,
        ..query.clone()
    };
    let all = ids(query.clone()).await?;
    let with_genres = if genres.is_empty() {
        Vec::new()
    } else {
        ids(apart(genres, Vec::new())).await?
    };
    let with_tags = if tags.is_empty() {
        Vec::new()
    } else {
        ids(apart(Vec::new(), tags)).await?
    };
    let mut having = Vec::new();
    for (genres, tags) in required {
        having.push(ids(apart(genres, tags)).await?.into_iter().collect::<HashSet<_>>());
    }
    let excluded: HashSet<String> = with_genres.into_iter().chain(with_tags).collect();
    Ok(all
        .into_iter()
        .filter(|id| !excluded.contains(id) && having.iter().all(|set| set.contains(id)))
        .collect())
}
