//! The *Search for subtitles* dialog: the server's subtitle providers asked for a language, the
//! results listed, and the one picked downloaded into the item's library.

use std::time::Duration;

use jellyfin::Error;
use jellyfin::models::{
    BaseItemDto, Culture, ItemField, MediaSourceInfo, MediaStreamType, RemoteSubtitleInfo, UserDto,
};
use rune::{Cursor, El, Key, KeyEvent, ScrollSpec, Tx, col, icon, row};
use tabbyfin_core::item_menu;
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::toast::Toast;
use tabbyfin_i18n::{Language, tr};

use super::settings::track_row;
use crate::browse::Work;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Button, Dialog, Polled, dialog_heading, icons, phrase, select, waiting};

/// Outside width, as the playlist dialogs'.
const WIDTH: f32 = 520.;
/// The results scroll once they're this tall.
const LIST_MAX_H: f32 = 320.;
const LANGUAGE_W: f32 = 240.;
/// How often, and how many times, the item is read again for the downloaded stream.
const POLL_EVERY: Duration = Duration::from_secs(1);
const POLL_TIMES: usize = 15;

/// What the dialog did.
enum Downloaded {
    Added(Vec<MediaSourceInfo>),
    /// The server took the request but no new stream appeared.
    Missing,
}

enum Results {
    Loading,
    Loaded(Vec<RemoteSubtitleInfo>),
    Failed(String),
}

/// Opens the search for the item playing, searching in the user's subtitle language.
pub(super) fn open_search(state: &mut State) {
    let Some((item_id, item_name, language)) = state.browser().and_then(|browser| {
        let services = &browser.services;
        if !services.session.user.can_manage_subtitles() {
            return None;
        }
        let playing = services.playback.now_playing()?;
        if !item_menu::can_search_subtitles(&playing.item) {
            return None;
        }
        Some((
            playing.item.id.clone(),
            playing.item.name.clone(),
            initial_language(&services.session.user, tabbyfin_i18n::current()),
        ))
    }) else {
        return;
    };
    state.open_dialog(SubtitleSearch::new(item_id, item_name, language));
}

/// The *Search for subtitles* dialog while it's open.
pub(super) struct SubtitleSearch {
    item_id: String,
    item_name: String,
    language: String,
    languages: Vec<(String, String)>,
    results: Results,
    cultures: Option<Task<jellyfin::Result<Vec<Culture>>>>,
    searching: Option<Task<jellyfin::Result<Vec<RemoteSubtitleInfo>>>>,
    working: Option<Task<jellyfin::Result<Downloaded>>>,
    wants_cultures: bool,
    wants_search: bool,
    download_request: Option<usize>,
    picker_open: bool,
    highlighted: usize,
    keyboard: bool,
}

impl SubtitleSearch {
    fn new(item_id: String, item_name: String, language: String) -> Self {
        Self {
            item_id,
            item_name,
            language,
            languages: Vec::new(),
            results: Results::Loading,
            cultures: None,
            searching: None,
            working: None,
            wants_cultures: true,
            wants_search: true,
            download_request: None,
            picker_open: false,
            highlighted: 0,
            keyboard: false,
        }
    }

    fn language_name(&self) -> &str {
        self.languages
            .iter()
            .find(|(code, _)| *code == self.language)
            .map_or(self.language.as_str(), |(_, name)| name.as_str())
    }

    fn language_options(&self) -> Vec<(String, String)> {
        let mut options = self.languages.clone();
        if !options.iter().any(|(code, _)| *code == self.language) {
            options.insert(0, (self.language.clone(), self.language.clone()));
        }
        options
    }

    fn list(&self, look: Look, found: &[RemoteSubtitleInfo]) -> El {
        let highlighted = self.highlighted.min(found.len().saturating_sub(1));
        let rows = found.iter().enumerate().map(|(index, subtitle)| {
            let lit = index == highlighted;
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
            let leading = if subtitle.is_hash_match {
                icon(&icons::CHECK_CIRCLE, 18.).color(look.brand)
            } else {
                icon(&icons::SUBTITLES, 18.).color(look.ink_muted)
            };
            let mut words = col()
                .grow(1.)
                .shrink()
                .child(phrase(look, theme::SM, look.ink, subtitle.name.clone()).truncate());
            if !detail.is_empty() {
                words = words.child(phrase(look, theme::XS, look.ink_muted, detail).truncate());
            }
            let mut line = row()
                .key(format!("subtitle-search-result-{index}"))
                .w_full()
                .min_h(44.)
                .shrink_by(0.)
                .px(12.)
                .py(6.)
                .gap(10.)
                .items_center()
                .radius(theme::RADIUS)
                .hover_fill(look.inset_hover)
                .role("button")
                .label(label)
                .focusable(true)
                .press_on_return()
                .focus_highlight(look.inset_hover)
                .focus_ring(2., -2., look.brand)
                .cursor(Cursor::Pointer)
                .on_hover_change(move |state: &mut State, inside: bool, _: &mut Tx| {
                    if inside
                        && let Some(dialog) = state.dialog_mut::<SubtitleSearch>()
                        && (dialog.highlighted != index || dialog.keyboard)
                    {
                        dialog.highlighted = index;
                        dialog.keyboard = false;
                    }
                })
                .on_press(move |state: &mut State, _: &mut Tx| {
                    if let Some(dialog) = state.dialog_mut::<SubtitleSearch>()
                        && dialog.working.is_none()
                    {
                        dialog.download_request = Some(index);
                    }
                })
                .child(leading)
                .child(words);
            if lit {
                line = line.fill(look.inset_hover);
            }
            if lit && self.keyboard {
                line = line.border(1., look.brand);
            }
            line
        });
        col()
            .w_full()
            .max_h(LIST_MAX_H)
            .gap(6.)
            .padding(4.)
            .radius(theme::RADIUS)
            .fill(look.inset)
            .border(1., look.surface_border)
            .scroll(ScrollSpec::default())
            .focus_group()
            .children(rows)
    }
}

impl Dialog for SubtitleSearch {
    fn view(&self, scene: Scene) -> El {
        let look = scene.look;
        let options = self.language_options();
        let selected = options
            .iter()
            .position(|(code, _)| *code == self.language)
            .unwrap_or_default();
        let current_name = options
            .get(selected)
            .map_or_else(|| self.language.clone(), |(_, name)| name.clone());
        let option_codes: Vec<String> = options.iter().map(|(code, _)| code.clone()).collect();
        let mut body = col()
            .w_full()
            .gap(12.)
            .child(dialog_heading(
                look,
                tr!("subtitle-search-title"),
                Some(self.item_name.clone()),
            ))
            .child(
                row()
                    .w_full()
                    .gap(10.)
                    .items_center()
                    .child(phrase(look, theme::SM, look.ink_muted, tr!("subtitle-search-language")))
                    .child(
                        select(
                            look,
                            "subtitle-search-language",
                            tr!("subtitle-search-language"),
                            current_name,
                        )
                        .w(LANGUAGE_W)
                        .on_press(move |state: &mut State, tx: &mut Tx| {
                            if let Some(dialog) = state.dialog_mut::<SubtitleSearch>() {
                                dialog.picker_open = !dialog.picker_open;
                                if dialog.picker_open {
                                    let index = option_codes
                                        .iter()
                                        .position(|code| *code == dialog.language)
                                        .unwrap_or(0);
                                    tx.focus_when_shown(format!("subtitle-search-language-{index}"), true);
                                }
                            }
                        }),
                    ),
            );
        if self.picker_open {
            let rows = options.iter().enumerate().map(|(index, (code, name))| {
                let code = code.clone();
                track_row(
                    look,
                    format!("subtitle-search-language-{index}"),
                    name.clone(),
                    *code == self.language,
                    move |state: &mut State, _: &mut Tx| {
                        if let Some(dialog) = state.dialog_mut::<SubtitleSearch>() {
                            dialog.language = code.clone();
                            dialog.picker_open = false;
                            dialog.results = Results::Loading;
                            dialog.wants_search = true;
                        }
                    },
                )
            });
            body = body.child(
                col()
                    .key("subtitle-search-languages")
                    .w_full()
                    .max_h(180.)
                    .gap(2.)
                    .padding(4.)
                    .radius(theme::RADIUS)
                    .fill(look.inset)
                    .border(1., look.surface_border)
                    .scroll(ScrollSpec::default())
                    .focus_group()
                    .children(rows),
            );
        }
        let results = match &self.results {
            Results::Loading => phrase(look, theme::SM, look.ink_muted, tr!("subtitle-search-searching")),
            Results::Failed(message) => phrase(look, theme::SM, look.ink_muted, message.clone()),
            Results::Loaded(found) if found.is_empty() => {
                let language = self.language_name().to_owned();
                phrase(
                    look,
                    theme::SM,
                    look.ink_muted,
                    tr!("subtitle-search-none", language = language),
                )
            }
            Results::Loaded(found) => self.list(look, found),
        };
        body = body.child(results);
        if self.working.is_some() {
            body = body.child(waiting(look, tr!("subtitle-search-downloading")));
        }
        let cancel = Button::quiet("dialog-cancel", tr!("widget-cancel"))
            .build(look)
            .on_press(|state: &mut State, _: &mut Tx| state.close_dialog());
        body.child(row().w_full().pt(20.).justify_end().child(cancel)).on_key(
            |state: &mut State, event: &KeyEvent, tx: &mut Tx| {
                let mods = event.mods;
                if mods.cmd || mods.ctrl || mods.alt || mods.logo {
                    return false;
                }
                let focused_language = tx
                    .focused()
                    .is_some_and(|key| key.starts_with("subtitle-search-language"));
                let Some(dialog) = state.dialog_mut::<SubtitleSearch>() else {
                    return false;
                };
                if dialog.picker_open || dialog.working.is_some() {
                    return false;
                }
                let count = match &dialog.results {
                    Results::Loaded(found) => found.len(),
                    _ => 0,
                };
                if count == 0 {
                    return false;
                }
                match event.key {
                    Key::Down | Key::Up => {
                        let step = if event.key == Key::Down { 1 } else { -1 };
                        dialog.highlighted = (dialog.highlighted as i32 + step).rem_euclid(count as i32) as usize;
                        dialog.keyboard = true;
                        tx.scroll_into_view(format!("subtitle-search-result-{}", dialog.highlighted));
                        true
                    }
                    Key::Enter if !(focused_language && !dialog.keyboard) => {
                        dialog.download_request = Some(dialog.highlighted.min(count - 1));
                        true
                    }
                    _ => false,
                }
            },
        )
    }

    fn poll(&mut self, work: &mut Work) -> Polled {
        let mut changed = false;
        if self.wants_cultures {
            self.wants_cultures = false;
            let client = work.services.session.client.clone();
            self.cultures = Some(work.requests.spawn(async move { client.cultures().await }));
            changed = true;
        }
        if self.wants_search {
            self.wants_search = false;
            let client = work.services.session.client.clone();
            let (item_id, language) = (self.item_id.clone(), self.language.clone());
            self.results = Results::Loading;
            self.highlighted = 0;
            self.keyboard = false;
            self.searching = Some(
                work.requests
                    .spawn(async move { client.search_subtitles(&item_id, &language, false).await }),
            );
            changed = true;
        }
        if let Some(result) = self.cultures.as_mut().and_then(Task::poll) {
            self.cultures = None;
            if let Ok(cultures) = result {
                self.languages = language_list(cultures);
                changed = true;
            }
        }
        if let Some(result) = self.searching.as_mut().and_then(Task::poll) {
            self.searching = None;
            self.results = match result {
                Ok(mut found) => {
                    found.sort_by_key(|subtitle| !subtitle.is_hash_match);
                    Results::Loaded(found)
                }
                Err(Error::Forbidden) => Results::Failed(tr!("subtitle-search-forbidden")),
                Err(err) => Results::Failed(work.services.handle_error(&err)),
            };
            self.highlighted = 0;
            self.keyboard = false;
            changed = true;
        }
        if let Some(index) = self.download_request.take()
            && self.working.is_none()
            && let Results::Loaded(found) = &self.results
            && let Some(subtitle) = found.get(index)
        {
            let client = work.services.session.client.clone();
            let (item_id, subtitle_id) = (self.item_id.clone(), subtitle.id.clone());
            self.working = Some(work.requests.spawn(async move {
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
            changed = true;
        }
        if let Some(result) = self.working.as_mut().and_then(Task::poll) {
            self.working = None;
            match result {
                Ok(Downloaded::Added(sources)) => {
                    work.services.add_downloaded_subtitle(&self.item_id, &sources);
                    work.services.toast(Toast::success(tr!("subtitle-search-added")));
                    return Polled::Close;
                }
                Ok(Downloaded::Missing) => {
                    work.services.toast(Toast::error(tr!("subtitle-search-not-downloaded")));
                    changed = true;
                }
                Err(err) => {
                    let message = match err {
                        Error::Forbidden => tr!("subtitle-search-forbidden"),
                        err => work.services.handle_error(&err),
                    };
                    work.services.toast(Toast::error(message));
                    changed = true;
                }
            }
        }
        if changed { Polled::Changed } else { Polled::Same }
    }

    fn width(&self) -> f32 {
        WIDTH
    }
}

/// How many external subtitle streams the item's versions have between them.
fn external_subtitles(item: &BaseItemDto) -> usize {
    item.media_sources
        .iter()
        .flat_map(|source| &source.media_streams)
        .filter(|stream| stream.kind == MediaStreamType::Subtitle && stream.is_external_file())
        .count()
}

/// The language the search starts in: the user's subtitle language, else the interface's.
pub(super) fn initial_language(user: &UserDto, interface: Language) -> String {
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

/// The server's cultures as sorted (three-letter code, display name), one per code.
pub(super) fn language_list(cultures: Vec<Culture>) -> Vec<(String, String)> {
    let mut languages: Vec<(String, String)> = cultures
        .into_iter()
        .filter_map(|culture| {
            let code = culture.three_letter_iso_language_name.filter(|code| !code.is_empty())?;
            Some((code, culture.display_name))
        })
        .collect();
    languages.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
    languages.dedup_by(|a, b| a.0 == b.0);
    languages
}

/// What a result says about itself, after its name.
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
            digits = tabbyfin_i18n::grouped(count.into())
        )),
        (_, Some(rating)) if rating > 0. => {
            parts.push(tr!(
                "subtitle-search-rating",
                rating = tabbyfin_i18n::decimal(format!("{rating:.1}"))
            ));
        }
        _ => {}
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{Culture, RemoteSubtitleInfo, UserDto};

    use super::{Language, detail, initial_language, language_list};

    fn user(preference: Option<&str>) -> UserDto {
        serde_json::from_value(serde_json::json!({
            "Id": "u", "Name": "dev",
            "Configuration": { "SubtitleLanguagePreference": preference },
        }))
        .expect("a user")
    }

    #[test]
    fn the_search_starts_in_the_users_language_or_the_interfaces() {
        assert_eq!(initial_language(&user(Some("fra")), Language::English), "fra");
        assert_eq!(initial_language(&user(Some("")), Language::PortuguesePortugal), "por");
        assert_eq!(initial_language(&user(None), Language::Spanish), "spa");
        assert_eq!(initial_language(&user(None), Language::English), "eng");
    }

    #[test]
    fn the_cultures_are_sorted_and_deduplicated_by_code() {
        let cultures: Vec<Culture> = serde_json::from_value(serde_json::json!([
            { "DisplayName": "Spanish", "ThreeLetterISOLanguageName": "spa" },
            { "DisplayName": "english", "ThreeLetterISOLanguageName": "eng" },
            { "DisplayName": "English again", "ThreeLetterISOLanguageName": "eng" },
            { "DisplayName": "No code", "ThreeLetterISOLanguageName": null }
        ]))
        .expect("cultures");
        assert_eq!(
            language_list(cultures),
            [
                ("eng".to_owned(), "english".to_owned()),
                ("spa".to_owned(), "Spanish".to_owned())
            ]
        );
    }

    #[test]
    fn a_result_details_its_match_provider_format_and_downloads() {
        let subtitle: RemoteSubtitleInfo = serde_json::from_value(serde_json::json!({
            "Id": "sub", "Name": "English SRT", "ProviderName": "Open Subtitles",
            "Format": "srt", "IsHashMatch": true, "DownloadCount": 1284
        }))
        .expect("a subtitle");
        assert_eq!(
            detail(&subtitle),
            "Exact match · Open Subtitles · SRT · 1,284 downloads"
        );
    }
}
