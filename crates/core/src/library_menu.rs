//! Pure library menu and jump-bar policy.
//!
//! Shells own server queries, localized labels, scrolling, and key/pointer dispatch. This module
//! owns menu-index selection, year/decade keys, jump targets, and sort-name letter grouping.

/// The value picked from an "any, then `values`" menu; `None` for "any" or an invalid index.
pub fn menu_choice(values: &[String], index: i32) -> Option<String> {
    let index = usize::try_from(index.checked_sub(1)?).ok()?;
    values.get(index).cloned()
}

/// Year menu keys, newest first: each year, preceded by its decade ("2020s") when the library
/// has more than one year from it.
pub fn year_choices(years: &[i32]) -> Vec<String> {
    let mut years = years.to_vec();
    years.sort_unstable_by(|a, b| b.cmp(a));
    years.dedup();
    let decade = |year: i32| year - year.rem_euclid(10);
    let mut keys = Vec::new();
    for (i, &year) in years.iter().enumerate() {
        let starts_decade = i == 0 || decade(years[i - 1]) != decade(year);
        if starts_decade && years.iter().filter(|&&y| decade(y) == decade(year)).count() > 1 {
            keys.push(format!("{}s", decade(year)));
        }
        keys.push(year.to_string());
    }
    keys
}

/// The years a year menu key covers, or none when the key or decade range is invalid.
pub fn years_of(key: &str) -> Vec<i32> {
    match key.strip_suffix('s').and_then(|decade| decade.parse::<i32>().ok()) {
        Some(decade) => decade
            .checked_add(10)
            .map(|end| (decade..end).collect())
            .unwrap_or_default(),
        None => key.parse().ok().into_iter().collect(),
    }
}

/// Where a letter of the jump bar scrolls to.
#[derive(Debug, PartialEq)]
pub enum Jump {
    Top,
    Bottom,
    /// Past the names that sort before this letter (counted by the server).
    After(char),
}

/// `#` is the first row ascending and the last descending. A letter starts where the names
/// before it end; descending, that's after every name from the next letter on.
pub fn jump_target(letter: char, descending: bool) -> Jump {
    match (letter, descending) {
        ('#', false) | ('Z', true) => Jump::Top,
        ('#', true) => Jump::Bottom,
        (letter, false) => Jump::After(letter),
        (letter, true) => Jump::After(char::from(letter as u8 + 1)),
    }
}

/// Where a jump lands: `before` names sort before the letter's first name (or after its last
/// descending) out of `total`, clamped to the grid's last item.
pub fn jump_land(before: usize, total: usize, descending: bool) -> usize {
    let index = if descending {
        total.saturating_sub(before)
    } else {
        before
    };
    index.min(total.saturating_sub(1))
}

/// The jump bar's letter for `name`: its first letter once a leading article is dropped (as
/// Jellyfin's sort names drop "The", "A" and "An"), in capitals, or `#` when that isn't a
/// letter from A to Z.
pub fn letter_of(name: &str) -> char {
    let trimmed = name.trim_start();
    let lower = trimmed.to_lowercase();
    let rest = ["the ", "an ", "a "]
        .iter()
        .find(|article| lower.starts_with(*article) && trimmed.len() > article.len())
        .map_or(trimmed, |article| trimmed[article.len()..].trim_start());
    match rest.chars().next() {
        Some(first) if first.is_ascii_alphabetic() => first.to_ascii_uppercase(),
        _ => '#',
    }
}

#[cfg(test)]
mod tests {
    use super::{Jump, jump_target, letter_of, menu_choice as chosen, year_choices, years_of};

    #[test]
    fn a_name_is_under_its_first_letter_past_an_article() {
        assert_eq!(letter_of("Amber Tide"), 'A');
        assert_eq!(letter_of("the Matrix"), 'M');
        assert_eq!(letter_of("An Unexpected Turn"), 'U');
        assert_eq!(letter_of("A"), 'A');
        assert_eq!(letter_of("Annie"), 'A');
        assert_eq!(letter_of("2001: A Space Odyssey"), '#');
        assert_eq!(letter_of("\u{c9}t\u{e9}"), '#');
    }

    #[test]
    fn letters_jump_past_the_names_before_them() {
        assert_eq!(jump_target('#', false), Jump::Top);
        assert_eq!(jump_target('M', false), Jump::After('M'));
        assert_eq!(jump_target('#', true), Jump::Bottom);
        assert_eq!(jump_target('M', true), Jump::After('N'));
        assert_eq!(jump_target('Z', true), Jump::Top);
    }

    #[test]
    fn a_descending_jump_lands_before_the_letter_and_ascending_on_it() {
        use super::jump_land;
        assert_eq!(jump_land(5, 20, false), 5);
        assert_eq!(jump_land(5, 20, true), 15);
        // Descending past the end of the grid lands on the last item, never past it.
        assert_eq!(jump_land(25, 20, true), 0);
        assert_eq!(jump_land(0, 20, true), 19);
        assert_eq!(jump_land(5, 0, false), 0);
        assert_eq!(jump_land(5, 20, false), 5);
    }

    #[test]
    fn years_are_grouped_under_decades_with_more_than_one() {
        assert_eq!(
            year_choices(&[2024, 1999, 2025, 2024]),
            ["2020s", "2025", "2024", "1999"]
        );
        assert_eq!(year_choices(&[]), Vec::<String>::new());
        assert_eq!(years_of("2020s"), (2020..2030).collect::<Vec<_>>());
        assert_eq!(years_of("1999"), [1999]);
        assert_eq!(years_of("nonsense"), Vec::<i32>::new());
    }

    #[test]
    fn the_first_choice_is_any() {
        let values = ["Comedy".to_owned(), "Drama".to_owned()];
        assert_eq!(chosen(&values, 0), None);
        assert_eq!(chosen(&values, 2).as_deref(), Some("Drama"));
        assert_eq!(chosen(&values, 3), None);
    }

    #[test]
    fn invalid_menu_indices_return_none_without_overflow() {
        let values = ["Comedy".to_owned(), "Drama".to_owned()];
        assert_eq!(chosen(&values, 1).as_deref(), Some("Comedy"));
        for index in [i32::MIN, -1, 0, 3] {
            assert_eq!(chosen(&values, index), None, "index {index}");
        }
        assert_eq!(chosen(&[], 1), None);
    }

    #[test]
    fn a_decade_range_that_overflows_returns_no_years() {
        let key = format!("{}s", i32::MAX);
        assert!(years_of(&key).is_empty());
    }
}
