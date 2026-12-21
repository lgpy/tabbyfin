//!
//! This is a state/input/element harness, not a production card, menu, or visual design. The
//! shell supplies the Jellyfin item, queueing flag, and key mapping; core owns user-data marks,
//! resume/progress/spoiler predicates, and action availability. Element order is only fixture
//! inspection order, not the egui menu's ordering. No server request or download is made.

use jellyfin::models::BaseItemDto;
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, el, text};
use tabbyfin_core::item_menu::{
    Mark, can_add_to_playlist, can_mark, can_queue, can_search_subtitles, is_favorite, is_playable, is_played,
    is_spoiler, progress, resume_point,
};

/// Shell-owned item and queueing inputs. Tests and other shells can replace them between frames.
#[derive(Default)]
pub struct State {
    pub item: BaseItemDto,
    pub queueing: bool,
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let item = &state.item;
    let mut page = col();
    page = page.child(
        text(if is_played(item) { "played" } else { "unplayed" }).key(if is_played(item) {
            "mark-played"
        } else {
            "mark-unplayed"
        }),
    );
    page = page.child(
        text(if is_favorite(item) { "favorite" } else { "not favorite" }).key(if is_favorite(item) {
            "mark-favorite"
        } else {
            "mark-not-favorite"
        }),
    );
    if let Some(position) = resume_point(item) {
        page = page.child(text(position.0.to_string()).key(format!("resume-{}", position.0)));
    }
    if let Some(fraction) = progress(item) {
        page = page.child(el().key("progress").size(240.0 * fraction, 4.0));
    }
    if is_spoiler(item) {
        page = page.child(text("spoiler").key("spoiler"));
    }
    // This is a fixed inspection order, not a proposed production menu order.
    let actions = [
        (is_playable(item), "action-play"),
        (can_add_to_playlist(item), "action-playlist"),
        (can_search_subtitles(item), "action-subtitles"),
        (can_mark(item), "action-mark"),
        (state.queueing && can_queue(item), "action-queue"),
    ];
    for (available, key) in actions {
        if available {
            page = page.child(text(key).key(key));
        }
    }
    page
}

/// Enter and `f` are only shell key mappings; core owns the mark and its optimistic application.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    if !can_mark(&state.item) {
        return false;
    }
    let mark = match &event.key {
        Key::Enter => Mark::Played(!is_played(&state.item)),
        Key::Text(text) if text.eq_ignore_ascii_case("f") => Mark::Favorite(!is_favorite(&state.item)),
        _ => return false,
    };
    debug_assert!(!mark.shown_on(&state.item), "the key asks for the opposite mark");
    mark.apply(&mut state.item);
    true
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new("Tabbyfin Rune item menu harness", (320.0, 240.0), State::default, view)
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;
    use rune::{Env, Mods};
    use serde_json::json;

    use super::*;

    fn item(kind: &str, played: bool, favorite: bool, ticks: i64, percentage: Option<f64>) -> BaseItemDto {
        serde_json::from_value(json!({
            "Id": "x",
            "Name": "x",
            "Type": kind,
            "UserData": {
                "Played": played,
                "PlaybackPositionTicks": ticks,
                "IsFavorite": favorite,
                "PlayedPercentage": percentage,
            },
        }))
        .expect("an item")
    }

    fn runtime(state: State) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(state)
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn redraw(rt: &mut rune::Runtime<State>) {
        rt.step_headless(0.0);
    }

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    fn width(rt: &rune::Runtime<State>, key: &str) -> f32 {
        rt.elements()
            .into_iter()
            .find(|element| !element.exiting && element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing live element {key}"))
            .rect[2]
    }

    #[test]
    fn user_data_drives_marks_resume_progress_and_action_elements() {
        let mut rt = runtime(State {
            item: item("Movie", true, true, 123, Some(50.0)),
            queueing: true,
        });
        assert_eq!(keys(&rt, "mark-"), ["mark-played", "mark-favorite"]);
        assert_eq!(keys(&rt, "resume-"), ["resume-123"]);
        assert!((width(&rt, "progress") - 120.0).abs() < 0.01);
        assert_eq!(
            keys(&rt, "action-"),
            [
                "action-play",
                "action-playlist",
                "action-subtitles",
                "action-mark",
                "action-queue",
            ]
        );

        rt.update(|state, _| {
            state.item = item("Movie", false, false, 0, Some(100.0));
            state.queueing = false;
        });
        redraw(&mut rt);
        assert_eq!(keys(&rt, "mark-"), ["mark-unplayed", "mark-not-favorite"]);
        assert!(keys(&rt, "resume-").is_empty());
        assert!(keys(&rt, "progress").is_empty(), "a complete item has no partial bar");
        assert_eq!(
            keys(&rt, "action-"),
            ["action-play", "action-playlist", "action-subtitles", "action-mark"]
        );
    }

    #[test]
    fn shell_keys_apply_core_marks_without_losing_unrelated_user_data() {
        let mut rt = runtime(State {
            item: item("Movie", false, false, 99, Some(25.0)),
            queueing: false,
        });
        press(&mut rt, Key::Enter);
        assert!(is_played(&rt.state.item));
        assert!(!is_favorite(&rt.state.item));
        assert_eq!(resume_point(&rt.state.item).map(|ticks| ticks.0), Some(99));
        assert!((width(&rt, "progress") - 60.0).abs() < 0.01);
        assert_eq!(keys(&rt, "mark-"), ["mark-played", "mark-not-favorite"]);

        press(&mut rt, Key::Text("f".into()));
        assert!(is_played(&rt.state.item));
        assert!(is_favorite(&rt.state.item));
        assert_eq!(resume_point(&rt.state.item).map(|ticks| ticks.0), Some(99));
        assert_eq!(keys(&rt, "mark-"), ["mark-played", "mark-favorite"]);

        press(&mut rt, Key::Enter);
        assert!(!is_played(&rt.state.item));
        assert!(is_favorite(&rt.state.item));
        assert_eq!(resume_point(&rt.state.item).map(|ticks| ticks.0), Some(99));
        assert_eq!(keys(&rt, "mark-"), ["mark-unplayed", "mark-favorite"]);
    }

    #[test]
    fn episode_spoilers_and_kind_availability_follow_core_rules() {
        let mut rt = runtime(State {
            item: item("Episode", false, false, 0, None),
            queueing: true,
        });
        assert_eq!(keys(&rt, "spoiler"), ["spoiler"]);
        assert_eq!(
            keys(&rt, "action-"),
            [
                "action-play",
                "action-playlist",
                "action-subtitles",
                "action-mark",
                "action-queue",
            ]
        );

        rt.update(|state, _| state.item = item("Episode", false, false, 600_000_000, None));
        redraw(&mut rt);
        assert!(keys(&rt, "spoiler").is_empty(), "a started episode is not a spoiler");
        assert_eq!(keys(&rt, "resume-"), ["resume-600000000"]);

        for (kind, expected) in [
            ("Series", vec!["action-playlist", "action-mark", "action-queue"]),
            ("Playlist", vec!["action-queue"]),
            ("BoxSet", vec!["action-mark", "action-queue"]),
            ("Folder", Vec::new()),
        ] {
            rt.update(|state, _| state.item = item(kind, false, false, 0, None));
            redraw(&mut rt);
            assert_eq!(keys(&rt, "action-"), expected, "{kind}");
        }

        press(&mut rt, Key::Enter);
        press(&mut rt, Key::Text("f".into()));
        assert!(!is_played(&rt.state.item), "a folder has no mark action");
        assert!(!is_favorite(&rt.state.item), "a folder has no favorite action");
    }
}
