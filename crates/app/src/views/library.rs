use rune::{Cx, El, Tx};

use crate::app::State;
use crate::views::{Page, placeholder};

pub struct LibraryPage {
    name: String,
}

impl LibraryPage {
    pub fn new(name: String) -> Self {
        Self { name }
    }
}

impl Page for LibraryPage {
    fn title(&self) -> String {
        "Library".to_owned()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        placeholder(s, cx, "Library")
    }
}
