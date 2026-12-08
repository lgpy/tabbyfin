//! A person as a pastel circle with their initial, for where there's no picture: a saved
//! account on the sign-in screen, and anywhere else a user is listed. A cast card without a
//! photo takes the same pastel (colour).

use std::hash::{DefaultHasher, Hash, Hasher};

use rune::tok::type_;
use rune::{Color, El, el, text};

use crate::theme::Tokens;

/// A circle of `radius` with `name`'s initial in it, in their pastel.
pub fn circle(name: &str, radius: f32, tokens: &Tokens) -> El {
    let mut style = type_::BODY;
    style.size = radius * 0.95;
    el()
        .key("avatar")
        .size(radius * 2., radius * 2.)
        .radius(radius)
        .fill(colour(tokens, name))
        .center()
        .child(text(initial(name)).font(style).color(tokens.avatar_foreground))
}

/// `name`'s pastel: their avatar's colour, and the fill of a person card without a picture.
pub fn colour(tokens: &Tokens, name: &str) -> Color {
    tokens.avatars[colour_index(name, tokens.avatars.len())]
}

/// The first letter of `name`, upper-cased, or "?" for an empty one.
pub fn initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
}

/// Which of `count` colours `name` gets. `DefaultHasher::new` uses fixed keys, so this is the
/// same in every run (and so the same colour the egui version picked).
fn colour_index(name: &str, count: usize) -> usize {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    (hasher.finish() % count as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::{colour_index, initial};

    #[test]
    fn the_initial_is_the_first_letter_upper_cased() {
        assert_eq!(initial("dev"), "D");
        assert_eq!(initial("  émile"), "É");
        assert_eq!(initial(""), "?");
    }

    #[test]
    fn a_name_keeps_its_colour() {
        assert_eq!(colour_index("dev", 5), colour_index("dev", 5));
        assert!(colour_index("alex", 5) < 5);
    }
}