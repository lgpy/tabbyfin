//! Pure library value-filter policy.
//!
//! Shells own server queries, popovers, pill drawing, and localized summaries. This module owns
//! the offered value data, include/exclude state transitions, search matching, and chosen-value
//! ordering over the persisted [`LibraryView`].

use crate::config::LibraryView;
use crate::library_menu::year_choices;

/// The library's genres, tags and official ratings, which its pickers offer.
#[derive(Clone, Default)]
pub struct FilterValues {
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub ratings: Vec<String>,
}

/// The kinds of values in the genres and tags filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    Genre,
    Tag,
}

/// Where a value stands in a filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Off,
    Included,
    Excluded,
}

/// The chosen values, included before excluded, genres before tags within each.
pub fn chosen(view: &LibraryView) -> Vec<(ValueKind, String, Mark)> {
    let lists = [
        (ValueKind::Genre, &view.genres, Mark::Included),
        (ValueKind::Tag, &view.tags, Mark::Included),
        (ValueKind::Genre, &view.exclude_genres, Mark::Excluded),
        (ValueKind::Tag, &view.exclude_tags, Mark::Excluded),
    ];
    lists
        .into_iter()
        .flat_map(|(kind, list, mark)| list.iter().map(move |value| (kind, value.clone(), mark)))
        .collect()
}

/// The genres, then the tags, whose names contain `search` (ignoring case).
pub fn matching(values: &FilterValues, search: &str) -> Vec<(ValueKind, String)> {
    let search = search.trim().to_lowercase();
    [(ValueKind::Genre, &values.genres), (ValueKind::Tag, &values.tags)]
        .into_iter()
        .flat_map(|(kind, list)| list.iter().map(move |value| (kind, value)))
        .filter(|(_, value)| value.to_lowercase().contains(&search))
        .map(|(kind, value)| (kind, value.clone()))
        .collect()
}

fn lists(view: &LibraryView, kind: ValueKind) -> (&Vec<String>, &Vec<String>) {
    match kind {
        ValueKind::Genre => (&view.genres, &view.exclude_genres),
        ValueKind::Tag => (&view.tags, &view.exclude_tags),
    }
}

fn lists_mut(view: &mut LibraryView, kind: ValueKind) -> (&mut Vec<String>, &mut Vec<String>) {
    match kind {
        ValueKind::Genre => (&mut view.genres, &mut view.exclude_genres),
        ValueKind::Tag => (&mut view.tags, &mut view.exclude_tags),
    }
}

pub fn mark(view: &LibraryView, kind: ValueKind, value: &str) -> Mark {
    let (included, excluded) = lists(view, kind);
    if included.iter().any(|v| v == value) {
        Mark::Included
    } else if excluded.iter().any(|v| v == value) {
        Mark::Excluded
    } else {
        Mark::Off
    }
}

/// Off, included, excluded, and off again.
pub fn cycle(view: &mut LibraryView, kind: ValueKind, value: &str) {
    let now = mark(view, kind, value);
    let (included, excluded) = lists_mut(view, kind);
    included.retain(|v| v != value);
    excluded.retain(|v| v != value);
    match now {
        Mark::Off => included.push(value.to_owned()),
        Mark::Included => excluded.push(value.to_owned()),
        Mark::Excluded => {}
    }
}

/// Lets a value go, whichever way it was chosen.
pub fn set_off(view: &mut LibraryView, kind: ValueKind, value: &str) {
    let (included, excluded) = lists_mut(view, kind);
    included.retain(|v| v != value);
    excluded.retain(|v| v != value);
}

/// What a chosen value says in a summary: its name, and whether it excludes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueSummary {
    pub value: String,
    pub excluded: bool,
}

/// What the genres and tags filter says: nothing chosen, one value, two, or a count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Summary {
    Empty,
    One(ValueSummary),
    Two(ValueSummary, ValueSummary),
    Many(usize),
}

/// The filter's summary from the chosen values, in the same order as [`chosen`].
pub fn summary(view: &LibraryView) -> Summary {
    let describe = |(_, value, mark): &(ValueKind, String, Mark)| ValueSummary {
        value: value.clone(),
        excluded: *mark == Mark::Excluded,
    };
    match chosen(view).as_slice() {
        [] => Summary::Empty,
        [one] => Summary::One(describe(one)),
        [first, second] => Summary::Two(describe(first), describe(second)),
        many => Summary::Many(many.len()),
    }
}

/// The remembered choices alone, before the library's offered values arrive.
pub fn view_values(view: &LibraryView) -> FilterValues {
    FilterValues {
        genres: view.genres.iter().chain(&view.exclude_genres).cloned().collect(),
        tags: view.tags.iter().chain(&view.exclude_tags).cloned().collect(),
        ratings: view.rating.iter().cloned().collect(),
    }
}

/// The values the library offers, with the view's remembered choices kept listed when the
/// library no longer reports them; a list extended that way is sorted by lowercase.
pub fn offered(values: FilterValues, view: &LibraryView) -> FilterValues {
    let merge = |mut found: Vec<String>, chosen: Vec<String>| {
        let missing: Vec<String> = chosen.into_iter().filter(|value| !found.contains(value)).collect();
        if !missing.is_empty() {
            found.extend(missing);
            found.sort_by_key(|value| value.to_lowercase());
        }
        found
    };
    let chosen_genres: Vec<String> = view.genres.iter().chain(&view.exclude_genres).cloned().collect();
    let chosen_tags: Vec<String> = view.tags.iter().chain(&view.exclude_tags).cloned().collect();
    let chosen_ratings: Vec<String> = view.rating.iter().cloned().collect();
    FilterValues {
        genres: merge(values.genres, chosen_genres),
        tags: merge(values.tags, chosen_tags),
        ratings: merge(values.ratings, chosen_ratings),
    }
}

/// The year menu keys the library offers, with a remembered year the library no longer has
/// kept listed after them.
pub fn offered_years(years: &[i32], view: &LibraryView) -> Vec<String> {
    let mut keys = year_choices(years);
    if let Some(year) = &view.year
        && !keys.contains(year)
    {
        keys.push(year.clone());
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::{FilterValues, Mark, ValueKind, chosen, cycle, mark, matching, set_off};
    use crate::config::LibraryView;

    #[test]
    fn a_pill_cycles_through_include_exclude_and_off() {
        let mut view = LibraryView::default();
        assert_eq!(mark(&view, ValueKind::Genre, "Drama"), Mark::Off);
        cycle(&mut view, ValueKind::Genre, "Drama");
        assert_eq!(view.genres, ["Drama"]);
        cycle(&mut view, ValueKind::Genre, "Drama");
        assert!(view.genres.is_empty());
        assert_eq!(view.exclude_genres, ["Drama"]);
        cycle(&mut view, ValueKind::Genre, "Drama");
        assert_eq!(mark(&view, ValueKind::Genre, "Drama"), Mark::Off);
        assert!(view.exclude_genres.is_empty());
        // The kinds are apart: a tag of the same name is its own.
        cycle(&mut view, ValueKind::Tag, "Drama");
        assert_eq!(mark(&view, ValueKind::Genre, "Drama"), Mark::Off);
        assert_eq!(mark(&view, ValueKind::Tag, "Drama"), Mark::Included);
    }

    #[test]
    fn the_search_narrows_both_kinds() {
        let values = FilterValues {
            genres: vec!["Comedy".to_owned(), "Documentary".to_owned()],
            tags: vec!["test pattern".to_owned(), "multi-version".to_owned()],
            ratings: Vec::new(),
        };
        assert_eq!(matching(&values, "").len(), 4);
        assert_eq!(
            matching(&values, " PATT "),
            [(ValueKind::Tag, "test pattern".to_owned())]
        );
        assert_eq!(matching(&values, "do"), [(ValueKind::Genre, "Documentary".to_owned())]);
        assert!(matching(&values, "western").is_empty());
    }

    #[test]
    fn chosen_values_keep_include_exclude_and_kind_order() {
        let view = LibraryView {
            genres: vec!["Comedy".into(), "Drama".into()],
            tags: vec!["Kids".into()],
            exclude_genres: vec!["Horror".into()],
            exclude_tags: vec!["4K".into(), "Remake".into()],
            ..LibraryView::default()
        };
        assert_eq!(
            chosen(&view),
            [
                (ValueKind::Genre, "Comedy".into(), Mark::Included),
                (ValueKind::Genre, "Drama".into(), Mark::Included),
                (ValueKind::Tag, "Kids".into(), Mark::Included),
                (ValueKind::Genre, "Horror".into(), Mark::Excluded),
                (ValueKind::Tag, "4K".into(), Mark::Excluded),
                (ValueKind::Tag, "Remake".into(), Mark::Excluded),
            ]
        );
    }

    #[test]
    fn the_summary_names_the_chosen_values() {
        let mut view = LibraryView::default();
        assert_eq!(super::summary(&view), super::Summary::Empty);
        view.genres.push("Comedy".into());
        view.exclude_tags.push("4K".into());
        assert_eq!(
            super::summary(&view),
            super::Summary::Two(
                super::ValueSummary {
                    value: "Comedy".into(),
                    excluded: false,
                },
                super::ValueSummary {
                    value: "4K".into(),
                    excluded: true,
                },
            )
        );
        view.tags.push("Kids".into());
        assert_eq!(super::summary(&view), super::Summary::Many(3));
    }

    #[test]
    fn remembered_values_stay_offered_when_the_library_lost_them() {
        let view = LibraryView {
            genres: vec!["Western".into()],
            exclude_genres: vec!["Horror".into()],
            exclude_tags: vec!["Old".into()],
            rating: Some("R".into()),
            year: Some("1990s".into()),
            ..LibraryView::default()
        };
        let values = FilterValues {
            genres: vec!["Drama".into(), "Comedy".into()],
            tags: vec!["Tag".into()],
            ratings: vec!["PG-13".into()],
        };
        let offered = super::offered(values, &view);
        assert_eq!(offered.genres, ["Comedy", "Drama", "Horror", "Western"]);
        assert_eq!(offered.tags, ["Old", "Tag"]);
        assert_eq!(offered.ratings, ["PG-13", "R"]);
        assert_eq!(
            super::offered_years(&[2024, 2023], &view),
            ["2020s", "2024", "2023", "1990s"]
        );
        // Without a missing choice the server's order stands.
        let plain = super::offered(
            FilterValues {
                genres: vec!["Zeta".into(), "Alpha".into()],
                ..FilterValues::default()
            },
            &LibraryView::default(),
        );
        assert_eq!(plain.genres, ["Zeta", "Alpha"]);
        assert_eq!(super::view_values(&view).genres, ["Western", "Horror"]);
    }

    #[test]
    fn release_clears_a_value_whichever_way_it_was_chosen() {
        let mut view = LibraryView::default();
        view.genres.push("Drama".into());
        set_off(&mut view, ValueKind::Genre, "Drama");
        assert_eq!(mark(&view, ValueKind::Genre, "Drama"), Mark::Off);
        assert!(view.genres.is_empty() && view.exclude_genres.is_empty());

        view.exclude_genres.push("Drama".into());
        set_off(&mut view, ValueKind::Genre, "Drama");
        assert_eq!(mark(&view, ValueKind::Genre, "Drama"), Mark::Off);
        assert!(view.genres.is_empty() && view.exclude_genres.is_empty());
    }
}
