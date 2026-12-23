//! The bar floating over the pages: Back, the tabs in the middle, the account.

use jellyfin::models::BaseItemDto;
use rune::{El, Tx, el, row, text};
use tabbyfin_core::layout::SPOTLIGHT_BAR_H;
use tabbyfin_i18n::tr;

use super::Browser;
use super::library::LibraryPage;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Round, avatar, icons};

impl Browser {
    pub(super) fn bar(&self, _state: &State, scene: Scene) -> El {
        let look = scene.look;
        let open = self.open_tab_id();
        // An item opened from Home leaves no tab open but Home's.
        let mut tabs = row()
            .key("tabs")
            .h(42.)
            .padding(4.)
            .max_w((scene.width - 2. * 88.).max(120.))
            .radius(21.)
            .fill(look.frost())
            .border(1., look.surface_border)
            .scroll_x()
            .focus_group()
            .child(tab(look, None, tr!("shell-home"), open.is_none()));
        for library in self.home.libraries() {
            let on = open == Some(library.id.as_str());
            tabs = tabs.child(tab(look, Some(library.clone()), library.name.clone(), on));
        }
        let mut bar = el()
            .pin(Some(0.), Some(0.), Some(0.), None)
            .h(SPOTLIGHT_BAR_H)
            .child(row().pin(Some(0.), Some(0.), Some(0.), Some(0.)).center().child(tabs));
        if !self.pages.is_empty() {
            bar = bar.child(
                Round::new("back", &icons::ARROW_BACK, tr!("widget-back"))
                    .frosted()
                    .build(look)
                    .pin(Some(32.), Some(18.), None, None)
                    .on_press(|state: &mut State, tx: &mut Tx| state.back(tx)),
            );
        }
        let saved = self.services.session.saved_server();
        let (name, server) = (saved.username.clone(), saved.server_name.unwrap_or(saved.url));
        let account = tr!("shell-account-on", name = name, server = server);
        bar.child(
            avatar(look, &saved.username, 40.)
                .key("account")
                .pin(None, Some(18.), Some(32.), None)
                .role("img")
                .label(account.clone())
                .help(account),
        )
    }
}

pub(super) fn tab_key(tab: Option<&str>) -> String {
    format!("tab-{}", tab.unwrap_or("home"))
}

fn tab(look: Look, library: Option<BaseItemDto>, name: String, on: bool) -> El {
    let ink = if on { look.brand_foreground } else { look.ink };
    let tab = el()
        .key(tab_key(library.as_ref().map(|library| library.id.as_str())))
        .h(34.)
        .px(16.)
        .shrink_by(0.)
        .center()
        .radius(17.)
        .role("tab")
        .label(name.clone())
        .focusable(true)
        .focus_selected(on)
        .press_on_return()
        .focus_ring(2., 1., look.brand)
        .cursor(rune::Cursor::Pointer)
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                let page = library
                    .as_ref()
                    .map(|library| LibraryPage::new(library, false, browser.requests()));
                browser.open_tab(page, tx);
            }
        })
        .child(text(name).font(look.text(theme::SM)).color(ink).nowrap());
    if on {
        tab.fill(look.brand)
    } else {
        tab.hover(look.ink.alpha(0.08))
    }
}
