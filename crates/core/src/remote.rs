//! Remote-control play-request policy shared by playback shells.
//!
//! Websocket handling, item fetches, queue mutation, and playback stay at the shell edge.

use jellyfin::PlayCommand;
use jellyfin::models::BaseItemDto;

/// How a play request places its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Now,
    Shuffled,
    Next,
    Last,
}

/// The fetched items in the requested order (the server returns them in its own), leaving
/// out ids it didn't return.
pub fn in_order(ids: &[String], items: Vec<BaseItemDto>) -> Vec<BaseItemDto> {
    let mut items: Vec<Option<BaseItemDto>> = items.into_iter().map(Some).collect();
    ids.iter()
        .filter_map(|id| {
            items
                .iter_mut()
                .find(|item| item.as_ref().is_some_and(|i| &i.id == id))?
                .take()
        })
        .collect()
}

/// How a `Play` request places its items; `None` for the commands that aren't for this app
/// (instant mixes are for music).
pub fn placement(command: PlayCommand) -> Option<Placement> {
    match command {
        PlayCommand::PlayNow => Some(Placement::Now),
        PlayCommand::PlayShuffle => Some(Placement::Shuffled),
        PlayCommand::PlayNext => Some(Placement::Next),
        PlayCommand::PlayLast => Some(Placement::Last),
        PlayCommand::PlayInstantMix | PlayCommand::Other => None,
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::PlayCommand;
    use jellyfin::models::BaseItemDto;

    use super::{Placement, in_order, placement};

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id })).expect("item")
    }

    #[test]
    fn items_keep_the_requested_order() {
        let ids = ["c", "a", "b", "gone"].map(String::from);
        let items = in_order(&ids, vec![item("a"), item("b"), item("c")]);
        let order: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(order, ["c", "a", "b"]);
    }

    #[test]
    fn play_commands_place_their_items() {
        assert_eq!(placement(PlayCommand::PlayNow), Some(Placement::Now));
        assert_eq!(placement(PlayCommand::PlayShuffle), Some(Placement::Shuffled));
        assert_eq!(placement(PlayCommand::PlayNext), Some(Placement::Next));
        assert_eq!(placement(PlayCommand::PlayLast), Some(Placement::Last));
        // Instant mixes are for music, and unknown commands aren't ours to act on.
        assert_eq!(placement(PlayCommand::PlayInstantMix), None);
        assert_eq!(placement(PlayCommand::Other), None);
    }
}
