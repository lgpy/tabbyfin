//! Text for cards and pages (titles, episode labels, times, runtimes), the poster and
//! landscape image requests a card makes, and the loading state pages keep. The cards and
//! shelves themselves are `widgets/card.rs` and `widgets/shelf.rs`.

pub use tabbyfin_i18n::item_text::*;

/// Poster and landscape card sizes at their default scale, and the space between cards.
pub const POSTER_W: f32 = 150.;
pub const POSTER_H: f32 = 225.;
pub const LANDSCAPE_W: f32 = 260.;
pub const LANDSCAPE_H: f32 = 146.;
pub const CARD_GAP: f32 = 16.;
/// Height of the text block under a card (title + subtitle lines).
pub const CARD_TEXT_H: f32 = 44.;

/// What a page shows while its data loads, once it's there, or after the request failed (with
/// the message for the user).
#[derive(Debug, Default)]
pub enum Load<T> {
    #[default]
    Loading,
    Loaded(T),
    Failed(String),
}

#[cfg(test)]
mod tests {
    use super::{is_placeholder_episode_name, kind_label};

    /// Every kind Jellyfin's `PersonKind` has, bar `Actor` and `Unknown`, reads as a message.
    #[test]
    fn the_credit_kinds_of_a_cast_row_have_messages() {
        for kind in [
            "Director",
            "Writer",
            "Producer",
            "GuestStar",
            "Composer",
            "Conductor",
            "Lyricist",
            "Arranger",
            "Engineer",
            "Mixer",
            "Remixer",
            "Creator",
            "Artist",
            "AlbumArtist",
            "Author",
            "Illustrator",
            "Penciller",
            "Inker",
            "Colorist",
            "Letterer",
            "CoverArtist",
            "Editor",
            "Translator",
        ] {
            let label = kind_label(kind);
            assert!(!label.starts_with("person-") && !label.is_empty(), "{kind}: {label}");
        }
        assert_eq!(kind_label("Actor"), "Actor");
        assert_eq!(kind_label("CoverArtist"), "Cover artist");
    }

    #[test]
    fn jellyfins_names_for_untitled_episodes() {
        assert!(is_placeholder_episode_name("Episode 3"));
        assert!(is_placeholder_episode_name("episode 03"));
        assert!(!is_placeholder_episode_name("Episode"));
        assert!(!is_placeholder_episode_name("Episode IV"));
        assert!(!is_placeholder_episode_name("Frozen Bonds"));
        assert!(!is_placeholder_episode_name("Episode 3: The Return"));
    }
}
