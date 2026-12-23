//! A person: who they are and what they are in.

use rune::El;

use super::{Load, Page, Requests, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::ui::{empty, icons};

pub struct PersonPage {
    data: Load<()>,
}

impl PersonPage {
    pub fn new(_id: String, _: &Requests) -> Self {
        Self { data: Load::Loaded(()) }
    }
}

impl Page for PersonPage {
    fn loading(&self) -> bool {
        matches!(self.data, Load::Loading)
    }

    fn reload(&mut self, _: &Requests) {}

    fn poll(&mut self, _: &mut Work) -> bool {
        false
    }

    fn view(&self, _: &State, scene: Scene) -> El {
        rune::el()
            .w_full()
            .h(scene.height)
            .child(empty(scene.look, "page-empty", &icons::MOVIE, "…"))
    }
}
