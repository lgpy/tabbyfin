//! Settings: every choice the app keeps, by section, with a search field.

use rune::El;

use super::{Load, Page, Requests, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::ui::{empty, icons};

pub struct SettingsPage {
    data: Load<()>,
}

impl SettingsPage {
    pub fn new(_: &Requests) -> Self {
        Self { data: Load::Loaded(()) }
    }
}

impl Page for SettingsPage {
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
