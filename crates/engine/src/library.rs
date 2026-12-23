//! Library grid requests that need the server: ordering by the values the server can't
//! combine, and the jump bar's count.

use std::collections::HashSet;

use jellyfin::{Client, ItemsQuery};
use tabbyfin_core::config::LibraryView;

/// The ids of what `base` lists, in order, less the items with any of the view's excluded genres
/// or tags, and only those that also have all of its included genres and tags. The server
/// matches any one genre and any one tag, so several needed values are found by asking for each
/// included value on its own and keeping the ids in all of them.
pub async fn order(client: &Client, base: &ItemsQuery, view: &LibraryView) -> jellyfin::Result<Vec<String>> {
    let query = ItemsQuery {
        fields: Vec::new(),
        start_index: None,
        limit: None,
        lean: true,
        ..base.clone()
    };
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
    let required: Vec<(Vec<String>, Vec<String>)> = view
        .genres
        .iter()
        .skip(1)
        .map(|genre| (vec![genre.clone()], Vec::new()))
        .chain(view.tags.iter().skip(1).map(|tag| (Vec::new(), vec![tag.clone()])))
        .collect();
    let (genres, tags) = (view.exclude_genres.clone(), view.exclude_tags.clone());
    let (all, with_genres, with_tags) = tokio::try_join!(
        ids(query.clone()),
        async {
            if genres.is_empty() {
                Ok(Vec::new())
            } else {
                ids(apart(genres.clone(), Vec::new())).await
            }
        },
        async {
            if tags.is_empty() {
                Ok(Vec::new())
            } else {
                ids(apart(Vec::new(), tags.clone())).await
            }
        },
    )?;
    let having =
        futures_util::future::try_join_all(required.into_iter().map(|(genres, tags)| ids(apart(genres, tags)))).await?;
    let having: Vec<HashSet<String>> = having.into_iter().map(|ids| ids.into_iter().collect()).collect();
    let excluded: HashSet<String> = with_genres.into_iter().chain(with_tags).collect();
    Ok(all
        .into_iter()
        .filter(|id| !excluded.contains(id) && having.iter().all(|set| set.contains(id)))
        .collect())
}

/// How many of what `base` lists sort before the name `bound`: the server's count, or the kept
/// ids among the answers while the grid is ordered by its own list.
pub async fn jump_before(
    client: &Client,
    base: &ItemsQuery,
    bound: char,
    kept: Option<&HashSet<String>>,
) -> jellyfin::Result<usize> {
    let query = ItemsQuery {
        name_less_than: Some(bound.to_string()),
        start_index: None,
        limit: if kept.is_some() { None } else { Some(0) },
        fields: Vec::new(),
        lean: true,
        ..base.clone()
    };
    let result = client.items(&query).await?;
    Ok(match kept {
        Some(kept) => result.items.iter().filter(|item| kept.contains(&item.id)).count(),
        None => result.total_record_count as usize,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use jellyfin::ItemsQuery;
    use jellyfin::models::BaseItemKind;
    use serde_json::json;
    use tabbyfin_core::config::LibraryView;

    use super::{jump_before, order};
    use crate::testing::{FixtureServer, block_on, session};

    #[test]
    fn ordering_keeps_every_included_value_and_drops_every_excluded_one() {
        let server = FixtureServer::start();
        server.json_value_for_query(
            "GET",
            "/Items",
            "genres",
            "Comedy",
            &json!({
                "Items": [
                    {"Id": "c1", "Name": "C1", "Type": "Movie"},
                    {"Id": "c2", "Name": "C2", "Type": "Movie"},
                    {"Id": "c3", "Name": "C3", "Type": "Movie"},
                ],
                "TotalRecordCount": 3,
            }),
        );
        server.json_value_for_query(
            "GET",
            "/Items",
            "genres",
            "Drama",
            &json!({
                "Items": [
                    {"Id": "c1", "Name": "C1", "Type": "Movie"},
                    {"Id": "c3", "Name": "C3", "Type": "Movie"},
                    {"Id": "d4", "Name": "D4", "Type": "Movie"},
                ],
                "TotalRecordCount": 3,
            }),
        );
        let client = session(&server).client;
        let base = ItemsQuery {
            parent_id: Some("lib".into()),
            include_item_types: vec![BaseItemKind::Movie],
            recursive: true,
            genres: vec!["Comedy".into()],
            ..ItemsQuery::default()
        };
        let view = LibraryView {
            genres: vec!["Comedy".into(), "Drama".into()],
            ..LibraryView::default()
        };
        let ids = block_on(async move { order(&client, &base, &view).await }).unwrap();
        assert_eq!(ids, ["c1", "c3"]);
        let queries = server.queries("GET", "/Items");
        assert!(
            queries.iter().any(|query| query.contains("genres=Drama")),
            "the second required genre was asked for on its own: {queries:?}"
        );
    }

    #[test]
    fn an_excluded_value_is_left_out_and_a_jump_counts_the_kept_ids() {
        let server = FixtureServer::start();
        server.json_value_for_query(
            "GET",
            "/Items",
            "genres",
            "Comedy",
            &json!({
                "Items": [{"Id": "c1", "Name": "C1", "Type": "Movie"}],
                "TotalRecordCount": 1,
            }),
        );
        server.json_value_for_query(
            "GET",
            "/Items",
            "genres",
            "Horror",
            &json!({
                "Items": [{"Id": "h2", "Name": "H2", "Type": "Movie"}],
                "TotalRecordCount": 1,
            }),
        );
        server.json_value_for_query(
            "GET",
            "/Items",
            "nameLessThan",
            "M",
            &json!({
                "Items": [
                    {"Id": "a", "Name": "A", "Type": "Movie"},
                    {"Id": "b", "Name": "B", "Type": "Movie"},
                ],
                "TotalRecordCount": 2,
            }),
        );
        let client = session(&server).client;
        let base = ItemsQuery {
            genres: vec!["Comedy".into()],
            ..ItemsQuery::default()
        };
        let view = LibraryView {
            exclude_genres: vec!["Horror".into()],
            ..LibraryView::default()
        };
        let ids = block_on({
            let client = client.clone();
            let base = base.clone();
            let view = view.clone();
            async move { order(&client, &base, &view).await }
        })
        .unwrap();
        assert_eq!(ids, ["c1"]);

        // The server the test talks to answers by the first thing it knows in a query.
        let base = ItemsQuery::default();
        let count = block_on({
            let client = client.clone();
            let base = base.clone();
            async move { jump_before(&client, &base, 'M', None).await }
        })
        .unwrap();
        assert_eq!(count, 2);
        let kept: HashSet<String> = ["a".to_owned(), "z".to_owned()].into_iter().collect();
        let count = block_on(async move {
            let kept = kept;
            jump_before(&client, &base, 'M', Some(&kept)).await
        })
        .unwrap();
        assert_eq!(count, 1);
        assert!(
            server
                .queries("GET", "/Items")
                .iter()
                .any(|query| query.contains("nameLessThan=M"))
        );
    }
}
