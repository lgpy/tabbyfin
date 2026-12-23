//! About: the app's version and whether it checks for new releases at launch.

use rune::El;

use super::model::*;
use super::rows;
use super::{SettingsPage, with_page};
use crate::theme::Look;

impl SettingsPage {
    pub(super) fn about_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();
        let version = version_row();
        if search.shows(&version) {
            out.push(rows::info(look, &version, env!("CARGO_PKG_VERSION").to_owned()));
        }
        let updates = check_for_updates_row();
        if search.shows(&updates) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &updates,
                at,
                self.config.check_for_updates.unwrap_or(true),
                Some(true),
                |state, value| {
                    with_page(state, |page, _| page.save(|config| config.check_for_updates = value));
                },
            ));
        }
        out
    }
}
