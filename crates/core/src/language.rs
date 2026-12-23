//! The interface languages shared by shells and persisted settings.
//!
//! This module owns only UI-independent language data and locale matching. Fluent catalogs,
//! number formatting, and discovery of the operating system's locales stay in each shell.

use serde::{Deserialize, Serialize};

/// The languages the interface has. Adding one is a variant here and its own
/// `i18n/<id>/tabbyfin.ftl` in the shell's catalogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "pt-PT")]
    PortuguesePortugal,
    #[serde(rename = "es")]
    Spanish,
}

impl Language {
    pub const ALL: [Language; 3] = [Language::English, Language::PortuguesePortugal, Language::Spanish];

    /// Its translations' folder, and the language id Fluent's plural rules go by.
    pub fn id(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::PortuguesePortugal => "pt-PT",
            Language::Spanish => "es",
        }
    }

    /// Its name in itself, as language pickers show them: whoever looks for it may not read the
    /// language the interface is in.
    pub fn name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::PortuguesePortugal => "Português (Portugal)",
            Language::Spanish => "Español",
        }
    }

    /// The language that stands in for a system locale (`pt-BR`, `en_US.UTF-8`, `pt`): ours in
    /// the same language. Any Portuguese gets Portugal's and any Spanish Spain's, the only ones
    /// there are.
    fn for_locale(locale: &str) -> Option<Language> {
        let language = locale.split(['-', '_', '.', '@']).next()?.to_ascii_lowercase();
        Language::ALL
            .into_iter()
            .find(|ours| ours.id().split('-').next() == Some(language.as_str()))
    }

    /// The first of the platform's preferred languages the app has, else English. The platform
    /// adapter supplies the locales; core does not read operating-system state.
    pub fn system_from<I, S>(locales: I) -> Language
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        locales
            .into_iter()
            .find_map(|locale| Language::for_locale(locale.as_ref()))
            .unwrap_or(Language::English)
    }
}

#[cfg(test)]
mod tests {
    use super::Language;

    #[test]
    fn follows_the_system_language() {
        assert_eq!(Language::for_locale("pt-PT"), Some(Language::PortuguesePortugal));
        assert_eq!(Language::for_locale("pt_BR.UTF-8"), Some(Language::PortuguesePortugal));
        assert_eq!(Language::for_locale("en-US"), Some(Language::English));
        assert_eq!(Language::for_locale("es-MX"), Some(Language::Spanish));
        assert_eq!(Language::for_locale("de-DE"), None);
    }

    #[test]
    fn system_locales_choose_the_first_supported_language_or_english() {
        assert_eq!(Language::system_from(["de-DE", "es-MX", "pt-PT"]), Language::Spanish);
        assert_eq!(
            Language::system_from([String::from("pt_BR.UTF-8")]),
            Language::PortuguesePortugal
        );
        assert_eq!(Language::system_from(Vec::<String>::new()), Language::English);
    }

    #[test]
    fn language_ids_keep_their_serde_shape() {
        for (language, id) in [
            (Language::English, "en"),
            (Language::PortuguesePortugal, "pt-PT"),
            (Language::Spanish, "es"),
        ] {
            let encoded = serde_json::to_string(&language).unwrap();
            assert_eq!(encoded, format!("\"{id}\""));
            assert_eq!(serde_json::from_str::<Language>(&encoded).unwrap(), language);
            assert_eq!(language.id(), id);
        }
    }
}
