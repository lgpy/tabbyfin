use rune::{Cx, El, Tx};

use crate::app::State;
use crate::views::{Page, placeholder};

#[derive(Default)]
pub struct DownloadsPage {}

impl Page for DownloadsPage {
    fn title(&self) -> String {
        "Downloads".to_owned()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        placeholder(s, cx, "Downloads")
    }
}
