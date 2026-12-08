use rune::{Cx, El, Tx};

use crate::app::State;
use crate::views::{Page, placeholder};

pub struct PersonPage {
    #[allow(dead_code)]
    id: String,
    name: String,
    #[allow(dead_code)]
    from: Option<String>,
}

impl PersonPage {
    pub fn new(id: String, name: String, from: Option<String>) -> Self {
        Self { id, name, from }
    }
}

impl Page for PersonPage {
    fn title(&self) -> String {
        "Person".to_owned()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        placeholder(s, cx, "Person")
    }

}
