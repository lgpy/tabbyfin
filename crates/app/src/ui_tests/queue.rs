//! The local play queue: what the item menu and remote control put in it, its order, and the
//! player's queue panel.

use jellyfin::models::BaseItemDto;

use crate::playback::title;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer, fixture_json};

/// An episode of the fixtures, by its place in their list.
fn episode(index: usize) -> BaseItemDto {
    let episodes: serde_json::Value = fixture_json("episodes");
    serde_json::from_value(episodes["Items"][index].clone()).expect("an episode")
}

/// A movie of the fixtures, for a queue with more than the episodes.
fn movie() -> BaseItemDto {
    fixture_json("item_movie")
}

/// A session playing the second episode over a signed-in shell showing its player, with no
/// queue.
fn playing(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in_sized(server, (1280.0, 720.0));
    let movie = movie();
    let sent = h
        .services_mut()
        .playback
        .start_for_test(episode(1), movie.media_sources[0].clone());
    drop(sent);
    h.state_mut().signed_in_mut().shell.player_started();
    h.frames(3);
    h
}

fn queued(h: &AppHarness) -> Vec<String> {
    h.services()
        .playback
        .queued()
        .map(|item| item.id.clone())
        .collect()
}

/// Play next lands right after the playing item, ahead of what's queued; add lands last.
#[test]
fn play_next_goes_first_and_add_goes_last() {
    let _config = ConfigDir::new("queue-order");
    let server = FixtureServer::start();
    let mut h = playing(&server);
    let id = |index: usize| episode(index).id;

    h.services_mut().enqueue(vec![episode(2)], false);
    h.services_mut().enqueue(vec![movie()], false);
    h.services_mut().enqueue(vec![episode(0)], true);
    assert_eq!(queued(&h), [id(0), id(2), movie().id]);
}

/// Several items play next in their own order, ahead of the rest.
#[test]
fn several_items_play_next_in_order() {
    let _config = ConfigDir::new("queue-next-several");
    let server = FixtureServer::start();
    let mut h = playing(&server);
    let id = |index: usize| episode(index).id;

    h.services_mut().enqueue(vec![movie()], false);
    h.services_mut().enqueue(vec![episode(0), episode(2)], true);
    assert_eq!(queued(&h), [id(0), id(2), movie().id]);
}

/// What the queue's remove and move do to the up-next card: it follows the front of the queue,
/// and falls back to the following episode when the queue is empty.
#[test]
fn the_up_next_card_follows_the_queue() {
    let _config = ConfigDir::new("queue-up-next");
    let server = FixtureServer::start();
    let mut h = playing(&server);
    let id = |index: usize| episode(index).id;
    let next = |h: &AppHarness| {
        h.services()
            .playback
            .now_playing()
            .and_then(|state| state.next.clone())
            .map(|item| item.id)
    };

    h.services_mut().enqueue(vec![episode(0), episode(2)], false);
    h.frames(2);
    assert_eq!(next(&h), Some(id(0)));

    assert_eq!(h.services_mut().queue_move(0, 1), Some(1));
    assert_eq!(queued(&h), [id(2), id(0)]);
    h.frames(2);
    assert_eq!(next(&h), Some(id(2)));

    h.services_mut().queue_remove(0);
    h.frames(2);
    assert_eq!(next(&h), Some(id(0)));
    h.services_mut().queue_remove(0);
    assert!(queued(&h).is_empty());
    h.frames(2);
    assert_eq!(next(&h), None);
}

/// Q opens the panel over the player: the playing item marked, then what's queued. Q again,
/// and Esc, close it.
#[test]
fn q_opens_the_panel_with_what_plays_and_what_is_next() {
    let _config = ConfigDir::new("queue-panel");
    let server = FixtureServer::start();
    let mut h = playing(&server);
    h.services_mut().enqueue(vec![episode(2), movie()], false);
    h.frames(2);
    assert!(h.labels("menu-item").is_empty());

    h.press_char('q');
    h.wait_for_role_label("menu-item", &format!("{}, playing", title(&episode(1))));
    assert_eq!(
        h.labels("menu-item"),
        [
            format!("{}, playing", title(&episode(1))),
            title(&episode(2)),
            title(&movie())
        ]
    );

    h.press_char('q');
    h.step_until("the panel closed", |h| h.labels("menu-item").is_empty());
    h.press_char('q');
    h.step_until("the panel open again", |h| !h.labels("menu-item").is_empty());
    h.escape();
    h.step_until("the panel closed by Esc", |h| h.labels("menu-item").is_empty());
}

/// A queue of only the playing item has no button and Q opens nothing: the next episode is
/// autoplay's, not the queue's. Queueing something brings the button.
#[test]
fn nothing_queued_has_no_queue_button() {
    let _config = ConfigDir::new("queue-none");
    let server = FixtureServer::start();
    let mut h = playing(&server);
    h.press_char('q');
    h.frames(3);
    assert!(h.labels("menu-item").is_empty(), "Q opened a panel with nothing queued");
    assert!(!h.has_label("Queue"));

    h.services_mut().enqueue(vec![episode(2)], false);
    h.frames(3);
    assert!(h.has_label("Queue"), "labels: {:?}", h.all_names());
}