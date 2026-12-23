//! Pure item decisions: played and favorite state, resume points and progress, action eligibility,
//! spoiler visibility, and the first episode to play. Server fetches, playlist edits, and
//! presentation stay in shells.

use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind};

#[derive(Debug, Clone, Copy)]
pub enum Mark {
    Played(bool),
    Favorite(bool),
}

impl Mark {
    /// Whether `item` already shows this.
    pub fn shown_on(self, item: &BaseItemDto) -> bool {
        match self {
            Mark::Played(played) => is_played(item) == played,
            Mark::Favorite(favorite) => is_favorite(item) == favorite,
        }
    }

    /// Shows this on `item`, ahead of the server. The rest of its user data (a played item's
    /// resume point) comes with the reload that follows.
    pub fn apply(self, item: &mut BaseItemDto) {
        let data = item.user_data.get_or_insert_default();
        match self {
            Mark::Played(played) => data.played = played,
            Mark::Favorite(favorite) => data.is_favorite = favorite,
        }
    }

    pub fn undone(self) -> Mark {
        match self {
            Mark::Played(played) => Mark::Played(!played),
            Mark::Favorite(favorite) => Mark::Favorite(!favorite),
        }
    }
}

pub fn is_played(item: &BaseItemDto) -> bool {
    item.user_data.as_ref().is_some_and(|d| d.played)
}

pub fn is_favorite(item: &BaseItemDto) -> bool {
    item.user_data.as_ref().is_some_and(|d| d.is_favorite)
}

/// Where playback would resume, if it's partway through.
pub fn resume_point(item: &BaseItemDto) -> Option<Ticks> {
    item.user_data
        .as_ref()
        .map(|d| d.playback_position_ticks)
        .filter(|t| t.0 > 0)
}

/// How far through the item is, as a 0–1 fraction for a progress indicator. Only a partial
/// percentage gets a bar: missing, empty, complete, and invalid values have no fraction.
pub fn progress(item: &BaseItemDto) -> Option<f32> {
    let percentage = item.user_data.as_ref()?.played_percentage?;
    (percentage > 0. && percentage < 100.).then_some((percentage / 100.) as f32)
}

/// An episode that hasn't been watched or started.
pub fn is_spoiler(item: &BaseItemDto) -> bool {
    item.kind == BaseItemKind::Episode && !is_played(item) && resume_point(item).is_none()
}

/// Whether a list should hide `item`'s picture and summary: spoiler protection is on and
/// `item` is an episode not yet watched or started.
pub fn hides_spoiler(item: &BaseItemDto, hide_spoilers: bool) -> bool {
    hide_spoilers && is_spoiler(item)
}

pub fn is_playable(item: &BaseItemDto) -> bool {
    matches!(
        item.kind,
        BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video
    )
}

/// The episode a series' or season's Play starts, out of its episodes in order: the first
/// that isn't watched (resumed if it's partway), or the first if they all are. Specials
/// (season 0) only count when there's nothing else, as with Jellyfin's web client.
pub fn first_unwatched(episodes: &[BaseItemDto]) -> Option<&BaseItemDto> {
    let regular: Vec<_> = episodes.iter().filter(|e| e.parent_index_number != Some(0)).collect();
    let candidates = if regular.is_empty() {
        episodes.iter().collect()
    } else {
        regular
    };
    candidates
        .iter()
        .find(|e| !is_played(e))
        .or(candidates.first())
        .copied()
}

/// Movies, episodes and what holds episodes can go in a playlist.
pub fn can_add_to_playlist(item: &BaseItemDto) -> bool {
    is_playable(item) || matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season)
}

/// Movies and episodes are what the server's subtitle providers have subtitles for.
pub fn can_search_subtitles(item: &BaseItemDto) -> bool {
    matches!(item.kind, BaseItemKind::Movie | BaseItemKind::Episode)
}

/// What has watched and favorite state worth setting from a card.
pub fn can_mark(item: &BaseItemDto) -> bool {
    can_add_to_playlist(item) || item.kind == BaseItemKind::BoxSet
}

/// What *Play next* and *Add to queue* take: an item, or what holds items to play in order.
pub fn can_queue(item: &BaseItemDto) -> bool {
    is_playable(item)
        || matches!(
            item.kind,
            BaseItemKind::Series | BaseItemKind::Season | BaseItemKind::BoxSet | BaseItemKind::Playlist
        )
}

#[cfg(test)]
mod tests {
    use jellyfin::Ticks;
    use jellyfin::models::BaseItemDto;

    use super::{
        Mark, can_add_to_playlist, can_mark, can_queue, can_search_subtitles, first_unwatched, hides_spoiler,
        is_favorite, is_playable, is_played, is_spoiler, progress, resume_point,
    };

    fn item(kind: &str, played: bool, favorite: bool, ticks: i64) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": "x",
            "Name": "x",
            "Type": kind,
            "UserData": { "Played": played, "PlaybackPositionTicks": ticks, "IsFavorite": favorite },
        }))
        .expect("an item")
    }

    fn episode(id: &str, season: i32, played: bool) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": id,
            "Type": "Episode",
            "ParentIndexNumber": season,
            "UserData": { "Played": played, "PlaybackPositionTicks": 0, "IsFavorite": false },
        }))
        .expect("episode")
    }

    fn pick(episodes: &[BaseItemDto]) -> Option<&str> {
        first_unwatched(episodes).map(|e| e.id.as_str())
    }

    #[test]
    fn plays_the_first_unwatched_episode() {
        let episodes = [episode("a", 1, true), episode("b", 1, false), episode("c", 2, false)];
        assert_eq!(pick(&episodes), Some("b"));
    }

    #[test]
    fn starts_over_when_everything_is_watched() {
        let episodes = [episode("a", 1, true), episode("b", 1, true)];
        assert_eq!(pick(&episodes), Some("a"));
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn skips_specials_unless_there_is_nothing_else() {
        let episodes = [
            episode("special", 0, false),
            episode("a", 1, true),
            episode("b", 1, false),
        ];
        assert_eq!(pick(&episodes), Some("b"));
        let watched = [episode("special", 0, false), episode("a", 1, true)];
        assert_eq!(pick(&watched), Some("a"));
        assert_eq!(pick(&[episode("special", 0, false)]), Some("special"));
    }

    #[test]
    fn only_unwatched_unstarted_episodes_are_spoilers() {
        assert!(is_spoiler(&item("Episode", false, false, 0)));
        assert!(is_spoiler(&item("Episode", false, false, -1)));
        assert!(!is_spoiler(&item("Episode", true, false, 0)));
        assert!(!is_spoiler(&item("Episode", false, false, 600_000_000)));
        assert!(!is_spoiler(&item("Movie", false, false, 0)));
    }

    #[test]
    fn spoilers_are_hidden_only_where_the_setting_is_on() {
        let episode = item("Episode", false, false, 0);
        assert!(!hides_spoiler(&episode, false));
        assert!(hides_spoiler(&episode, true));
        assert!(!hides_spoiler(&item("Episode", true, false, 0), true), "watched");
        assert!(!hides_spoiler(&item("Episode", false, false, 1), true), "started");
        assert!(!hides_spoiler(&item("Movie", false, false, 0), true), "not an episode");
    }

    #[test]
    fn progress_is_only_a_partial_played_percentage() {
        let with_percentage = |value: Option<f64>| -> BaseItemDto {
            serde_json::from_value(serde_json::json!({
                "Id": "x",
                "Name": "x",
                "Type": "Movie",
                "UserData": { "PlayedPercentage": value },
            }))
            .expect("an item")
        };
        let without_data: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "x",
            "Name": "x",
            "Type": "Movie",
        }))
        .expect("an item without user data");
        assert_eq!(progress(&without_data), None);
        assert_eq!(progress(&with_percentage(None)), None);
        for value in [0., 100., -1., 101., f64::NAN, f64::INFINITY] {
            assert_eq!(progress(&with_percentage(Some(value))), None, "{value}");
        }
        assert_eq!(progress(&with_percentage(Some(50.))), Some(0.5));
    }

    #[test]
    fn user_data_and_action_predicates_preserve_menu_rules() {
        let movie = item("Movie", true, true, 123);
        assert!(is_played(&movie));
        assert!(is_favorite(&movie));
        assert_eq!(resume_point(&movie), Some(Ticks(123)));
        assert_eq!(resume_point(&item("Movie", false, false, 0)), None);
        assert_eq!(resume_point(&item("Movie", false, false, -1)), None);

        let without_data: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "x",
            "Name": "x",
            "Type": "Movie",
        }))
        .expect("an item without user data");
        assert!(!is_played(&without_data));
        assert!(!is_favorite(&without_data));
        assert_eq!(resume_point(&without_data), None);

        let cases = [
            ("Movie", true, true, true, true, true),
            ("Episode", true, true, true, true, true),
            ("Video", true, true, false, true, true),
            ("Series", false, true, false, true, true),
            ("Season", false, true, false, true, true),
            ("BoxSet", false, false, false, true, true),
            ("Playlist", false, false, false, false, true),
            ("Folder", false, false, false, false, false),
        ];
        for (kind, playable, playlist, subtitles, mark, queue) in cases {
            let item = item(kind, false, false, 0);
            assert_eq!(is_playable(&item), playable, "{kind}: playable");
            assert_eq!(can_add_to_playlist(&item), playlist, "{kind}: playlist");
            assert_eq!(can_search_subtitles(&item), subtitles, "{kind}: subtitles");
            assert_eq!(can_mark(&item), mark, "{kind}: mark");
            assert_eq!(can_queue(&item), queue, "{kind}: queue");
        }
    }

    #[test]
    fn marks_show_apply_and_undo_only_their_own_user_data() {
        let mut movie = item("Movie", false, false, 99);
        let played = Mark::Played(true);
        assert!(!played.shown_on(&movie));
        played.apply(&mut movie);
        assert!(played.shown_on(&movie));
        assert!(is_played(&movie));
        assert!(!is_favorite(&movie));
        assert_eq!(resume_point(&movie), Some(Ticks(99)));
        assert!(matches!(played.undone(), Mark::Played(false)));
        played.undone().apply(&mut movie);
        assert!(!is_played(&movie));
        assert_eq!(resume_point(&movie), Some(Ticks(99)));

        let favorite = Mark::Favorite(true);
        assert!(!favorite.shown_on(&movie));
        favorite.apply(&mut movie);
        assert!(favorite.shown_on(&movie));
        assert!(is_favorite(&movie));
        assert!(!is_played(&movie));
        assert!(matches!(favorite.undone(), Mark::Favorite(false)));
    }
}
