use rune::{Cx, El, Tx};

use crate::app::State;
use crate::views::{Page, placeholder};

#[derive(Default)]
pub struct FavoritesPage {}

/// A favorites-kind page's title, as its shelf names it. (Ported properly with the page.)
pub fn kind_title(kind: jellyfin::models::BaseItemKind) -> String {
    use jellyfin::models::BaseItemKind::*;
    match kind {
        Movie => "Movies".into(),
        Series => "Shows".into(),
        Episode => "Episodes".into(),
        _ => String::new(),
    }
}

impl Page for FavoritesPage {
    fn title(&self) -> String {
        "Favorites".to_owned()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        placeholder(s, cx, "Favorites")
    }
}
