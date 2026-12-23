//! The menu an item has wherever it's shown: playing it, its marks, playlists, the queue, its
//! download.

use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::Tx;
use tabbyfin_engine::downloads::Offer;
use tabbyfin_engine::item_actions::MenuAction;
use tabbyfin_engine::item_menu::{
    Mark, can_add_to_playlist, can_mark, can_queue, is_favorite, is_playable, is_played, resume_point,
};
use tabbyfin_i18n::item_text::timestamp;
use tabbyfin_i18n::tr;

use crate::screens::State;
use crate::ui::{Entry, Item, Tint, icons};

/// What can be done with `item`, for [`crate::ui::menu_anchor`] on its card and for the *More*
/// button of its page. Whether the queue and download entries are there is read from the shell
/// each time the menu is drawn.
pub fn item_menu(item: &BaseItemDto) -> impl Fn(&State) -> Vec<Entry> + 'static {
    item_menu_in(item, false)
}

/// [`item_menu`] for a row of a list (a season's episodes, a playlist's entries): `in_list` adds
/// *Play from here*.
pub fn item_menu_in(item: &BaseItemDto, in_list: bool) -> impl Fn(&State) -> Vec<Entry> + 'static {
    let item = item.clone();
    move |state| {
        let services = state.browser().map(|browser| &browser.services);
        let queue = services.is_some_and(|services| services.queueing()) && can_queue(&item);
        let offer = services.and_then(|services| services.downloads.offer(&item));
        entries(&item, queue, offer, in_list && is_playable(&item))
    }
}

fn entries(item: &BaseItemDto, queue: bool, offer: Option<Offer>, from_here: bool) -> Vec<Entry> {
    let mut entries = Vec::new();
    if is_playable(item) {
        match resume_point(item) {
            Some(position) => {
                entries.push(action(
                    "item-menu-resume",
                    tr!("item-resume-from", time = timestamp(position.into())),
                    &icons::PLAY_ARROW,
                    MenuAction::Play { start: Some(position) },
                    item,
                ));
                entries.push(action(
                    "item-menu-play-from-beginning",
                    tr!("item-play-from-beginning"),
                    &icons::REPLAY,
                    MenuAction::Play { start: None },
                    item,
                ));
            }
            None => entries.push(action(
                "item-menu-play",
                tr!("item-play"),
                &icons::PLAY_ARROW,
                MenuAction::Play { start: None },
                item,
            )),
        }
    } else if matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season) {
        // Which episode, and whether it resumes, takes a request; the item page's button shows
        // it, and this asks the page to play it.
        entries.push(action(
            "item-menu-play",
            tr!("item-play"),
            &icons::PLAY_ARROW,
            MenuAction::UpNext,
            item,
        ));
    }
    if from_here {
        entries.push(action(
            "item-menu-play-from-here",
            tr!("item-play-from-here"),
            &icons::PLAYLIST_PLAY,
            MenuAction::PlayFromHere,
            item,
        ));
    }
    if queue {
        entries.push(action(
            "item-menu-play-next",
            tr!("item-play-next"),
            &icons::QUEUE_PLAY_NEXT,
            MenuAction::PlayNext,
            item,
        ));
        entries.push(action(
            "item-menu-add-to-queue",
            tr!("item-add-to-queue"),
            &icons::ADD_TO_QUEUE,
            MenuAction::AddToQueue,
            item,
        ));
    }
    if resume_point(item).is_some() {
        separated(
            &mut entries,
            action(
                "item-menu-remove-from-continue",
                tr!("item-remove-from-continue"),
                &icons::CLOSE,
                MenuAction::RemoveFromContinue,
                item,
            ),
        );
    }
    if !can_mark(item) {
        return entries;
    }
    // Named and drawn like the item page's toggles: the icon shows whether it's on.
    let played = is_played(item);
    let watched = Item::new("item-menu-watched", tr!("item-watched"), {
        let item = item.clone();
        move |state: &mut State, _: &mut Tx| state.carry_out(MenuAction::Mark(Mark::Played(!played)), &item)
    })
    .icon(if played {
        &icons::CHECK_CIRCLE
    } else {
        &icons::CHECK_OUTLINE
    })
    .toggled(played);
    let watched = if played { watched.tint(Tint::Success) } else { watched };
    separated(&mut entries, Entry::Item(watched));
    let favorite = is_favorite(item);
    let heart = Item::new("item-menu-favorite", tr!("item-favorite"), {
        let item = item.clone();
        move |state: &mut State, _: &mut Tx| state.carry_out(MenuAction::Mark(Mark::Favorite(!favorite)), &item)
    })
    .icon(if favorite {
        &icons::FAVORITE
    } else {
        &icons::FAVORITE_OUTLINE
    })
    .toggled(favorite);
    let heart = if favorite { heart.tint(Tint::Red) } else { heart };
    entries.push(Entry::Item(heart));
    if can_add_to_playlist(item) {
        separated(
            &mut entries,
            action(
                "item-menu-add-to-playlist",
                tr!("item-add-to-playlist"),
                &icons::PLAYLIST_ADD,
                MenuAction::AddToPlaylist,
                item,
            ),
        );
    }
    if let Some(offer) = offer {
        let folder = matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season);
        let (glyph, words) = match offer {
            Offer::Download if folder => (&icons::DOWNLOAD, tr!("item-download-all-episodes")),
            Offer::Download => (&icons::DOWNLOAD, tr!("item-download")),
            Offer::Cancel => (&icons::CLOSE, tr!("item-cancel-download")),
            Offer::Remove => (&icons::DELETE_OUTLINE, tr!("item-remove-download")),
            Offer::Retry => (&icons::REFRESH, tr!("item-retry-download")),
        };
        let entry = action("item-menu-download", words, glyph, MenuAction::Download(offer), item);
        // Its own group after Add to playlist, or after Favorite where there's none.
        if can_add_to_playlist(item) {
            entries.push(entry);
        } else {
            separated(&mut entries, entry);
        }
    }
    entries
}

fn action(key: &str, label: String, glyph: &'static rune::Icon, action: MenuAction, item: &BaseItemDto) -> Entry {
    let item = item.clone();
    Entry::Item(
        Item::new(key, label, move |state: &mut State, _: &mut Tx| {
            state.carry_out(action, &item)
        })
        .icon(glyph),
    )
}

fn separated(entries: &mut Vec<Entry>, entry: Entry) {
    if !entries.is_empty() {
        entries.push(Entry::Separator);
    }
    entries.push(entry);
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;
    use rune::{Key, Tx};
    use tabbyfin_i18n::tr;
    use wiremock::{Request, ResponseTemplate};

    use super::super::playlists::tests::{Harness, movie, standard};
    use crate::screens::State;

    fn resume_movie() -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": "movie",
            "Name": "First Movie",
            "Type": "Movie",
            "CanDownload": true,
            "UserData": {
                "Played": false,
                "IsFavorite": false,
                "PlaybackPositionTicks": 12_000_000_000_i64,
                "PlayedPercentage": 25.0
            }
        }))
        .expect("a movie under way")
    }

    fn body(request: &Request) -> serde_json::Value {
        serde_json::from_slice(&request.body).expect("a JSON body")
    }

    fn menu_entries(app: &Harness) -> Vec<(String, String)> {
        app.rt
            .elements()
            .into_iter()
            .filter(|element| element.key.as_deref().is_some_and(|key| key.starts_with("item-menu-")))
            .map(|element| (element.key.unwrap_or_default(), element.label.unwrap_or_default()))
            .collect()
    }

    fn no_media(request: &Request) -> ResponseTemplate {
        if request.method.as_str() == "POST" && request.url.path().ends_with("/PlaybackInfo") {
            ResponseTemplate::new(200).set_body_string(r#"{"MediaSources":[]}"#)
        } else {
            standard(request)
        }
    }

    #[tokio::test]
    async fn the_card_menu_lists_its_entries_and_plays_from_the_resume_point() {
        let item = resume_movie();
        let mut app = Harness::new("menu-entries", vec![item], no_media).await;
        app.wait_for("at-0-0");
        app.right_click("at-0-0");
        assert!(app.shows("popup"));
        let entries = menu_entries(&app);
        assert_eq!(
            entries,
            [
                ("item-menu-resume".into(), tr!("item-resume-from", time = "20:00")),
                ("item-menu-play-from-beginning".into(), tr!("item-play-from-beginning")),
                (
                    "item-menu-remove-from-continue".into(),
                    tr!("item-remove-from-continue")
                ),
                ("item-menu-watched".into(), tr!("item-watched")),
                ("item-menu-favorite".into(), tr!("item-favorite")),
                ("item-menu-add-to-playlist".into(), tr!("item-add-to-playlist")),
                ("item-menu-download".into(), tr!("item-download")),
            ]
        );
        app.press("item-menu-resume");
        assert!(!app.shows("popup"), "picking a row closes the menu");
        app.wait_for_request("the resume playback request", |request| {
            request.method.as_str() == "POST" && request.url.path() == "/Items/movie/PlaybackInfo"
        })
        .await;
        let requests = app.requests().await;
        let resume = requests
            .iter()
            .rev()
            .find(|request| request.url.path() == "/Items/movie/PlaybackInfo")
            .expect("the resume request");
        assert_eq!(body(resume)["StartTimeTicks"], 12_000_000_000_i64);

        app.right_click("at-0-0");
        app.press("item-menu-play-from-beginning");
        app.wait_for_request("the from-the-start playback request", |request| {
            request.method.as_str() == "POST"
                && request.url.path() == "/Items/movie/PlaybackInfo"
                && body(request).get("StartTimeTicks").is_none()
        })
        .await;
    }

    #[tokio::test]
    async fn marks_and_removing_from_continue_wear_their_requests() {
        let item = resume_movie();
        let mut app = Harness::new("menu-marks", vec![item], standard).await;
        app.wait_for("at-0-0");

        app.right_click("at-0-0");
        app.press("item-menu-watched");
        app.wait_for_request("the played request", |request| {
            request.method.as_str() == "POST" && request.url.path() == "/UserPlayedItems/movie"
        })
        .await;

        app.right_click("at-0-0");
        app.press("item-menu-favorite");
        app.wait_for_request("the favorite request", |request| {
            request.method.as_str() == "POST" && request.url.path() == "/UserFavoriteItems/movie"
        })
        .await;

        app.right_click("at-0-0");
        app.press("item-menu-remove-from-continue");
        app.wait_for_request("the resume-clearing request", |request| {
            request.method.as_str() == "POST" && request.url.path() == "/UserItems/movie/UserData"
        })
        .await;
        let requests = app.requests().await;
        let cleared = requests
            .iter()
            .find(|request| request.url.path() == "/UserItems/movie/UserData")
            .expect("the resume-clearing request");
        assert_eq!(body(cleared)["PlaybackPositionTicks"], 0);
        app.wait("the undo toast", |rt| rt.find("toast-0").is_some());
        app.settle();
        assert!(app.has_text(&tr!("item-removed-from-continue", name = "First Movie")));
    }

    #[tokio::test]
    async fn the_queue_entries_show_while_something_plays_and_enqueue_the_item() {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "movie",
            "Name": "First Movie",
            "Type": "Movie",
            "CanDownload": false
        }))
        .expect("a movie");
        let mut app = Harness::new("menu-queue", vec![item], standard).await;
        app.wait_for("at-0-0");
        app.right_click("at-0-0");
        assert!(!app.shows("item-menu-play-next"));
        assert!(!app.shows("item-menu-add-to-queue"));
        app.key(Key::Escape);
        assert!(!app.shows("popup"));

        let playing: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "playing",
            "Name": "Now Playing",
            "Type": "Movie"
        }))
        .expect("the playing item");
        let source = serde_json::from_value(serde_json::json!({
            "Id": "playing",
            "MediaStreams": []
        }))
        .expect("a media source");
        let _commands = {
            let browser = app.rt.state.browser_mut().expect("signed in");
            browser.services.playback.start_for_test(playing, source)
        };
        app.rt.state.redraw();
        app.settle();

        app.right_click("at-0-0");
        assert_eq!(
            app.label("item-menu-play-next").as_deref(),
            Some(tr!("item-play-next").as_str())
        );
        assert_eq!(
            app.label("item-menu-add-to-queue").as_deref(),
            Some(tr!("item-add-to-queue").as_str())
        );
        app.press("item-menu-add-to-queue");
        app.settle();
        let browser = app.rt.state.browser().expect("signed in");
        assert!(
            browser.services.playback.queued().any(|queued| queued.id == "movie"),
            "the item was put in the queue"
        );
        assert!(app.has_text(&tr!("queue-added", name = "First Movie")));
    }

    #[tokio::test]
    async fn a_series_plays_its_next_episode_and_offers_all_episodes_for_download() {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "show",
            "Name": "Test Show",
            "Type": "Series"
        }))
        .expect("a series");
        let mut app = Harness::new("menu-series", vec![item], |request| {
            if request.method.as_str() == "GET" && request.url.path() == "/Shows/show/Episodes" {
                ResponseTemplate::new(200)
                    .set_body_string(include_str!("../../../jellyfin/tests/fixtures/12.2/episodes.json"))
            } else {
                no_media(request)
            }
        })
        .await;
        app.wait_for("at-0-0");
        app.right_click("at-0-0");
        assert_eq!(app.label("item-menu-play").as_deref(), Some(tr!("item-play").as_str()));
        assert_eq!(
            app.label("item-menu-download").as_deref(),
            Some(tr!("item-download-all-episodes").as_str())
        );
        app.press("item-menu-play");
        app.wait_for_request("the next-episode fetch", |request| {
            request.method.as_str() == "GET" && request.url.path() == "/Shows/show/Episodes"
        })
        .await;
        // The fixture's first unplayed episode is S01E02.
        app.wait_for_request("the next episode's playback request", |request| {
            request.method.as_str() == "POST"
                && request.url.path() == "/Items/e51152973c703b1f990b1a3e339280c8/PlaybackInfo"
        })
        .await;
    }

    #[tokio::test]
    async fn cards_show_their_marks_the_unwatched_count_and_the_hover_play_disc_plays() {
        let played: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "movie",
            "Name": "First Movie",
            "Type": "Movie",
            "UserData": {
                "Played": true,
                "IsFavorite": true,
                "PlayedPercentage": 50.0
            }
        }))
        .expect("a watched favorite film");
        let season: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "season",
            "Name": "Season 1",
            "Type": "Season",
            "UserData": { "UnplayedItemCount": 3 }
        }))
        .expect("a season with episodes left");
        let item_reply = played.clone();
        let mut app = Harness::new_playing("cards-marks", vec![played, season], move |request| {
            if request.method.as_str() == "GET" && request.url.path() == "/Items/movie" {
                ResponseTemplate::new(200).set_body_json(item_reply.clone())
            } else if request.method.as_str() == "GET" && request.url.path().ends_with("/Similar") {
                ResponseTemplate::new(200).set_body_string(r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#)
            } else {
                no_media(request)
            }
        })
        .await;
        app.wait_for("at-0-0");
        assert!(app.shows("at-0-0-watched"));
        assert_eq!(
            app.label("at-0-0-watched").as_deref(),
            Some(tr!("item-watched").as_str())
        );
        assert!(app.shows("at-0-0-favorite"));
        assert_eq!(
            app.label("at-0-0-favorite").as_deref(),
            Some(tr!("item-favorite").as_str())
        );
        assert!(app.shows("at-0-0-progress"));
        assert!(app.shows("at-0-0-play"));
        assert!(app.has_text(&tr!("widget-unwatched", count = 3)));

        // The play disc plays the item, and the rest of the card opens its page.
        let (x, y) = app.at("at-0-0-play");
        app.click(x, y);
        app.wait_for_request("the play request", |request| {
            request.method.as_str() == "POST" && request.url.path() == "/Items/movie/PlaybackInfo"
        })
        .await;
        assert!(app.shows("at-0-0"), "the page stayed put while it starts playing");
        // Away from the disc (over the card's text) the rest of the card opens the item.
        let (x, y) = app.at("at-0-0");
        app.click(x, y + 112.);
        app.wait_for("hero-name");
        assert!(app.has_text("First Movie"));
    }

    #[tokio::test]
    async fn only_playing_cards_show_the_play_disc() {
        let mut plain = Harness::new("cards-plain", vec![movie("movie", "First Movie")], standard).await;
        plain.wait_for("at-0-0");
        assert!(!plain.shows("at-0-0-play"), "a plain card opens the item");
        drop(plain);

        let mut playing = Harness::new_playing("cards-playing", vec![movie("movie", "First Movie")], standard).await;
        playing.wait_for("at-0-0");
        assert!(playing.shows("at-0-0-play"), "a Home card offers its play disc");
    }

    #[tokio::test]
    async fn a_folder_has_no_menu_and_add_to_playlist_opens_the_dialog() {
        let folder: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "folder",
            "Name": "A Folder",
            "Type": "Folder"
        }))
        .expect("a folder");
        let mut app = Harness::new("menu-folder", vec![folder], standard).await;
        app.wait_for("at-0-0");
        app.right_click("at-0-0");
        assert!(!app.shows("popup"), "a folder has nothing to offer");
        assert!(menu_entries(&app).is_empty());
        drop(app);

        let mut app = Harness::new("menu-playlist", vec![movie("movie", "First Movie")], standard).await;
        app.wait_for("at-0-0");
        app.right_click("at-0-0");
        app.press("item-menu-add-to-playlist");
        assert!(!app.shows("popup"), "the menu closes behind the dialog");
        assert!(app.shows("dialog"));
    }

    #[tokio::test]
    async fn the_download_entry_asks_the_engine() {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "movie",
            "Name": "First Movie",
            "Type": "Movie",
            "CanDownload": true
        }))
        .expect("a downloadable film");
        let mut app = Harness::new("menu-download", vec![item], no_media).await;
        app.wait_for("at-0-0");
        app.right_click("at-0-0");
        assert_eq!(
            app.label("item-menu-download").as_deref(),
            Some(tr!("item-download").as_str())
        );
        app.press("item-menu-download");
        app.wait_for_request("the download's media request", |request| {
            request.method.as_str() == "POST" && request.url.path() == "/Items/movie/PlaybackInfo"
        })
        .await;
        let state = app
            .rt
            .state
            .browser()
            .expect("signed in")
            .services
            .downloads
            .state("movie");
        assert!(state.is_some(), "the download was queued");
    }

    #[tokio::test]
    async fn a_list_menu_adds_play_from_here() {
        let item = movie("movie", "First Movie");
        let mut app = Harness::new("menu-list", vec![item.clone()], no_media).await;
        app.wait_for("at-0-0");
        let menu_item = item.clone();
        app.rt.update(move |state: &mut State, _: &mut Tx| {
            state.toggle_menu("at-0-0", super::item_menu_in(&menu_item, true))
        });
        app.rt.step_headless(0.016);
        assert!(app.shows("item-menu-play-from-here"));
        assert_eq!(
            app.label("item-menu-play-from-here").as_deref(),
            Some(tr!("item-play-from-here").as_str())
        );
        app.press("item-menu-play-from-here");
        app.wait_for_request("the play-from-here request", |request| {
            request.method.as_str() == "POST" && request.url.path() == "/Items/movie/PlaybackInfo"
        })
        .await;
    }
}
