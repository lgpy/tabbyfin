//! Appearance: the theme, text size, animations, spoiler protection and interface language.

use rune::El;
use tabbyfin_core::config::ThemePreference;
use tabbyfin_engine::services::AppEvent;
use tabbyfin_i18n::Language;
use tabbyfin_i18n::tr;

use super::model::*;
use super::rows;
use super::{SettingsPage, with_page};
use crate::theme::Look;

/// The text size choices beside following the system's.
const TEXT_SIZES: [u16; 5] = [90, 100, 115, 130, 150];

fn themes() -> [(ThemePreference, String); 3] {
    [
        (ThemePreference::System, tr!("settings-theme-system")),
        (ThemePreference::Light, tr!("settings-theme-light")),
        (ThemePreference::Dark, tr!("settings-theme-dark")),
    ]
}

impl SettingsPage {
    pub(super) fn appearance_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();

        let theme = theme_row();
        if search.shows(&theme) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &theme,
                at,
                themes().to_vec(),
                self.config.theme,
                Some(ThemePreference::default()),
                |state, value| {
                    with_page(state, |page, services| {
                        if page.save(|config| config.theme = value.unwrap_or_default()) {
                            services.events.push(AppEvent::AppearanceChanged);
                        }
                    });
                },
            ));
        }

        let system_scale = format!("{:.0}", look.system_scale() * 100.);
        let system = tr!("settings-text-size-system", scale = system_scale);
        let mut sizes: Vec<(Option<u16>, String)> = vec![(None, system)];
        sizes.extend(TEXT_SIZES.iter().map(|&percent| (Some(percent), format!("{percent}%"))));
        let text_size = text_size_row();
        if search.shows(&text_size) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &text_size,
                at,
                sizes,
                self.config.text_size,
                Some(None),
                |state, value| {
                    with_page(state, |page, services| {
                        if page.save(|config| config.text_size = value.flatten()) {
                            services.events.push(AppEvent::AppearanceChanged);
                        }
                    });
                },
            ));
        }

        let animations = animations_row();
        if search.shows(&animations) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &animations,
                at,
                self.config.animations.unwrap_or(true),
                Some(true),
                |state, value| {
                    with_page(state, |page, services| {
                        if page.save(|config| config.animations = value) {
                            services.events.push(AppEvent::AppearanceChanged);
                        }
                    });
                },
            ));
        }

        let spoilers = spoilers_row();
        if search.shows(&spoilers) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &spoilers,
                at,
                self.config.hide_spoilers.unwrap_or(false),
                Some(false),
                |state, value| {
                    with_page(state, |page, services| {
                        if page.save(|config| config.hide_spoilers = value) {
                            services.events.push(AppEvent::AppearanceChanged);
                        }
                    });
                },
            ));
        }

        let system_language = crate::system().name();
        let system = tr!("settings-language-system", language = system_language);
        let mut languages: Vec<(Option<Language>, String)> = vec![(None, system)];
        languages.extend(Language::ALL.map(|language| (Some(language), language.name().to_owned())));
        let language = language_row();
        if search.shows(&language) {
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &language,
                at,
                languages,
                self.config.language,
                Some(None),
                |state, value| {
                    with_page(state, |page, services| {
                        if page.save(|config| config.language = value.flatten()) {
                            services.events.push(AppEvent::AppearanceChanged);
                        }
                    });
                },
            ));
        }
        out
    }
}
