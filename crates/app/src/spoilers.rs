//! Spoiler protection: with it on, an episode that hasn't been watched shows its blurhash
//! placeholder where its thumbnail would be, and hides its overview, wherever a card or row
//! lists it (season lists, Next Up, search results). The episode's own page shows everything.
//!
//! The setting is the account's (`Services::spoiler_protection`, from the config), so widgets
//! ask through the services they already hold; Settings flips the field with the save.

use jellyfin::models::{BaseItemDto, BaseItemKind};

use crate::item_menu::{is_played, resume_point};
use crate::services::Services;

impl Services {
    /// Whether the picture and summary of `item` should stay hidden: the protection is on and it
    /// is an episode not yet watched. One that's been started has been seen in part, so it shows.
    pub fn hides_spoiler(&self, item: &BaseItemDto) -> bool {
        self.spoiler_protection && is_spoiler(item)
    }
}

/// An episode that hasn't been watched or started.
pub fn is_spoiler(item: &BaseItemDto) -> bool {
    item.kind == BaseItemKind::Episode && !is_played(item) && resume_point(item).is_none()
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;

    use super::is_spoiler;

    fn item(kind: &str, played: bool, ticks: i64) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": "x",
            "Name": "x",
            "Type": kind,
            "UserData": { "Played": played, "PlaybackPositionTicks": ticks },
        }))
        .expect("an item")
    }

    #[test]
    fn only_unwatched_unstarted_episodes_are_spoilers() {
        assert!(is_spoiler(&item("Episode", false, 0)));
        assert!(!is_spoiler(&item("Episode", true, 0)));
        assert!(!is_spoiler(&item("Episode", false, 600_000_000)));
        assert!(!is_spoiler(&item("Movie", false, 0)));
    }
}
