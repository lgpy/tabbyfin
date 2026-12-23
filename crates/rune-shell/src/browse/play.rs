//! Playing an item from a page: what its Play button does and says.

use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::{El, Tx};
use tabbyfin_engine::item_actions::MenuAction;
use tabbyfin_engine::item_menu::{is_playable, resume_point};
use tabbyfin_i18n::item_text::time_left;
use tabbyfin_i18n::tr;

use super::playlists::AddToPlaylist;
use crate::scene::Scene;
use crate::screens::State;
use crate::ui::{Button, icons};

/// What a Play button does with an item: plays it from where it was left, or a series' or
/// season's next episode. Nothing for what can't be played (a library).
pub fn play_action(item: &BaseItemDto) -> Option<MenuAction> {
    if is_playable(item) {
        let start = resume_point(item);
        Some(MenuAction::Play { start })
    } else {
        matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season).then_some(MenuAction::UpNext)
    }
}

/// The hero's main button for an item that plays: Play, or Resume with the time left.
pub fn play_button(scene: Scene, key: String, item: &BaseItemDto) -> Option<El> {
    let action = play_action(item)?;
    let resume = resume_point(item).is_some();
    let words = if resume { tr!("item-resume") } else { tr!("item-play") };
    let mut button = Button::brand(key, words).icon(&icons::PLAY_ARROW).height(44.);
    if let Some(left) = resume.then(|| time_left(item, item.run_time_ticks)).flatten() {
        button = button.note(left);
    }
    let item = item.clone();
    Some(
        button
            .build(scene.look)
            .on_press(move |state: &mut State, _: &mut Tx| state.carry_out(action, &item)),
    )
}

impl State {
    /// Does what a menu or a button chose for an item. *Add to playlist…* opens the dialog;
    /// *Play from here* with no list behind it plays the item alone.
    pub(crate) fn carry_out(&mut self, action: MenuAction, item: &BaseItemDto) {
        let dialog = if let Some(browser) = self.browser_mut() {
            match browser.services.carry_out(action, item) {
                Some(MenuAction::AddToPlaylist) => Some(AddToPlaylist::new(item, &browser.requests)),
                Some(MenuAction::PlayFromHere) => {
                    browser.services.play_from_here(vec![item.clone()]);
                    None
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(dialog) = dialog {
            self.open_dialog(dialog);
        }
    }
}
