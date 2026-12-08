use rune::{Cx, El, Tx};

use crate::app::State;
use crate::views::{Page, placeholder};

#[derive(Default)]
pub struct CastingPage {}

impl Page for CastingPage {
    fn title(&self) -> String {
        "Casting".to_owned()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        placeholder(s, cx, "Casting")
    }
}
