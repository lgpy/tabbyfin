//! The Jellyfin server's part of Settings: the user's configuration (languages) read from the
//! server and saved in the background, and the account details.

use jellyfin::models::{Culture, SubtitleMode, UserConfiguration, UserConfigurationChanges};
use rune::{El, col, row};
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::toast::Kind;
use tabbyfin_i18n::tr;

use super::model::*;
use super::rows;
use super::{SettingsPage, Work, with_page};
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Button, avatar, notice, phrase, place_key, waiting};

/// The user's configuration as Settings shows it: loaded once the page opens, with changes
/// applied at once and saved in the background one request at a time.
#[derive(Default)]
pub(super) struct ServerSettings {
    pub config: Option<UserConfiguration>,
    load: Option<Task<jellyfin::Result<UserConfiguration>>>,
    /// The load failed: the Languages section says so, with Retry.
    pub failed: bool,
    /// The languages to choose from, as (code, name), sorted by name.
    pub languages: Vec<(String, String)>,
    cultures: Option<Task<jellyfin::Result<Vec<Culture>>>>,
    cultures_asked: bool,
    /// The saves' outcomes as of the last poll, to notice a new one.
    seen: Option<(u32, u32)>,
    /// Something was saved since the page opened, for the banner.
    pub saved: bool,
}

impl ServerSettings {
    pub(super) fn retry(&mut self) {
        self.failed = false;
        self.cultures_asked = !self.languages.is_empty();
    }

    pub(super) fn loading(&self) -> bool {
        self.load.is_some() || self.cultures.is_some() || (self.config.is_none() && !self.failed)
    }

    /// Starts the loads the page needs and takes in what came back.
    pub(super) fn poll(&mut self, work: &mut Work) -> bool {
        let mut changed = false;
        if self.config.is_none() && self.load.is_none() && !self.failed && !work.services.config_saves.busy() {
            let client = work.requests.client.clone();
            self.load = Some(
                work.requests
                    .spawn(async move { Ok(client.current_user().await?.configuration.unwrap_or_default()) }),
            );
            changed = true;
        }
        if !self.cultures_asked {
            self.cultures_asked = true;
            let client = work.requests.client.clone();
            self.cultures = Some(work.requests.spawn(async move { client.cultures().await }));
            changed = true;
        }
        if let Some(loaded) = self.load.as_mut().and_then(Task::poll) {
            self.load = None;
            match loaded {
                Ok(config) => self.config = Some(config),
                Err(err) => {
                    tracing::warn!("couldn't read the user's settings: {err}");
                    self.failed = true;
                }
            }
            changed = true;
        }
        if let Some(cultures) = self.cultures.as_mut().and_then(Task::poll) {
            self.cultures = None;
            match cultures {
                Ok(cultures) => self.languages = language_list(cultures),
                Err(err) => tracing::warn!("couldn't read the server's languages: {err}"),
            }
            changed = true;
        }
        let (saved, failed) = work.services.config_saves.outcomes();
        let (seen_saved, seen_failed) = self.seen.replace((saved, failed)).unwrap_or((saved, failed));
        if saved != seen_saved {
            self.saved = true;
            changed = true;
        }
        if failed != seen_failed {
            self.config = None;
            changed = true;
        }
        changed
    }

    /// Shows `changes` at once and hands them to the services to save.
    pub(super) fn change(
        &mut self,
        services: &mut tabbyfin_engine::services::Services,
        changes: UserConfigurationChanges,
    ) {
        if let Some(config) = &mut self.config {
            changes.apply(config);
        }
        services.save_user_configuration(changes);
    }

    /// A language picker's choices: any first, then the server's languages, and the current
    /// code by itself if the list doesn't have it.
    pub(super) fn language_choices(&self, current: &str) -> Vec<(String, String)> {
        let mut choices: Vec<(String, String)> = vec![("".to_owned(), tr!("settings-any-language"))];
        choices.extend(self.languages.iter().map(|(code, name)| (code.clone(), name.clone())));
        if !choices.iter().any(|(code, _)| code == current) {
            choices.push((current.to_owned(), current.to_owned()));
        }
        choices
    }
}

/// The server's cultures as (code, name), sorted by name, one per code.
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

fn subtitle_modes() -> [(SubtitleMode, String); 5] {
    [
        (SubtitleMode::Default, tr!("settings-mode-default")),
        (SubtitleMode::Smart, tr!("settings-mode-smart")),
        (SubtitleMode::OnlyForced, tr!("settings-mode-only-forced")),
        (SubtitleMode::Always, tr!("settings-mode-always")),
        (SubtitleMode::Off, tr!("settings-mode-none")),
    ]
}

impl SettingsPage {
    pub(super) fn languages_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();
        let Some(config) = self.server.config.clone() else {
            if self.server.failed {
                let mut control = col().items_start().gap(10.);
                control = control.child(notice(look, Kind::Error, tr!("settings-load-failed")));
                let at = rows::place(section, index);
                control = control.child(
                    Button::quiet(place_key(at), tr!("settings-retry"))
                        .height(34.)
                        .build(look)
                        .on_press(|state: &mut State, _: &mut rune::Tx| {
                            with_page(state, |page, _| page.server.retry());
                        }),
                );
                out.push(
                    col()
                        .w_full()
                        .py(12.)
                        .child(control)
                        .border_sides([0., 0., 1., 0.], look.surface_border),
                );
            } else {
                out.push(
                    row()
                        .w_full()
                        .py(16.)
                        .child(waiting(look, tr!("settings-loading")))
                        .border_sides([0., 0., 1., 0.], look.surface_border),
                );
            }
            return out;
        };

        let note = languages_note_row();
        if search.shows(&note) {
            out.push(rows::note(look, &note));
        }

        let current = config.audio_language_preference.clone().unwrap_or_default();
        let choices = self.server.language_choices(&current);
        let audio_language = audio_language_row();
        if search.shows(&audio_language) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &audio_language,
                at,
                choices,
                current,
                None,
                |state, value| {
                    if let Some(code) = value {
                        with_page(state, |page, services| {
                            page.server.change(
                                services,
                                UserConfigurationChanges {
                                    audio_language_preference: Some(code),
                                    ..Default::default()
                                },
                            );
                        });
                    }
                },
            ));
        }

        let play_default = play_default_audio_row();
        if search.shows(&play_default) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &play_default,
                at,
                config.play_default_audio_track,
                None,
                |state, value| {
                    if let Some(on) = value {
                        with_page(state, |page, services| {
                            page.server.change(
                                services,
                                UserConfigurationChanges {
                                    play_default_audio_track: Some(on),
                                    ..Default::default()
                                },
                            );
                        });
                    }
                },
            ));
        }

        let remember_audio = remember_audio_row();
        if search.shows(&remember_audio) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &remember_audio,
                at,
                config.remember_audio_selections,
                None,
                |state, value| {
                    if let Some(on) = value {
                        with_page(state, |page, services| {
                            page.server.change(
                                services,
                                UserConfigurationChanges {
                                    remember_audio_selections: Some(on),
                                    ..Default::default()
                                },
                            );
                        });
                    }
                },
            ));
        }

        let current = config.subtitle_language_preference.clone().unwrap_or_default();
        let choices = self.server.language_choices(&current);
        let subtitle_language = subtitle_language_row();
        if search.shows(&subtitle_language) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &subtitle_language,
                at,
                choices,
                current,
                None,
                |state, value| {
                    if let Some(code) = value {
                        with_page(state, |page, services| {
                            page.server.change(
                                services,
                                UserConfigurationChanges {
                                    subtitle_language_preference: Some(code),
                                    ..Default::default()
                                },
                            );
                        });
                    }
                },
            ));
        }

        let subtitle_mode = subtitle_mode_row();
        if search.shows(&subtitle_mode) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &subtitle_mode,
                at,
                subtitle_modes().to_vec(),
                config.subtitle_mode,
                None,
                |state, value| {
                    if let Some(mode) = value {
                        with_page(state, |page, services| {
                            page.server.change(
                                services,
                                UserConfigurationChanges {
                                    subtitle_mode: Some(mode),
                                    ..Default::default()
                                },
                            );
                        });
                    }
                },
            ));
        }

        let remember_subtitles = remember_subtitles_row();
        if search.shows(&remember_subtitles) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &remember_subtitles,
                at,
                config.remember_subtitle_selections,
                None,
                |state, value| {
                    if let Some(on) = value {
                        with_page(state, |page, services| {
                            page.server.change(
                                services,
                                UserConfigurationChanges {
                                    remember_subtitle_selections: Some(on),
                                    ..Default::default()
                                },
                            );
                        });
                    }
                },
            ));
        }
        out
    }

    pub(super) fn account_rows(
        &self,
        state: &State,
        look: Look,
        search: &Search,
        _section: usize,
        _index: &mut usize,
    ) -> Vec<El> {
        let mut out = Vec::new();
        let Some(session) = state.browser().map(|browser| &browser.services.session) else {
            return out;
        };
        let shown = [user_row(), server_row(), address_row()]
            .iter()
            .any(|row| search.shows(row));
        if shown {
            let server = session.server.server_name.clone().unwrap_or_else(|| "Jellyfin".into());
            let address = session.client.base_url().as_str().trim_end_matches('/').to_owned();
            let subtitle = format!("{server} · {address}");
            let user = session.user.name.as_str();
            let label = tr!("settings-signed-in-as", user = user, server = subtitle.as_str());
            out.push(
                row()
                    .key("account-row")
                    .w_full()
                    .min_h(56.)
                    .px(12.)
                    .gap(12.)
                    .items_center()
                    .radius(theme::RADIUS)
                    .fill(look.inset)
                    .role("group")
                    .label(label)
                    .child(avatar(look, user, 36.))
                    .child(
                        col()
                            .grow(1.)
                            .shrink()
                            .child(phrase(look, theme::BASE, look.ink, user.to_owned()).truncate())
                            .child(phrase(look, theme::XS, look.ink_muted, subtitle).truncate()),
                    ),
            );
        }
        let version_row = server_version_row();
        if search.shows(&version_row) {
            let version = session.server.version.clone().unwrap_or_else(|| "?".into());
            out.push(rows::info(look, &version_row, version));
        }
        out
    }
}
