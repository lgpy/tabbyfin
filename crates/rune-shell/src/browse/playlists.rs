//! The *Add to playlist* dialog: the account's playlists to pick from, filtered as the name is
//! typed, with a new playlist offered for a name none has. Choosing one adds the item, or makes
//! the playlist and adds it there.

use jellyfin::ItemsQuery;
use jellyfin::models::{BaseItemDto, BaseItemKind, ItemSortBy};
use rune::{Cursor, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, icon, row};
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::session::describe_core_error;
use tabbyfin_engine::toast::Toast;
use tabbyfin_i18n::tr;

use super::{Load, Requests, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{self, Dialog, Polled, dialog_heading, icons, phrase};

/// The list scrolls once it's this tall.
const LIST_MAX_H: f32 = 320.;
/// Between the playlist rows.
const ROW_GAP: f32 = 6.;

/// The *Add to playlist* dialog: typing filters the user's playlists, Enter (or a click) adds
/// the item to the highlighted one, or makes a new playlist with the typed name.
pub struct AddToPlaylist {
    item_id: String,
    item_name: String,
    /// A movie or episode is looked for in the playlist first, since 12.2 would add it a
    /// second time. (A series or season adds its episodes; the server sorts those out.)
    check_duplicate: bool,
    playlists: Load<Vec<BaseItemDto>>,
    typed: TextEdit,
    /// What's in the text field when the list was last filtered, so a change puts the highlight
    /// back on the first row.
    filtered: String,
    highlighted: usize,
    /// A request is running: the field and the list wait for it.
    busy: bool,
    loading: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
    /// The add (or create) request while it runs, and the playlist it was for.
    working: Option<Task<(String, jellyfin::Result<Outcome>)>>,
    requests: Requests,
    /// The keyboard moved the highlight last, rather than the pointer: it gets the ring.
    keyboard: bool,
}

/// How adding to a playlist went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Added,
    Created,
    AlreadyThere,
}

/// A line of the list: an existing playlist, or a new one named by what's typed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    /// `None` for a new playlist, which is made with the typed name.
    playlist_id: Option<String>,
    name: String,
    /// The playlist's entry count, when the server gave one.
    entries: Option<u32>,
}

impl AddToPlaylist {
    /// Opens the dialog on `item`: the playlists load as it shows.
    pub fn new(item: &BaseItemDto, requests: &Requests) -> Self {
        let client = requests.client.clone();
        let loading = Some(requests.spawn(async move {
            let query = ItemsQuery {
                include_item_types: vec![BaseItemKind::Playlist],
                recursive: true,
                sort_by: vec![ItemSortBy::SortName],
                ..Default::default()
            };
            Ok(client.items(&query).await?.items)
        }));
        Self {
            item_id: item.id.clone(),
            item_name: item.name.clone(),
            check_duplicate: matches!(
                item.kind,
                BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video
            ),
            playlists: Load::Loading,
            typed: TextEdit::default(),
            filtered: String::new(),
            highlighted: 0,
            busy: false,
            loading,
            working: None,
            requests: requests.clone(),
            keyboard: true,
        }
    }

    /// The list's lines for what's typed, or nothing before the playlists arrived.
    fn rows(&self) -> Vec<Row> {
        match &self.playlists {
            Load::Loaded(playlists) => rows(playlists, &self.typed.text),
            _ => Vec::new(),
        }
    }

    fn row_key(index: usize) -> String {
        format!("playlist-row-{index}")
    }

    /// Moves the highlight round the rows, as a menu's does.
    fn step(&mut self, forward: bool, tx: &mut Tx) {
        let rows = self.rows();
        if rows.is_empty() || self.busy {
            return;
        }
        let len = rows.len();
        let index = self.highlighted.min(len - 1);
        self.highlighted = if forward {
            (index + 1) % len
        } else {
            (index + len - 1) % len
        };
        self.keyboard = true;
        tx.scroll_into_view(Self::row_key(self.highlighted));
    }

    /// Adds the item to the highlighted line, or makes that playlist and puts the item in it.
    fn choose(&mut self, index: usize) {
        if self.busy {
            return;
        }
        let Some(row) = self.rows().get(index).cloned() else {
            return;
        };
        self.busy = true;
        let client = self.requests.client.clone();
        let item_id = self.item_id.clone();
        let check_duplicate = self.check_duplicate;
        let task = self.requests.spawn(async move {
            let name = row.name;
            let ids = [item_id.clone()];
            let outcome: jellyfin::Result<Outcome> = async {
                let Some(playlist_id) = row.playlist_id else {
                    client.create_playlist(&name, &ids).await?;
                    return Ok(Outcome::Created);
                };
                if check_duplicate {
                    let entries = client.playlist_items(&playlist_id, &[]).await?;
                    if entries.items.iter().any(|entry| entry.id == item_id) {
                        return Ok(Outcome::AlreadyThere);
                    }
                }
                client.add_to_playlist(&playlist_id, &ids).await?;
                Ok(Outcome::Added)
            }
            .await;
            (name, outcome)
        });
        self.working = Some(task);
    }
}

impl Dialog for AddToPlaylist {
    fn view(&self, scene: Scene) -> El {
        let look = scene.look;
        let rows = self.rows();
        let highlighted = self.highlighted.min(rows.len().saturating_sub(1));
        let input = ui::input(look, "playlist-filter", &self.typed, "")
            .label(tr!("dialog-name"))
            .autofocus()
            .on_edit(|state: &mut State| -> &mut TextEdit {
                &mut state
                    .dialog_mut::<AddToPlaylist>()
                    .expect("the add-to-playlist dialog is open")
                    .typed
            });
        let input = if self.busy {
            input.read_only(true).aria_disabled(true)
        } else {
            input
        };
        let field = ui::input_box(look, None, input, None);
        let list = if rows.is_empty() {
            let words = match &self.playlists {
                Load::Loading => tr!("dialog-loading-playlists"),
                Load::Failed(error) => describe_core_error(error),
                Load::Loaded(_) if self.typed.text.trim().is_empty() => tr!("dialog-no-playlists"),
                Load::Loaded(_) => tr!("dialog-no-playlist-named"),
            };
            phrase(look, theme::SM, look.ink_muted, words)
                .key("playlists-status")
                .py(8.)
        } else {
            let entries = rows.into_iter().enumerate().map(|(index, entry)| {
                let selected = index == highlighted;
                let ringed = selected && self.keyboard;
                let (display, glyph, colour, detail) = match &entry.playlist_id {
                    Some(_) => (
                        entry.name.clone(),
                        &icons::PLAYLIST_PLAY,
                        look.ink_muted,
                        entry.entries.map(entry_count),
                    ),
                    None => (
                        tr!("dialog-new-playlist", name = entry.name.as_str()),
                        &icons::ADD,
                        look.brand,
                        None,
                    ),
                };
                let label = match &detail {
                    Some(detail) => tr!("dialog-row-label", name = display.as_str(), detail = detail.as_str()),
                    None => display.clone(),
                };
                let mut line = row()
                    .key(Self::row_key(index))
                    .w_full()
                    .min_h(look.line(theme::BASE) + 24.)
                    .px(12.)
                    .gap(12.)
                    .items_center()
                    .radius(9.)
                    .fill(if selected { look.inset_hover } else { look.inset })
                    .hover_fill(look.inset_hover)
                    .role("button")
                    .label(label)
                    .focusable(true)
                    .no_focus_ring()
                    .cursor(Cursor::Pointer)
                    .on_focus_change(move |state: &mut State, focused: bool, tx: &mut Tx| {
                        if focused && let Some(dialog) = state.dialog_mut::<AddToPlaylist>() {
                            dialog.highlighted = index;
                            dialog.keyboard = tx.focus_visible();
                        }
                    })
                    .on_hover(move |state: &mut State| {
                        if let Some(dialog) = state.dialog_mut::<AddToPlaylist>()
                            && !dialog.busy
                        {
                            dialog.highlighted = index;
                            dialog.keyboard = false;
                        }
                    })
                    .on_press(move |state: &mut State, _: &mut Tx| {
                        if let Some(dialog) = state.dialog_mut::<AddToPlaylist>() {
                            dialog.choose(index);
                        }
                    })
                    .child(icon(glyph, 18.).color(colour))
                    .child(
                        phrase(look, theme::BASE, look.ink, display)
                            .grow(1.)
                            .shrink()
                            .truncate(),
                    );
                if let Some(detail) = detail {
                    line = line.child(phrase(look, theme::SM, look.ink_muted, detail).nowrap());
                }
                if ringed {
                    line = line.outline(2., -2., look.brand);
                }
                line
            });
            col()
                .key("playlists-list")
                .w_full()
                .max_h(LIST_MAX_H)
                .gap(ROW_GAP)
                .scroll(ScrollSpec::default())
                .children(entries)
        };
        col()
            .w_full()
            .child(dialog_heading(
                look,
                tr!("dialog-add-to-playlist"),
                Some(tr!("dialog-add-subtitle")),
            ))
            .child(field)
            .child(el().h(12.))
            .child(list)
            .on_key_preview(|state: &mut State, event: &KeyEvent, tx: &mut Tx| {
                if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo {
                    return false;
                }
                let Some(dialog) = state.dialog_mut::<AddToPlaylist>() else {
                    return false;
                };
                match event.key {
                    Key::Up => {
                        dialog.step(false, tx);
                        true
                    }
                    Key::Down => {
                        dialog.step(true, tx);
                        true
                    }
                    Key::Enter if !dialog.busy => {
                        let count = dialog.rows().len();
                        if count == 0 {
                            return false;
                        }
                        dialog.choose(dialog.highlighted.min(count - 1));
                        true
                    }
                    _ => false,
                }
            })
    }

    fn poll(&mut self, work: &mut Work) -> Polled {
        let mut changed = false;
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            self.playlists = match result {
                Ok(playlists) => Load::Loaded(playlists),
                Err(error) => Load::Failed(work.failed(error)),
            };
            changed = true;
        }
        if self.typed.text != self.filtered {
            self.filtered.clone_from(&self.typed.text);
            self.highlighted = 0;
            self.keyboard = true;
            work.tx.scroll_into_view(Self::row_key(0));
            changed = true;
        }
        self.highlighted = self.highlighted.min(self.rows().len().saturating_sub(1));
        if let Some((name, result)) = self.working.as_mut().and_then(Task::poll) {
            self.working = None;
            self.busy = false;
            match result {
                Ok(outcome) => {
                    let toast = match outcome {
                        Outcome::Added => Toast::success(tr!("dialog-added", name = name.as_str())),
                        Outcome::Created => Toast::success(tr!("dialog-created", name = name.as_str())),
                        Outcome::AlreadyThere => Toast::info(tr!(
                            "dialog-already-there",
                            item = self.item_name.as_str(),
                            name = name.as_str()
                        )),
                    };
                    work.services.toast(toast);
                    // Open playlist pages reload with the new entry.
                    work.services.user_data += 1;
                    return Polled::Close;
                }
                // Someone else's playlist, shared for viewing only.
                Err(jellyfin::Error::Forbidden) => {
                    let message = tr!("dialog-cant-change", name = name.as_str());
                    work.services.toast(Toast::error(message));
                }
                Err(error) => {
                    let message = work.services.handle_error(&error);
                    work.services.toast(Toast::error(message));
                }
            }
            changed = true;
        }
        if changed { Polled::Changed } else { Polled::Same }
    }

    fn busy(&self) -> bool {
        self.busy
    }

    fn width(&self) -> f32 {
        460.
    }
}

/// The list's lines for what's typed: every playlist whose name contains it, then a new
/// playlist named by it unless one already has that name.
fn rows(playlists: &[BaseItemDto], typed: &str) -> Vec<Row> {
    let typed = typed.trim();
    let needle = typed.to_lowercase();
    let mut rows: Vec<Row> = playlists
        .iter()
        .filter(|playlist| playlist.name.to_lowercase().contains(&needle))
        .map(|playlist| Row {
            playlist_id: Some(playlist.id.clone()),
            name: playlist.name.clone(),
            entries: playlist.child_count,
        })
        .collect();
    if !typed.is_empty()
        && !playlists
            .iter()
            .any(|playlist| playlist.name.eq_ignore_ascii_case(typed))
    {
        rows.push(Row {
            playlist_id: None,
            name: typed.to_owned(),
            entries: None,
        });
    }
    rows
}

fn entry_count(count: u32) -> String {
    // A second, plain argument: Fluent formats a number with the locale's digit grouping, which
    // would add a separator the count never had.
    tr!("dialog-item-count", count = count, digits = count.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, MutexGuard};
    use std::time::{Duration, Instant};

    use jellyfin::models::BaseItemDto;
    use rune::{El, Env, Key, KeyEvent, Tx, col};
    use tabbyfin_core::browse::Position;
    use tabbyfin_core::config::Config;
    use tabbyfin_core::credentials::Credentials;
    use tabbyfin_core::session::Session;
    use tabbyfin_engine::item_actions::MenuAction;
    use tabbyfin_i18n::tr;
    use wiremock::matchers::any;
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    use super::{Row, entry_count, rows};
    use crate::browse::{Page, Requests, Work};
    use crate::credentials::{FileOnlyStore, KeyringFileStore};
    use crate::scene::Scene;
    use crate::screens::{State, spec};
    use crate::ui::{Shape, item_card, item_card_playing};

    pub(crate) fn movie(id: &str, name: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": name,
            "Type": "Movie",
            "CanDownload": true,
        }))
        .expect("a movie")
    }

    pub(crate) fn standard(request: &Request) -> ResponseTemplate {
        let empty = r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#;
        match (request.method.as_str(), request.url.path()) {
            ("POST", path) if path.ends_with("/PlaybackInfo") => ResponseTemplate::new(200).set_body_string(
                include_str!("../../../jellyfin/tests/fixtures/12.2/playback_info_direct.json"),
            ),
            ("POST", path) if path.ends_with("/Playlists") => {
                ResponseTemplate::new(200).set_body_string(r#"{"Id":"new-playlist"}"#)
            }
            ("GET", _) => ResponseTemplate::new(200).set_body_string(empty),
            ("POST" | "DELETE", _) => ResponseTemplate::new(200),
            _ => ResponseTemplate::new(404),
        }
    }

    struct CardsPage {
        items: Vec<BaseItemDto>,
        playing: bool,
    }

    impl Page for CardsPage {
        fn loading(&self) -> bool {
            false
        }

        fn reload(&mut self, _: &Requests) {}

        fn poll(&mut self, _: &mut Work) -> bool {
            false
        }

        fn view(&self, _: &State, scene: Scene) -> El {
            col()
                .w_full()
                .padding(24.)
                .gap(18.)
                .children(self.items.iter().enumerate().map(|(index, item)| {
                    let at = Position { section: 0, index };
                    if self.playing {
                        item_card_playing(scene, item, Shape::Poster, 1., at)
                    } else {
                        item_card(scene, item, Shape::Poster, 1., at)
                    }
                }))
        }
    }

    pub(crate) struct Harness {
        pub rt: rune::Runtime<State>,
        pub server: MockServer,
        dir: PathBuf,
        _serial: MutexGuard<'static, ()>,
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            Config::flush_stores();
            // SAFETY: the guard is still held, see `Harness::new`.
            unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Harness {
        pub(crate) async fn new(
            name: &str,
            items: Vec<BaseItemDto>,
            answer: impl Fn(&Request) -> ResponseTemplate + Send + Sync + 'static,
        ) -> Self {
            Self::new_with(name, items, false, answer).await
        }

        pub(crate) async fn new_playing(
            name: &str,
            items: Vec<BaseItemDto>,
            answer: impl Fn(&Request) -> ResponseTemplate + Send + Sync + 'static,
        ) -> Self {
            Self::new_with(name, items, true, answer).await
        }

        async fn new_with(
            name: &str,
            items: Vec<BaseItemDto>,
            playing: bool,
            answer: impl Fn(&Request) -> ResponseTemplate + Send + Sync + 'static,
        ) -> Self {
            let server = MockServer::start().await;
            let answer = Arc::new(answer);
            let respond = answer.clone();
            Mock::given(any())
                .respond_with(move |request: &Request| respond(request))
                .mount(&server)
                .await;
            let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
            let dir = std::env::temp_dir().join(format!("tabbyfin-rune-menus-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a temporary config directory");
            // SAFETY: every test that touches the config holds the crate-wide guard while it's set.
            unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
            let store = KeyringFileStore::with_platform(Arc::new(FileOnlyStore), dir.clone());
            let state = State::new(Config::default(), Credentials::new(Arc::new(store)));
            let mut rt = spec()
                .with_state(state)
                .headless_runtime((1280., 860.), Env::new(true, 1.));
            rt.step_headless(0.);
            let auth: serde_json::Value =
                serde_json::from_str(include_str!("../../../jellyfin/tests/fixtures/12.2/authenticate.json"))
                    .expect("the auth fixture");
            let info: serde_json::Value =
                serde_json::from_str(include_str!("../../../jellyfin/tests/fixtures/12.2/public_info.json"))
                    .expect("the public info fixture");
            rt.state.signed_in(Session {
                client: jellyfin::Client::new(&server.uri(), tabbyfin_engine::session::client_info("test-device"))
                    .expect("the fixture address")
                    .with_token("token"),
                user: serde_json::from_value(auth["User"].clone()).expect("the fixture user"),
                server: serde_json::from_value(info).expect("the fixture server"),
            });
            rt.update(move |state: &mut State, tx: &mut Tx| {
                if let Some(browser) = state.browser_mut() {
                    browser.push(CardsPage { items, playing }, tx);
                }
            });
            rt.step_headless(0.016);
            Self {
                rt,
                server,
                dir,
                _serial: serial,
            }
        }

        pub(crate) fn settle(&mut self) {
            for _ in 0..60 {
                self.rt.step_headless(1. / 60.);
            }
        }

        pub(crate) fn wait<F: Fn(&rune::Runtime<State>) -> bool>(&mut self, what: &str, done: F) {
            let started = Instant::now();
            while !done(&self.rt) {
                assert!(
                    started.elapsed() < Duration::from_secs(10),
                    "timed out waiting for {what}"
                );
                self.rt.step_headless(0.016);
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        pub(crate) fn wait_for(&mut self, key: &str) {
            self.wait(key, |rt| rt.find(key).is_some());
        }

        pub(crate) fn at(&self, key: &str) -> (f32, f32) {
            self.rt.find(key).unwrap_or_else(|| panic!("the {key} element"))
        }

        pub(crate) fn shows(&self, key: &str) -> bool {
            self.rt.find(key).is_some()
        }

        pub(crate) fn click(&mut self, x: f32, y: f32) {
            self.rt.pointer_move(x, y);
            self.rt.step_headless(1. / 60.);
            self.rt.pointer_down(x, y);
            self.rt.step_headless(1. / 60.);
            self.rt.pointer_up(x, y);
            self.settle();
        }

        pub(crate) fn press(&mut self, key: &str) {
            self.settle();
            let (x, y) = self.at(key);
            self.click(x, y);
        }

        pub(crate) fn right_click(&mut self, key: &str) {
            self.settle();
            let (x, y) = self.at(key);
            self.rt.pointer_move(x, y);
            self.rt.step_headless(1. / 60.);
            self.rt.secondary_down(x, y);
            self.rt.secondary_up(x, y);
            self.settle();
        }

        pub(crate) fn key(&mut self, key: Key) {
            self.rt.key(KeyEvent::from(key));
            self.settle();
        }

        pub(crate) fn type_text(&mut self, text: &str) {
            for ch in text.chars() {
                self.rt.key(KeyEvent::from(Key::Text(ch.to_string())));
                self.rt.step_headless(0.0);
            }
            self.settle();
        }

        pub(crate) fn type_into(&mut self, key: &str, text: &str) {
            self.press(key);
            self.type_text(text);
        }

        pub(crate) fn text(&self, key: &str) -> Option<String> {
            self.rt
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
                .and_then(|element| element.text)
        }

        pub(crate) fn label(&self, key: &str) -> Option<String> {
            self.rt
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
                .and_then(|element| element.label)
        }

        pub(crate) fn has_text(&self, words: &str) -> bool {
            self.rt
                .elements()
                .into_iter()
                .any(|element| element.text.as_deref().is_some_and(|text| text.contains(words)))
        }

        pub(crate) fn open_playlist_dialog(&mut self, item: &BaseItemDto) {
            let item = item.clone();
            self.rt
                .update(move |state: &mut State, _: &mut Tx| state.carry_out(MenuAction::AddToPlaylist, &item));
            self.rt.step_headless(0.0);
        }

        pub(crate) async fn requests(&self) -> Vec<Request> {
            self.server.received_requests().await.expect("recorded requests")
        }

        pub(crate) async fn wait_for_request(&mut self, what: &str, done: impl Fn(&Request) -> bool) {
            let started = Instant::now();
            loop {
                let requests = self.server.received_requests().await.unwrap_or_default();
                if requests.iter().any(&done) {
                    return;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(10),
                    "timed out waiting for {what}"
                );
                self.rt.step_headless(0.016);
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    fn playlist(id: &str, name: &str, entries: u32) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": name,
            "Type": "Playlist",
            "ChildCount": entries,
        }))
        .expect("playlist")
    }

    fn lines(rows: &[Row]) -> Vec<(&str, Option<&str>, Option<u32>)> {
        rows.iter()
            .map(|row| (row.name.as_str(), row.playlist_id.as_deref(), row.entries))
            .collect()
    }

    #[test]
    fn every_playlist_until_something_is_typed() {
        let playlists = [playlist("a", "Action", 3), playlist("b", "Best of", 1)];
        assert_eq!(
            lines(&rows(&playlists, "")),
            [("Action", Some("a"), Some(3)), ("Best of", Some("b"), Some(1))]
        );
    }

    #[test]
    fn typing_filters_without_regard_to_case() {
        let playlists = [playlist("a", "Action", 3), playlist("b", "Best of", 1)];
        assert_eq!(
            lines(&rows(&playlists, "  be ")),
            [("Best of", Some("b"), Some(1)), ("be", None, None)],
            "a filter that names no playlist also offers to make one"
        );
        assert_eq!(
            lines(&rows(&playlists, "ACT")),
            [("Action", Some("a"), Some(3)), ("ACT", None, None)]
        );
    }

    #[test]
    fn a_name_nobody_has_offers_a_new_playlist() {
        let playlists = [playlist("a", "Action", 3)];
        assert_eq!(
            lines(&rows(&playlists, " Watch later ")),
            // The typed name is trimmed.
            [("Watch later", None, None)]
        );
    }

    #[test]
    fn a_name_a_playlist_already_has_offers_no_second_one() {
        let playlists = [playlist("a", "Action", 3)];
        assert_eq!(lines(&rows(&playlists, "action")), [("Action", Some("a"), Some(3))]);
    }

    #[test]
    fn nothing_but_a_new_playlist_before_any_exist() {
        assert_eq!(
            lines(&rows(&[], "First")),
            [("First", None, None)],
            "typing makes the first playlist"
        );
        assert!(rows(&[], "").is_empty());
    }

    #[tokio::test]
    async fn the_dialog_loads_filters_and_adds_to_the_chosen_playlist() {
        let item = movie("movie", "First Movie");
        let playlists = serde_json::json!({
            "Items": [
                { "Id": "road", "Name": "Road trip", "Type": "Playlist", "ChildCount": 14 },
                { "Id": "watch", "Name": "Watch later", "Type": "Playlist", "ChildCount": 2 }
            ],
            "TotalRecordCount": 2,
            "StartIndex": 0
        });
        let body = playlists.clone();
        let mut app = Harness::new("dialog-add", vec![item.clone()], move |request| {
            if request.method.as_str() == "GET" && request.url.path() == "/Items" {
                ResponseTemplate::new(200)
                    .set_body_json(body.clone())
                    .set_delay(Duration::from_millis(150))
            } else {
                standard(request)
            }
        })
        .await;
        app.open_playlist_dialog(&item);
        assert!(app.shows("dialog"), "the dialog opens over the page");
        assert_eq!(
            app.label("playlist-filter").as_deref(),
            Some(tr!("dialog-name").as_str())
        );
        assert_eq!(
            app.text("playlists-status").as_deref(),
            Some(tr!("dialog-loading-playlists").as_str())
        );
        app.wait_for("playlist-row-0");
        app.settle();
        let road_detail = entry_count(14);
        assert_eq!(
            app.label("playlist-row-0").as_deref(),
            Some(tr!("dialog-row-label", name = "Road trip", detail = road_detail.as_str()).as_str())
        );
        assert!(app.has_text("Road trip") && app.has_text(&road_detail));

        // Typing filters the list and offers the typed name as a new playlist.
        app.type_into("playlist-filter", "watch");
        let watch_detail = entry_count(2);
        assert_eq!(
            app.label("playlist-row-0").as_deref(),
            Some(tr!("dialog-row-label", name = "Watch later", detail = watch_detail.as_str()).as_str())
        );
        assert_eq!(
            app.label("playlist-row-1").as_deref(),
            Some(tr!("dialog-new-playlist", name = "watch").as_str())
        );

        // Enter picks the highlighted row: Watch later, checking first that it isn't there.
        let before = app.rt.state.browser().expect("signed in").services.user_data;
        app.key(Key::Enter);
        app.wait("the dialog to close", |rt| rt.find("dialog").is_none());
        app.wait("the toast", |rt| rt.find("toast-0").is_some());
        app.settle();
        assert!(
            app.has_text(&tr!("dialog-added", name = "Watch later")),
            "the toast names the playlist"
        );
        let user_data = app.rt.state.browser().expect("signed in").services.user_data;
        assert_eq!(user_data, before + 1, "open playlist pages reload");
        let requests = app.requests().await;
        let get = requests
            .iter()
            .position(|request| request.method.as_str() == "GET" && request.url.path() == "/Playlists/watch/Items")
            .expect("the duplicate check");
        let post = requests
            .iter()
            .position(|request| {
                request.method.as_str() == "POST"
                    && request.url.path() == "/Playlists/watch/Items"
                    && request
                        .url
                        .query_pairs()
                        .any(|(key, value)| key == "ids" && value == "movie")
            })
            .expect("the add request");
        assert!(get < post, "the check runs before the add");
        assert!(
            requests
                .iter()
                .any(|request| request.method.as_str() == "GET" && request.url.path() == "/Items"),
            "the playlists were listed"
        );
    }

    #[tokio::test]
    async fn a_new_name_makes_a_playlist_and_an_existing_entry_says_so() {
        let item = movie("movie", "First Movie");
        let playlists = serde_json::json!({
            "Items": [{ "Id": "action", "Name": "Action", "Type": "Playlist", "ChildCount": 3 }],
            "TotalRecordCount": 1,
            "StartIndex": 0
        });
        let body = playlists.clone();
        let mut app = Harness::new("dialog-new", vec![item.clone()], move |request| {
            if request.method.as_str() == "GET" && request.url.path() == "/Items" {
                ResponseTemplate::new(200).set_body_json(body.clone())
            } else {
                standard(request)
            }
        })
        .await;
        app.open_playlist_dialog(&item);
        app.wait_for("playlist-row-0");
        app.type_into("playlist-filter", "Watch later");
        assert_eq!(
            app.label("playlist-row-0").as_deref(),
            Some(tr!("dialog-new-playlist", name = "Watch later").as_str())
        );
        app.key(Key::Enter);
        app.wait("the dialog to close", |rt| rt.find("dialog").is_none());
        app.wait("the toast", |rt| rt.find("toast-0").is_some());
        app.settle();
        assert!(app.has_text(&tr!("dialog-created", name = "Watch later")));
        let requests = app.requests().await;
        let create = requests
            .iter()
            .find(|request| request.method.as_str() == "POST" && request.url.path() == "/Playlists")
            .expect("the create request");
        let sent: serde_json::Value = serde_json::from_slice(&create.body).expect("a JSON body");
        assert_eq!(sent["Name"], "Watch later");
        assert_eq!(sent["Ids"], serde_json::json!(["movie"]));
        assert_eq!(sent["IsPublic"], false);
    }

    #[tokio::test]
    async fn an_entry_already_in_the_playlist_is_not_added_twice() {
        let item = movie("movie", "First Movie");
        let playlists = serde_json::json!({
            "Items": [{ "Id": "action", "Name": "Action", "Type": "Playlist", "ChildCount": 3 }],
            "TotalRecordCount": 1,
            "StartIndex": 0
        });
        let body = playlists.clone();
        let mut app = Harness::new("dialog-already", vec![item.clone()], move |request| {
            match (request.method.as_str(), request.url.path()) {
                ("GET", "/Items") => ResponseTemplate::new(200).set_body_json(body.clone()),
                ("GET", "/Playlists/action/Items") => ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "Items": [{ "Id": "movie", "Name": "First Movie", "Type": "Movie" }],
                    "TotalRecordCount": 1,
                    "StartIndex": 0
                })),
                _ => standard(request),
            }
        })
        .await;
        app.open_playlist_dialog(&item);
        app.wait_for("playlist-row-0");
        app.key(Key::Enter);
        app.wait("the dialog to close", |rt| rt.find("dialog").is_none());
        app.wait("the toast", |rt| rt.find("toast-0").is_some());
        app.settle();
        assert!(app.has_text(&tr!("dialog-already-there", item = "First Movie", name = "Action")));
        let requests = app.requests().await;
        assert!(
            !requests
                .iter()
                .any(|request| request.method.as_str() == "POST" && request.url.path() == "/Playlists/action/Items"),
            "nothing is posted when it's already in the playlist"
        );
    }

    #[tokio::test]
    async fn keyboard_walks_the_rows_and_a_refusal_is_a_toast() {
        let item = movie("movie", "First Movie");
        let playlists = serde_json::json!({
            "Items": [
                { "Id": "road", "Name": "Road trip", "Type": "Playlist", "ChildCount": 14 },
                { "Id": "best", "Name": "Best of", "Type": "Playlist", "ChildCount": 1 }
            ],
            "TotalRecordCount": 2,
            "StartIndex": 0
        });
        let body = playlists.clone();
        let mut app = Harness::new("dialog-keys", vec![item.clone()], move |request| {
            match (request.method.as_str(), request.url.path()) {
                ("GET", "/Items") => ResponseTemplate::new(200).set_body_json(body.clone()),
                ("POST", "/Playlists/best/Items") => ResponseTemplate::new(403),
                _ => standard(request),
            }
        })
        .await;
        app.open_playlist_dialog(&item);
        app.wait_for("playlist-row-0");
        app.settle();
        // Down moves the highlight to the second playlist, and Enter picks it.
        app.key(Key::Down);
        app.key(Key::Enter);
        app.wait("the toast", |rt| rt.find("toast-0").is_some());
        app.settle();
        assert!(
            app.has_text(&tr!("dialog-cant-change", name = "Best of")),
            "a refused change says whose playlist it is"
        );
        assert!(app.shows("dialog"), "a refusal leaves the dialog open to try another");
        let requests = app.requests().await;
        assert!(
            requests
                .iter()
                .any(|request| { request.method.as_str() == "POST" && request.url.path() == "/Playlists/best/Items" })
        );
        // Escape closes it when no request is running.
        app.key(Key::Escape);
        assert!(!app.shows("dialog"));
    }

    #[tokio::test]
    async fn a_failed_playlist_load_says_why_and_escape_closes() {
        let item = movie("movie", "First Movie");
        let mut app = Harness::new("dialog-error", vec![item.clone()], |request| {
            if request.method.as_str() == "GET" && request.url.path() == "/Items" {
                ResponseTemplate::new(500)
            } else {
                standard(request)
            }
        })
        .await;
        app.open_playlist_dialog(&item);
        app.wait("the failed playlists", |rt| rt.find("playlists-status").is_some());
        app.settle();
        let status = app.text("playlists-status").expect("the error line");
        assert!(status.contains("500"), "{status}");
        assert!(!app.shows("playlist-row-0"));
        app.key(Key::Escape);
        assert!(!app.shows("dialog"), "Escape closes the dialog");
    }
}
