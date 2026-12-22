//! The interface's language in this shell: the shared `tabbyfin-i18n` crate's loader, [`tr!`]
//! macro and number formatting, re-exported so every `crate::i18n::…` path keeps working, plus
//! the operating-system locale discovery, which stays in each shell.

pub(crate) use tabbyfin_i18n::{Language, apply, current, decimal, decimal_in, grouped, tr};

/// The first of the system's preferred languages the app has, else English. Tests always get
/// English, whatever the machine running them speaks. The OS locale list stays in this shell.
pub fn system() -> Language {
    if cfg!(test) {
        return Language::English;
    }
    Language::system_from(sys_locale::get_locales())
}

/// The interface's language for a config's `language`; `None` follows the system.
pub fn resolve(setting: Option<Language>) -> Language {
    setting.unwrap_or_else(system)
}
