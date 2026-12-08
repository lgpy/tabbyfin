use rune::{Cx, El, Tx};

use crate::app::State;
use crate::views::{Page, placeholder};

#[derive(Default)]
pub struct SubtitleSearchPage {}

impl Page for SubtitleSearchPage {
    fn title(&self) -> String {
        "Subtitles".to_owned()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        placeholder(s, cx, "Subtitles")
    }
}
