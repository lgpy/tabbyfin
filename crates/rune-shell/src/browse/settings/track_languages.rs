//! Playback languages: known languages, and the default audio and subtitle tracks for movies,
//! series and anime, chosen in a two-column picker panel.

use rune::{El, TextEdit, Tx, col, el, row};
use tabbyfin_core::track_languages::{self, MediaKind, Preference, TrackLanguages};
use tabbyfin_i18n::tr;

use super::model::*;
use super::rows;
use super::{SettingsPage, jump_to, walk, with_page};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Button, Entry, Item, Round, icons, input, input_box, phrase, place_key, select};

/// The known-language menu's fixed order while it is open, so toggling one doesn't move the next
/// row under the pointer.
pub(super) struct KnownLanguageMenu {
    choices: Vec<(String, String)>,
    known_count: usize,
}

fn choices_for(prefs: &TrackLanguages) -> Vec<(&str, &str)> {
    let known = prefs.known.as_deref().unwrap_or_default();
    let saved = TRACK_MEDIA.iter().flat_map(|&kind| {
        let defaults = prefs.defaults(kind);
        [&defaults.audio, &defaults.subtitles]
            .into_iter()
            .filter_map(|pref| match pref {
                Some(Preference::Language(code)) => Some(code.as_str()),
                _ => None,
            })
    });
    track_languages::choices(known, saved)
}

/// What the opener says for a track: the fixed choice's name, or a language's.
fn track_label(
    preference: Option<&Preference>,
    languages: &[(&str, &str)],
    server: &str,
    original: &str,
    off: &str,
) -> String {
    match preference {
        None => server.to_owned(),
        Some(Preference::Original) => original.to_owned(),
        Some(Preference::Off) => off.to_owned(),
        Some(Preference::Language(code)) => languages
            .iter()
            .find(|(language, _)| *language == code.as_str())
            .map(|(_, label)| (*label).to_owned())
            .or_else(|| track_languages::display_name(code).map(str::to_owned))
            .unwrap_or_else(|| code.clone()),
    }
}

impl SettingsPage {
    fn known_choices(&self) -> Vec<(String, String)> {
        choices_for(&self.config.track_languages)
            .into_iter()
            .map(|(code, label)| (code.to_owned(), label.to_owned()))
            .collect()
    }

    /// The server's own language preferences, as a short line under Jellyfin default.
    fn server_track_detail(&self) -> String {
        let (audio, subtitles) = self.server.config.as_ref().map_or((None, None), |config| {
            (
                config
                    .audio_language_preference
                    .as_deref()
                    .filter(|code| !code.trim().is_empty())
                    .map(|code| self.track_language_name(code)),
                config
                    .subtitle_language_preference
                    .as_deref()
                    .filter(|code| !code.trim().is_empty())
                    .map(|code| self.track_language_name(code)),
            )
        });
        match (audio, subtitles) {
            (Some(audio), Some(subtitles)) => tr!(
                "settings-track-languages-server-both",
                audio = audio,
                subtitles = subtitles
            ),
            (Some(audio), None) => tr!("settings-track-languages-server-audio", audio = audio),
            (None, Some(subtitles)) => tr!("settings-track-languages-server-subtitles", subtitles = subtitles),
            (None, None) => tr!("settings-track-languages-server-none"),
        }
    }

    fn track_language_name(&self, code: &str) -> String {
        let Some(normalized) = track_languages::normalize(code) else {
            return code.to_owned();
        };
        self.server
            .languages
            .iter()
            .find(|(server, _)| track_languages::normalize(server).as_deref() == Some(normalized.as_str()))
            .map(|(_, name)| name.clone())
            .or_else(|| track_languages::display_name(&normalized).map(str::to_owned))
            .unwrap_or(normalized)
    }

    pub(super) fn track_languages_rows(
        &self,
        look: Look,
        search: &Search,
        section: usize,
        index: &mut usize,
    ) -> Vec<El> {
        let mut out = Vec::new();
        let prefs = &self.config.track_languages;
        let known = prefs.known.as_deref().unwrap_or_default();
        let languages = choices_for(prefs);

        let setting = known_languages_row();
        if search.shows(&setting) {
            let at = rows::place(section, index);
            let anchor = place_key(at);
            let summary = if known.is_empty() {
                tr!("settings-known-languages-choose")
            } else {
                languages
                    .iter()
                    .take(known.len())
                    .map(|&(_, label)| label)
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let open_anchor = anchor.clone();
            let field = select(look, anchor.clone(), setting.label.clone(), summary)
                .w(220.)
                .on_key(move |state: &mut State, event: &rune::KeyEvent, tx: &mut Tx| {
                    let plain = !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo);
                    if plain && event.key == rune::Key::Down {
                        return walk(state, at, true, tx);
                    }
                    if plain && event.key == rune::Key::Up {
                        return walk(state, at, false, tx);
                    }
                    false
                })
                .on_press(move |state: &mut State, _: &mut Tx| {
                    if let Some((page, _, _)) = state.page_mut::<SettingsPage>() {
                        let known_count = page.config.track_languages.known.as_deref().map_or(0, |k| k.len());
                        let choices = page.known_choices();
                        page.known_languages_menu = Some(KnownLanguageMenu { choices, known_count });
                    }
                    state.toggle_menu(&open_anchor, |state: &State| known_menu_entries(state));
                });
            out.push(rows::setting_el(
                look,
                &setting,
                Some(setting.description.clone()),
                field,
            ));
        }

        let note = track_languages_note_row();
        if search.shows(&note) {
            let at = rows::place(section, index);
            let link_key = place_key(at);
            out.push(rows::note_link(
                look,
                &note,
                &link_key,
                Pane::Languages.title(),
                |state: &mut State, _: &mut Tx| jump_to(state, Pane::Languages),
            ));
        }

        for kind in TRACK_MEDIA {
            let setting = track_languages_row(kind);
            if !search.shows(&setting) {
                continue;
            }
            let at = rows::place(section, index);
            out.push(self.track_opener(look, &setting, at, kind, &languages));
        }
        out
    }

    fn track_opener(
        &self,
        look: Look,
        setting: &Row,
        at: tabbyfin_core::browse::Position,
        kind: MediaKind,
        languages: &[(&str, &str)],
    ) -> El {
        let defaults = self.config.track_languages.defaults(kind);
        let current_audio = defaults.audio.clone();
        let current_subtitles = defaults.subtitles.clone();
        let server_label = tr!("settings-track-language-server");
        let original_label = tr!("settings-track-language-original");
        let off_label = tr!("settings-track-language-off");
        let audio_label = track_label(
            current_audio.as_ref(),
            languages,
            &server_label,
            &original_label,
            &off_label,
        );
        let subtitles_label = track_label(
            current_subtitles.as_ref(),
            languages,
            &server_label,
            &original_label,
            &off_label,
        );
        let value = tr!(
            "settings-track-languages-opener-value",
            audio = audio_label,
            subtitles = subtitles_label
        );
        let anchor = place_key(at);
        let open_anchor = anchor.clone();
        let field = select(look, anchor.clone(), setting.label.clone(), value)
            .w(340.)
            .on_key(move |state: &mut State, event: &rune::KeyEvent, tx: &mut Tx| {
                let plain = !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo);
                if plain && event.key == rune::Key::Down {
                    return walk(state, at, true, tx);
                }
                if plain && event.key == rune::Key::Up {
                    return walk(state, at, false, tx);
                }
                false
            })
            .on_press(move |state: &mut State, _: &mut Tx| {
                if let Some((page, _, _)) = state.page_mut::<SettingsPage>() {
                    page.track_search = TextEdit::default();
                }
                state.toggle_panel(&open_anchor, move |state: &State, scene: Scene| {
                    track_panel(state, scene, kind)
                });
            });
        let mut control = row().items_center().gap(6.);
        if current_audio.is_some() || current_subtitles.is_some() {
            control = control.child(rows::reset_button(
                look,
                &setting.id,
                &server_label,
                move |state: &mut State| {
                    with_page(state, |page, _| {
                        page.save(|config| {
                            let defaults = config.track_languages.defaults_mut(kind);
                            defaults.audio = None;
                            defaults.subtitles = None;
                        });
                    });
                },
            ));
        }
        control = control.child(field);
        rows::setting_el(look, setting, Some(setting.description.clone()), control)
    }
}

fn known_menu_entries(state: &State) -> Vec<Entry> {
    let Some(page) = state.page::<SettingsPage>() else {
        return Vec::new();
    };
    let Some(menu) = &page.known_languages_menu else {
        return Vec::new();
    };
    let known = page.config.track_languages.known.as_deref().unwrap_or_default();
    let mut entries = Vec::with_capacity(menu.choices.len() + 1);
    for (index, (code, label)) in menu.choices.iter().enumerate() {
        if index == menu.known_count && index > 0 && index < menu.choices.len() {
            entries.push(Entry::Separator);
        }
        let on = known.iter().any(|known| known == code);
        let press_code = code.clone();
        entries.push(Entry::Item(
            Item::new(
                format!("known-{code}"),
                label.clone(),
                move |state: &mut State, _: &mut Tx| {
                    with_page(state, |page, _| {
                        let code = press_code.clone();
                        page.save(|config| {
                            let known = config.track_languages.known.get_or_insert_default();
                            if let Some(index) = known.iter().position(|known| known == &code) {
                                known.remove(index);
                            } else {
                                known.push(code);
                            }
                        });
                    });
                },
            )
            .checked(on)
            .stays(),
        ));
    }
    entries
}

fn pick_track(state: &mut State, kind: MediaKind, spec: Option<Preference>, audio: bool) {
    with_page(state, |page, _| {
        let current = {
            let defaults = page.config.track_languages.defaults(kind);
            if audio {
                defaults.audio.clone()
            } else {
                defaults.subtitles.clone()
            }
        };
        let value = if current == spec { None } else { spec };
        page.save(|config| {
            let defaults = config.track_languages.defaults_mut(kind);
            if audio {
                defaults.audio = value;
            } else {
                defaults.subtitles = value;
            }
        });
    });
}

fn track_panel(state: &State, scene: Scene, kind: MediaKind) -> El {
    let look = scene.look;
    let Some(page) = state.page::<SettingsPage>() else {
        return el();
    };
    let setting = track_languages_row(kind);
    let prefs = &page.config.track_languages;
    let languages = choices_for(prefs);
    let defaults = prefs.defaults(kind);
    let current_audio = defaults.audio.clone();
    let current_subtitles = defaults.subtitles.clone();
    let known = prefs.known.as_deref().unwrap_or_default();
    let server_label = tr!("settings-track-language-server");
    let original_label = tr!("settings-track-language-original");
    let off_label = tr!("settings-track-language-off");
    let server_detail = page.server_track_detail();

    let mut specs: Vec<Option<Preference>> = vec![None, Some(Preference::Original), Some(Preference::Off)];
    specs.extend(
        languages
            .iter()
            .map(|&(code, _)| Some(Preference::Language(code.to_owned()))),
    );

    let search_text = page.track_search.text.clone();
    let query = search_text.trim().to_lowercase();
    let mut rows = col()
        .w_full()
        .gap(2.)
        .max_h(340.)
        .scroll(rune::ScrollSpec::default())
        .focus_group();
    let mut shown = 0usize;
    for (index, spec) in specs.iter().enumerate() {
        let label = match (index, spec) {
            (0, _) => server_label.clone(),
            (1, _) => original_label.clone(),
            (2, _) => off_label.clone(),
            _ => languages[index - 3].1.to_owned(),
        };
        if !query.is_empty() && !label.to_lowercase().contains(&query) {
            continue;
        }
        let detail = (index == 0).then(|| server_detail.clone());
        let separated =
            (index == 3 && !known.is_empty()) || (index == 3 + known.len() && languages.len() > known.len());
        if separated && shown > 0 {
            rows = rows.child(el().w_full().h(1.).my(4.).shrink_by(0.).fill(look.surface_border));
        }
        shown += 1;
        let audio_mark = index != 2 && current_audio.as_ref() == spec.as_ref();
        let subtitles_mark = current_subtitles.as_ref() == spec.as_ref();
        let audio_name = tr!("settings-track-languages-use-audio", language = label.clone());
        let subtitles_name = tr!("settings-track-languages-use-subtitles", language = label.clone());
        let audio_spec = spec.clone();
        let subtitles_spec = spec.clone();
        let audio_button = Round::new(
            format!("track-{}-{index}-audio", kind_slug(kind)),
            &icons::VOLUME_UP,
            audio_name,
        )
        .size(30., 18.)
        .on(audio_mark)
        .disabled(index == 2)
        .build(look)
        .on_press(move |state: &mut State, _: &mut Tx| {
            pick_track(state, kind, audio_spec.clone(), true);
        });
        let subtitles_button = Round::new(
            format!("track-{}-{index}-subtitles", kind_slug(kind)),
            &icons::SUBTITLES,
            subtitles_name,
        )
        .size(30., 18.)
        .on(subtitles_mark)
        .build(look)
        .on_press(move |state: &mut State, _: &mut Tx| {
            pick_track(state, kind, subtitles_spec.clone(), false);
        });
        let mut words = col()
            .grow(1.)
            .shrink()
            .gap(2.)
            .child(phrase(look, theme::SM, look.ink, label).truncate());
        if let Some(detail) = detail {
            words = words.child(phrase(look, theme::XS, look.ink_muted, detail).truncate());
        }
        rows = rows.child(
            row()
                .w_full()
                .min_h(44.)
                .items_center()
                .gap(10.)
                .child(words)
                .child(audio_button)
                .child(subtitles_button),
        );
    }

    let mut list = col().w_full().gap(6.);
    if shown == 0 {
        list = list.child(phrase(
            look,
            theme::SM,
            look.ink_muted,
            tr!("menu-no-matches", search = search_text.trim()),
        ));
    } else {
        list = list.child(rows);
    }

    let edit = input(
        look,
        "track-search",
        &page.track_search,
        tr!("settings-track-languages-search"),
    )
    .on_edit(|state: &mut State| match state.page_mut::<SettingsPage>() {
        Some((page, _, _)) => &mut page.track_search,
        None => unreachable!("the settings page is open while its track picker is shown"),
    });
    let search_field = input_box(look, Some(&icons::SEARCH), edit, None);
    let headings = row()
        .w_full()
        .items_center()
        .gap(10.)
        .child(el().grow(1.))
        .child(
            phrase(
                look,
                theme::XS,
                look.ink_muted,
                tr!("settings-track-languages-column-audio"),
            )
            .w(52.)
            .center(),
        )
        .child(
            phrase(
                look,
                theme::XS,
                look.ink_muted,
                tr!("settings-track-languages-column-subtitles"),
            )
            .w(52.)
            .center(),
        );

    col()
        .w(440.)
        .gap(10.)
        .child(phrase(look, theme::LG, look.ink, setting.label.clone()).role("heading"))
        .child(phrase(
            look,
            theme::SM,
            look.ink_muted,
            tr!("settings-track-languages-picker-help"),
        ))
        .child(search_field)
        .child(headings)
        .child(list)
        .child(
            Button::brand("track-done", tr!("settings-track-languages-done"))
                .compact()
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.close_popup()),
        )
}

fn kind_slug(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Movie => "movie",
        MediaKind::Series => "series",
        MediaKind::Anime => "anime",
    }
}
