//! The bars' menus: versions, the queue, chapters, audio, subtitles and the player's settings.

use rune::El;
use tabbyfin_engine::playback::NowPlaying;

use super::PlayerPage;
use crate::scene::Scene;
use crate::screens::State;

impl PlayerPage {
    /// Their buttons, left to right, between Next and full screen. Each opens a menu or a panel
    /// over the bar ([`State::toggle_menu_above`], [`State::toggle_panel_above`]).
    pub(super) fn menu_buttons(&self, _: &State, _: Scene, _: &NowPlaying) -> Vec<El> {
        Vec::new()
    }
}
