//! A person's works: the query that pages them, the film their top leads with, and how the
//! next page merges into the shelf.

use std::collections::HashSet;

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, ItemSortBy};
use jellyfin::{ItemsQuery, SortOrder};

/// How many of a person's works one page of the shelf mounts.
pub const WORKS_LIMIT: u32 = 24;

/// A page of the person's works, newest first, from `start`.
pub fn works_query(id: &str, start: usize) -> ItemsQuery {
    ItemsQuery {
        person_ids: vec![id.to_owned()],
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
        recursive: true,
        sort_by: vec![ItemSortBy::PremiereDate, ItemSortBy::SortName],
        sort_order: Some(SortOrder::Descending),
        fields: vec![ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
        start_index: (start > 0).then_some(start as u32),
        limit: Some(WORKS_LIMIT),
        ..Default::default()
    }
}

/// The film of theirs that heads the page: the first of their works with a backdrop. `None`
/// where none has one, and the page's own gradient shows instead.
pub fn film_with_a_picture(works: &[BaseItemDto]) -> Option<&BaseItemDto> {
    works.iter().find(|work| work.backdrop_image().is_some())
}

/// Whether more works exist than the shelf has mounted.
pub fn has_more(shown: usize, total: usize) -> bool {
    shown < total
}

/// The real total from the server's count, never less than what came.
pub fn total_of(reported: u32, shown: usize) -> usize {
    (reported as usize).max(shown)
}

/// Adds the next page's works that aren't already on the shelf, and keeps the total at least
/// what the server reported and what the shelf now holds.
pub fn merge_works(works: &mut Vec<BaseItemDto>, total: &mut usize, next: Vec<BaseItemDto>, reported_total: u32) {
    let known: HashSet<String> = works.iter().map(|work| work.id.clone()).collect();
    works.extend(next.into_iter().filter(|work| !known.contains(&work.id)));
    *total = (*total).max(total_of(reported_total, works.len()));
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;

    use super::{WORKS_LIMIT, film_with_a_picture, has_more, merge_works, total_of, works_query};

    fn film(id: &str, backdrop: bool) -> BaseItemDto {
        let mut film: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": id,
            "Type": "Movie",
        }))
        .expect("a film");
        if backdrop {
            film.backdrop_image_tags = vec![format!("{id}-tag")];
        }
        film
    }

    #[test]
    fn a_persons_top_takes_the_first_film_with_a_picture() {
        let works = [film("one", false), film("two", true), film("three", true)];
        assert_eq!(film_with_a_picture(&works).map(|film| film.id.as_str()), Some("two"));
        assert!(film_with_a_picture(&[film("one", false)]).is_none());
        assert!(film_with_a_picture(&[]).is_none());
    }

    #[test]
    fn the_works_query_asks_for_a_page_at_a_time() {
        let first = works_query("person", 0);
        assert_eq!(first.person_ids, vec!["person".to_owned()]);
        assert!(first.recursive);
        assert_eq!(first.start_index, None);
        assert_eq!(first.limit, Some(WORKS_LIMIT));
        let next = works_query("person", WORKS_LIMIT as usize);
        assert_eq!(next.start_index, Some(WORKS_LIMIT));
        assert_eq!(next.limit, Some(WORKS_LIMIT));
    }

    #[test]
    fn a_shelf_knows_when_more_works_exist() {
        assert!(has_more(1, 2));
        assert!(!has_more(2, 2));
        assert!(
            !has_more(2, 1),
            "a server that under-reports its total still shows what came"
        );
        assert_eq!(total_of(0, 2), 2);
        assert_eq!(total_of(5, 2), 5);
    }

    #[test]
    fn merging_a_page_leaves_out_duplicates_and_keeps_the_total() {
        let mut works = vec![film("one", false)];
        let mut total = 10;
        merge_works(&mut works, &mut total, vec![film("one", false), film("two", true)], 7);
        assert_eq!(
            works.iter().map(|work| work.id.as_str()).collect::<Vec<_>>(),
            ["one", "two"]
        );
        assert_eq!(total, 10);
        let mut short = vec![film("one", false)];
        let mut short_total = 0;
        merge_works(&mut short, &mut short_total, vec![film("two", true)], 1);
        assert_eq!(short_total, 2);
    }
}
