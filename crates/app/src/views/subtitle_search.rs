//! The *Search for subtitles* dialog: the server's subtitle providers (the Open Subtitles
//! plugin and others) asked for a language, the results listed, and the one picked downloaded
//! into the item's library. The player's subtitle tab and the item's menu both open it, for
//! users whose policy allows subtitle management (`UserDto::can_manage_subtitles`).
//!
//! The server downloads in the background: its answer comes before the new stream does, so
//! once it has accepted the request the dialog reads the item's streams again until another
//! external subtitle shows up, and gives the item's versions to whoever opened the dialog
//! ([`Finished::Added`]); the player loads the new one into mpv.
//!
//! In Rune the dialog is state plus a mount into the kit layer, like `views/dialogs.rs`'s
//! authorise dialog: the owner (the player, later) calls [`SubtitleSearch::poll`] each frame
//! for the outcome and [`SubtitleSearch::mount`] from its view, and routes keys to
//! [`SubtitleSearch::on_key`] while it is up (Up/Down walk the results, Enter downloads the
//! highlighted one; Esc is the kit dialog's dismissal through on_close, refused while a
//! download is running — while the language picker's kit listbox is open the app's capture
//! stands aside and Rune's modal keys drive it). Presses on rows, the language picker,
//! Cancel and the kit modal's dismissal set shared flags the next poll carries out, a frame
//! later than the egui version's same-frame handling.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jellyfin::models::{
    BaseItemDto, Culture, ItemField, MediaSourceInfo, MediaStreamType, RemoteSubtitleInfo, UserDto,
};
use rune::{Cx, El, Key, ScrollSpec, col, el, row};

use crate::app::State;
use crate::i18n::{self, Language, tr};
use crate::keys::Press;
use crate::services::Services;
use crate::task::{Task, Wake};
use crate::theme;
use crate::toasts::Toast;
use crate::widgets::dialog;
use crate::widgets::label;
use crate::widgets::list_row::{Leading, ListRow, regular_height};
use crate::widgets::popup::step;
use crate::widgets::select;
use crate::widgets::surface;
use crate::widgets::text::Load;

/// Outside width, as the playlist dialogs'.
const WIDTH: f32 = 520.;
/// The results scroll once they're this tall.
const LIST_MAX_H: f32 = 320.;
const ROW_GAP: f32 = 6.;
const LANGUAGE_W: f32 = 240.;
/// How often, and how many times, the item is read again for the downloaded stream.
const POLL_EVERY: Duration = Duration::from_secs(1);
const POLL_TIMES: usize = 15;

/// The subtitles glyph and the exact-match check glyph (Material Symbols).
const ICON_SUBTITLES: &str = "\u{e048}";
const ICON_CHECK_CIRCLE: &str = "\u{f0be}";

/// What the dialog did this poll.
#[derive(Debug, Clone)]
pub enum Finished {
    /// Still open.
    Open,
    /// Closed without adding anything.
    Closed,
    /// A subtitle was added: the item's versions with it in them.
    Added(Vec<MediaSourceInfo>),
}

/// How a download ended.
enum Downloaded {
    Added(Vec<MediaSourceInfo>),
    /// The server took the request but no new stream appeared: it logs a failed download and
    /// answers success anyway.
    Missing,
}

pub struct SubtitleSearch {
    item_id: String,
    item_name: String,
    /// The language searched, a three-letter code.
    language: String,
    /// The server's languages as (code, name), once known.
    languages: Vec<(String, String)>,
    results: Load<Vec<RemoteSubtitleInfo>>,
    searching: Option<Task<jellyfin::Result<Vec<RemoteSubtitleInfo>>>>,
    cultures: Option<Task<jellyfin::Result<Vec<Culture>>>>,
    /// The download of the picked subtitle while it runs.
    working: Option<Task<jellyfin::Result<Downloaded>>>,
    /// The results row the keyboard is on, shared with the rows' press handlers.
    highlighted: Rc<Cell<usize>>,
    /// The keyboard put the highlight there (so it rings), shared with the `on_key` caller
    /// through poll: set by `on_key`, read by the view as a plain field would be stale there.
    keyboard: Rc<Cell<bool>>,
    /// A row was pressed: its index, for the next poll to download.
    picked: Rc<Cell<Option<usize>>>,
    /// A language was picked in the picker: its code, for the next poll to search in it. An
    /// Arc<Mutex<..>> because the picker's pick closure must be Send + Sync.
    language_picked: Arc<Mutex<Option<String>>>,
    /// Cancel or the kit dialog's dismissal asked to close (refused while a download runs).
    closed: Rc<Cell<bool>>,
    /// Whether a download is running, shared with the rows and the close handlers.
    busy: Rc<Cell<bool>>,
    /// The wake the dialog's tasks spawn through.
    wake: Wake,
}

impl SubtitleSearch {
    /// Opens the dialog on `item`, searching in the user's subtitle language.
    pub fn new(services: &Services, wake: &Wake, item: &BaseItemDto) -> Self {
        let client = services.session.client.clone();
        let cultures = Some(Task::spawn(wake, async move { client.cultures().await }));
        let mut dialog = Self {
            item_id: item.id.clone(),
            item_name: item.name.clone(),
            language: initial_language(&services.session.user, i18n::current()),
            languages: Vec::new(),
            results: Load::Loading,
            searching: None,
            cultures,
            working: None,
            highlighted: Rc::new(Cell::new(0)),
            keyboard: Rc::new(Cell::new(true)),
            picked: Rc::new(Cell::new(None)),
            language_picked: Arc::new(Mutex::new(None)),
            closed: Rc::new(Cell::new(false)),
            busy: Rc::new(Cell::new(false)),
            wake: wake.clone(),
        };
        let client = services.session.client.clone();
        dialog.search(&client);
        dialog
    }

    /// Looks for the language in `self.language`, dropping a search still running.
    fn search(&mut self, client: &jellyfin::Client) {
        let (item_id, language) = (self.item_id.clone(), self.language.clone());
        let client = client.clone();
        self.results = Load::Loading;
        self.highlighted.set(0);
        self.searching = Some(Task::spawn(&self.wake, async move {
            client.search_subtitles(&item_id, &language, false).await
        }));
    }

    pub fn item_id(&self) -> &str {
        &self.item_id
    }

    /// Whether a download is running: the dialog's rows and close are busy then.
    pub fn busy(&self) -> bool {
        self.working.is_some()
    }

    fn language_name(&self) -> &str {
        self.languages
            .iter()
            .find(|(code, _)| *code == self.language)
            .map_or(self.language.as_str(), |(_, name)| name.as_str())
    }

    fn count(&self) -> usize {
        match &self.results {
            Load::Loaded(found) => found.len(),
            _ => 0,
        }
    }

    /// A key while the dialog is up: Up/Down walk the results, Enter downloads the highlighted
    /// one. Esc never reaches here: it is the kit dialog's dismissal (see mount).
    /// Returns whether the key was used.
    pub fn on_key(&mut self, press: &Press, services: &mut Services) -> bool {
        let busy = self.busy();
        match press.key {
            Key::Down if !busy && self.count() > 0 => {
                let at = self.highlighted.get();
                self.highlighted.set(step(Some(at), 1, self.count()).unwrap_or(0));
                self.keyboard.set(true);
                true
            }
            Key::Up if !busy && self.count() > 0 => {
                let at = self.highlighted.get();
                self.highlighted.set(step(Some(at), -1, self.count()).unwrap_or(0));
                self.keyboard.set(true);
                true
            }
            Key::Enter if !busy && self.count() > 0 => {
                let index = self.highlighted.get();
                self.download(index, services);
                true
            }
            _ => false,
        }
    }

    /// Has the server download the result at `index`, then waits for the stream to appear.
    fn download(&mut self, index: usize, services: &Services) {
        if self.working.is_some() {
            return;
        }
        let Load::Loaded(found) = &self.results else { return };
        let Some(subtitle) = found.get(index) else { return };
        let client = services.session.client.clone();
        let (item_id, subtitle_id) = (self.item_id.clone(), subtitle.id.clone());
        let wake = self.wake.clone();
        self.working = Some(Task::spawn(&wake, async move {
            let fields = [ItemField::MediaSources];
            let before = external_subtitles(&client.item(&item_id, &fields).await?);
            client.download_subtitle(&item_id, &subtitle_id).await?;
            for _ in 0..POLL_TIMES {
                tokio::time::sleep(POLL_EVERY).await;
                let item = client.item(&item_id, &fields).await?;
                if external_subtitles(&item) > before {
                    return Ok(Downloaded::Added(item.media_sources));
                }
            }
            Ok(Downloaded::Missing)
        }));
        self.busy.set(true);
    }

    /// Polls the dialog's tasks and the flags its rows, picker and buttons set: the outcome
    /// for the owner this frame.
    pub fn poll(&mut self, services: &mut Services) -> Finished {
        if let Some(result) = self.cultures.as_mut().and_then(Task::poll) {
            self.cultures = None;
            if let Ok(cultures) = result {
                self.languages = crate::views::settings::language_list(cultures);
            }
        }
        if let Some(result) = self.searching.as_mut().and_then(Task::poll) {
            self.searching = None;
            self.results = match result {
                Ok(mut found) => {
                    sort_results(&mut found);
                    Load::Loaded(found)
                }
                Err(jellyfin::Error::Forbidden) => Load::Failed(tr!("subtitle-search-forbidden")),
                Err(err) => Load::Failed(services.handle_error(&err)),
            };
        }
        if let Some(result) = self.working.as_mut().and_then(Task::poll) {
            self.working = None;
            self.busy.set(false);
            match result {
                Ok(Downloaded::Added(sources)) => {
                    services.toast(Toast::success(tr!("subtitle-search-added")));
                    return Finished::Added(sources);
                }
                Ok(Downloaded::Missing) => {
                    services.toast(Toast::error(tr!("subtitle-search-not-downloaded")));
                }
                Err(err) => {
                    let message = match err {
                        jellyfin::Error::Forbidden => tr!("subtitle-search-forbidden"),
                        err => services.handle_error(&err),
                    };
                    services.toast(Toast::error(message));
                }
            }
        }
        self.busy.set(self.working.is_some());

        let count = self.count();
        if count > 0 {
            let at = self.highlighted.get().min(count - 1);
            self.highlighted.set(at);
        }

        let language = self
            .language_picked
            .lock()
            .expect("language pick")
            .take()
            .filter(|code| *code != self.language);
        if let Some(language) = language {
            self.language = language;
            let client = services.session.client.clone();
            self.search(&client);
        }
        if let Some(index) = self.picked.take() {
            self.download(index, services);
        }
        if self.closed.take() && !self.busy() {
            return Finished::Closed;
        }
        Finished::Open
    }

    /// Mounts the dialog into the kit layer (see `widgets::dialog::mount_dialog`): Esc, a
    /// click outside and the close button set `closed` through on_close (refused while a
    /// download runs, as Cancel is). The results list keeps its own scroll (max LIST_MAX_H).
    pub fn mount(&self, s: &State, cx: &mut Cx<State>) {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let busy = self.busy();
        self.busy.set(busy);
        let closed = self.closed.clone();
        let busy_flag = self.busy.clone();
        let on_close = move |_st: &mut State| {
            if !busy_flag.get() {
                closed.set(true);
            }
        };
        let mut contents = col().key("subtitle-search-contents").w_full().gap(0.0);
        contents = contents.child(self.language_select(s, &tokens, scale));
        contents = contents.child(el().key("subtitle-search-gap").h(surface::GAP_FIELD));
        contents = contents.child(self.list(busy, &tokens, scale, s, cx));
        if busy {
            contents = contents
                .child(el().key("subtitle-search-busy-gap").h(surface::GAP_FIELD))
                .child(surface::waiting(&tr!("subtitle-search-downloading"), &tokens, scale));
        }
        let close_on_press = self.closed.clone();
        let busy_on_press = self.busy.clone();
        let cancel = dialog::cancel_button(busy, &tokens, scale).on_press(move |_st: &mut State| {
            if !busy_on_press.get() {
                close_on_press.set(true);
            }
        });
        dialog::mount_dialog(
            s,
            cx,
            "subtitle-search",
            tr!("subtitle-search-title"),
            Some(self.item_name.clone()),
            busy,
            WIDTH,
            false,
            contents,
            Some(dialog::buttons(vec![cancel])),
            on_close,
        );
    }

    /// The language picker: a box over the server's languages, the current language's code
    /// shown first while the list is not in yet (or the server does not list it).
    fn language_select(&self, s: &State, tokens: &theme::Tokens, scale: f32) -> El {
        let mut options: Vec<(String, String)> = self.languages.clone();
        if !options.iter().any(|(code, _)| *code == self.language) {
            options.insert(0, (self.language.clone(), self.language.clone()));
        }
        let labels: Vec<&str> = options.iter().map(|(_, name)| name.as_str()).collect();
        let selected = options
            .iter()
            .position(|(code, _)| *code == self.language)
            .unwrap_or_default();
        let codes: Vec<String> = options.iter().map(|(code, _)| code.clone()).collect();
        let picked = self.language_picked.clone();
        let name = tr!("subtitle-search-language");
        row()
            .key("subtitle-search-language-row")
            .w_full()
            .gap(surface::GAP_ITEM)
            .center_y()
            .child(label::muted(name.clone(), tokens, scale))
            .child(select::select(
                "subtitle-search-language",
                s,
                LANGUAGE_W,
                &name,
                &labels,
                selected,
                false,
                tokens,
                scale,
                move |_st: &mut State, index: usize| {
                    if let Some(code) = codes.get(index) {
                        *picked.lock().expect("language pick") = Some(code.clone());
                    }
                },
            ))
    }

    /// The results (or what stands in for them), in the height they need up to [`LIST_MAX_H`].
    fn list(&self, _busy: bool, tokens: &theme::Tokens, scale: f32, s: &State, cx: &mut Cx<State>) -> El {
        let row_height = regular_height(scale);
        let rows = match &self.results {
            Load::Loaded(found) => found.len().max(1),
            _ => 1,
        };
        let height = (rows as f32 * (row_height + ROW_GAP) - ROW_GAP)
            .min(LIST_MAX_H)
            .max(row_height);
        let mut lines = col().key("subtitle-search-lines").w_full().gap(ROW_GAP);
        match &self.results {
            Load::Loading => {
                lines = lines.child(label::muted(tr!("subtitle-search-searching"), tokens, scale));
            }
            Load::Failed(message) => {
                lines = lines.child(label::muted(message.clone(), tokens, scale));
            }
            Load::Loaded(found) if found.is_empty() => {
                let language = self.language_name().to_owned();
                lines = lines.child(label::muted(
                    tr!("subtitle-search-none", language = language),
                    tokens,
                    scale,
                ));
            }
            Load::Loaded(found) => {
                let highlighted = self.highlighted.get();
                let keyboard = self.keyboard.get();
                for (index, subtitle) in found.iter().enumerate() {
                    let is_highlighted = index == highlighted;
                    lines = lines.child(subtitle_row(
                        subtitle,
                        index,
                        is_highlighted,
                        is_highlighted && keyboard,
                        tokens,
                        self.highlighted.clone(),
                        self.picked.clone(),
                        self.busy.clone(),
                        s,
                        cx,
                    ));
                }
            }
        }
        el().key("subtitle-search-list")
            .w_full()
            .h(height)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(lines)
    }
}

/// Exact matches first, then the provider's own order (a stable sort).
fn sort_results(found: &mut [RemoteSubtitleInfo]) {
    found.sort_by_key(|subtitle| !subtitle.is_hash_match);
}

/// How many external subtitle streams the item's versions have between them.
fn external_subtitles(item: &BaseItemDto) -> usize {
    item.media_sources
        .iter()
        .flat_map(|source| &source.media_streams)
        .filter(|stream| stream.kind == MediaStreamType::Subtitle && stream.is_external_file())
        .count()
}

/// The language the search starts in: the user's subtitle language, else the interface's. The
/// server wants three-letter codes, which is also how the preference is stored.
fn initial_language(user: &UserDto, interface: Language) -> String {
    let preferred = user
        .configuration
        .as_ref()
        .and_then(|config| config.subtitle_language_preference.as_deref())
        .map(str::trim)
        .filter(|code| !code.is_empty());
    match preferred {
        Some(code) => code.to_owned(),
        None => match interface {
            Language::English => "eng",
            Language::PortuguesePortugal => "por",
            Language::Spanish => "spa",
        }
        .to_owned(),
    }
}

/// What a result says about itself, after its name: whether it's made for this very file, the
/// provider, the format, and how often it was downloaded (or its rating).
fn detail(subtitle: &RemoteSubtitleInfo) -> String {
    let mut parts: Vec<String> = Vec::new();
    if subtitle.is_hash_match {
        parts.push(tr!("subtitle-search-exact"));
    }
    parts.extend(subtitle.provider_name.clone().filter(|name| !name.is_empty()));
    parts.extend(subtitle.format.as_ref().map(|format| format.to_uppercase()));
    match (subtitle.download_count, subtitle.community_rating) {
        (Some(count), _) if count > 0 => parts.push(tr!(
            "subtitle-search-downloads",
            count = count,
            digits = i18n::grouped(count.into())
        )),
        (_, Some(rating)) if rating > 0. => {
            parts.push(tr!(
                "subtitle-search-rating",
                rating = i18n::decimal(format!("{rating:.1}"))
            ));
        }
        _ => {}
    }
    parts.join(" · ")
}

/// One result's row: the press puts the highlight on it and asks for it to be downloaded
/// (unless a download is running).
#[allow(clippy::too_many_arguments)]
fn subtitle_row(
    subtitle: &RemoteSubtitleInfo,
    index: usize,
    highlighted: bool,
    ring: bool,
    tokens: &theme::Tokens,
    highlighted_cell: Rc<Cell<usize>>,
    picked: Rc<Cell<Option<usize>>>,
    busy_flag: Rc<Cell<bool>>,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let detail = detail(subtitle);
    let label = if detail.is_empty() {
        subtitle.name.clone()
    } else {
        tr!(
            "subtitle-search-row-label",
            name = subtitle.name.as_str(),
            detail = detail.as_str()
        )
    };
    ListRow::new(&subtitle.name)
        .sunk()
        .leading(if subtitle.is_hash_match {
            Leading::Icon(ICON_CHECK_CIRCLE, tokens.brand)
        } else {
            Leading::Icon(ICON_SUBTITLES, tokens.ink_muted)
        })
        .detail(Some(detail.as_str()).filter(|detail| !detail.is_empty()))
        .highlighted(highlighted)
        .ringed(ring)
        .no_hover()
        .label(&label)
        .build(
            move |_st: &mut State| {
                if !busy_flag.get() {
                    highlighted_cell.set(index);
                    picked.set(Some(index));
                }
            },
            s,
            cx,
        )
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{RemoteSubtitleInfo, UserDto};

    use super::{Language, detail, initial_language, sort_results};

    fn user(preference: Option<&str>) -> UserDto {
        serde_json::from_value(serde_json::json!({
            "Id": "u", "Name": "dev",
            "Configuration": { "SubtitleLanguagePreference": preference },
        }))
        .unwrap()
    }

    #[test]
    fn the_search_starts_in_the_users_language_or_the_interfaces() {
        assert_eq!(initial_language(&user(Some("fra")), Language::English), "fra");
        assert_eq!(initial_language(&user(Some("")), Language::PortuguesePortugal), "por");
        assert_eq!(initial_language(&user(None), Language::Spanish), "spa");
        assert_eq!(initial_language(&user(None), Language::English), "eng");
    }

    fn subtitle(name: &str, hash: bool) -> RemoteSubtitleInfo {
        serde_json::from_value(serde_json::json!({
            "Id": name, "Name": name, "IsHashMatch": hash,
            "ProviderName": "ProviderX", "Format": "srt", "DownloadCount": 12,
        }))
        .expect("a subtitle")
    }

    #[test]
    fn exact_matches_sort_first_in_the_providers_order() {
        let mut found = vec![
            subtitle("other-a", false),
            subtitle("exact-a", true),
            subtitle("other-b", false),
            subtitle("exact-b", true),
        ];
        sort_results(&mut found);
        let names: Vec<&str> = found.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["exact-a", "exact-b", "other-a", "other-b"]);
    }

    #[test]
    fn a_result_says_who_provided_it_and_in_what_format() {
        let text = detail(&subtitle("exact", true));
        assert!(text.contains("ProviderX"), "{text}");
        assert!(text.contains("SRT"), "{text}");
        assert!(text.contains("12"), "{text}");
        // The exact-match note leads, before the provider.
        assert!(!text.starts_with("ProviderX"), "{text}");
    }
}
