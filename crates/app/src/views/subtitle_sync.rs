use rune::{Cx, El, Tx};

use crate::app::State;
use crate::views::{Page, placeholder};

#[derive(Default)]
pub struct SubtitleSyncPage {}

impl Page for SubtitleSyncPage {
    fn title(&self) -> String {
        "Subtitle sync".to_owned()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        placeholder(s, cx, "Subtitle sync")
    }
}
