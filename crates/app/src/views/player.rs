//! The player page: the video and its controls, taking the whole window while something
//! plays. (Being ported; see git history for the egui version.)

use rune::{Cx, El, Tx, col, text};

use crate::app::State;
use crate::keys::{Action, Scope};
use crate::theme::over_video;
use crate::theme::text as text_style;
use crate::views::Page;

/// One volume key step, in percent: the player's keys and the cast remote share it.
pub const VOLUME_STEP: f64 = 5.;

pub struct PlayerPage {}

impl PlayerPage {
    pub fn new() -> Self {
        Self {}
    }
}

impl Page for PlayerPage {
    fn title(&self) -> String {
        "Player".to_owned()
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Player)
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        let scale = s.text_scale(cx);
        col()
            .key("player")
            .w_full()
            .h_full()
            .fill(over_video::BACKDROP)
            .center()
            .child(
                text("Player")
                    .font(text_style::style("lg", scale))
                    .color(over_video::FOREGROUND),
            )
    }

    fn on_key(&mut self, _action: Action, _services: &mut crate::services::Services, _nav: &mut Vec<crate::nav::NavRequest>, _tx: &mut Tx) -> bool {
        // The player's keys return with its port (playback controls via the services).
        false
    }
}
