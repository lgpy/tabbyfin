//! A person without a picture: their initials on a pastel picked by their name.

use std::hash::{DefaultHasher, Hash, Hasher};

/// The first letter of `name`, upper-cased, or "?" for an empty one.
pub fn initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
}

/// The first letters of up to two words of `name`, for a portrait without a picture.
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect()
}

/// How many pastels the avatars come in.
pub const PALETTE: usize = 5;

/// Which of `count` pastel colours `name` gets. `DefaultHasher::new` uses fixed keys, so this
/// is the same in every run.
pub fn colour_index(name: &str, count: usize) -> usize {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    (hasher.finish() % count as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::{colour_index, initial, initials};

    #[test]
    fn the_initial_is_the_first_letter_upper_cased() {
        assert_eq!(initial("dev"), "D");
        assert_eq!(initial("  émile"), "É");
        assert_eq!(initial(""), "?");
    }

    #[test]
    fn a_portrait_has_the_first_letters_of_two_words() {
        assert_eq!(initials("Ada Lovelace"), "AL");
        assert_eq!(initials("  Ada   Byron Lovelace "), "AB");
        assert_eq!(initials("Ada"), "A");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn a_name_keeps_its_colour() {
        assert_eq!(colour_index("dev", 5), colour_index("dev", 5));
        assert!(colour_index("alex", 5) < 5);
        assert_eq!(colour_index("someone", 1), 0);
    }
}
