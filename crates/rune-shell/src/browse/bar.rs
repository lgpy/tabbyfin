//! The bar floating over the pages: Back, the tabs in the middle, the account.

use jellyfin::models::BaseItemDto;
use rune::{El, Tx, el, row};
use tabbyfin_core::layout::SPOTLIGHT_BAR_H;
use tabbyfin_i18n::tr;

use super::library::LibraryPage;
use super::{Browser, account, cast, syncplay};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Round, icons, phrase, tag};

impl Browser {
    pub(super) fn bar(&self, state: &State, scene: Scene) -> El {
        let look = scene.look;
        let online = self.services.online;
        let open = self.open_tab_id();
        let mut bar = el().pin(Some(0.), Some(0.), Some(0.), None).h(SPOTLIGHT_BAR_H);
        if online {
            // An item opened from Home leaves no tab open but Home's.
            let mut tabs = row()
                .key("tabs")
                .h(42.)
                .padding(4.)
                .max_w((scene.width - 2. * 232.).max(120.))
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
            tabs = tabs.child(
                tab_pill(look, Some(FAVORITES), tr!("home-favorites"), open == Some(FAVORITES)).on_press(
                    |state: &mut State, tx: &mut Tx| {
                        if let Some(browser) = state.browser_mut() {
                            browser.open_favorites(tx);
                        }
                    },
                ),
            );
            bar = bar.child(row().pin(Some(0.), Some(0.), Some(0.), Some(0.)).center().child(tabs));
        }
        if self.can_go_back() {
            bar = bar.child(
                Round::new("back", &icons::ARROW_BACK, tr!("widget-back"))
                    .frosted()
                    .build(look)
                    .pin(Some(32.), Some(18.), None, None)
                    .on_press(|state: &mut State, tx: &mut Tx| state.back(tx)),
            );
        }
        let mut right = row().pin(None, Some(18.), Some(32.), None).gap(10.).items_center();
        if online {
            right = right
                .child(
                    Round::new("search", &icons::SEARCH, tr!("shell-search"))
                        .frosted()
                        .build(look)
                        .on_press(|state: &mut State, tx: &mut Tx| {
                            if let Some(browser) = state.browser_mut() {
                                browser.open_search(tx);
                            }
                        }),
                )
                .children(syncplay::button(state, scene))
                .children(cast::button(state, scene));
        } else {
            // The server couldn't be reached: the tag takes the round buttons' place.
            right = right.child(
                tag(look, Some(&icons::CLOUD_OFF), tr!("shell-offline"))
                    .key("offline-tag")
                    .role("img")
                    .label(tr!("shell-offline"))
                    .help(tr!("shell-offline-hint")),
            );
        }
        bar.child(right.child(account::button(state, scene)))
    }
}

/// What the Favorites page calls its tab, where a library's has its id.
pub(super) const FAVORITES: &str = "favorites";

pub(super) fn tab_key(tab: Option<&str>) -> String {
    format!("tab-{}", tab.unwrap_or("home"))
}

/// Home's tab, or a library's.
fn tab(look: Look, library: Option<BaseItemDto>, name: String, on: bool) -> El {
    let id = library.as_ref().map(|library| library.id.as_str());
    tab_pill(look, id, name, on).on_press(move |state: &mut State, tx: &mut Tx| {
        if let Some(browser) = state.browser_mut() {
            let page = library
                .as_ref()
                .map(|library| LibraryPage::new(library, false, browser.requests()));
            browser.open_tab(page, tx);
        }
    })
}

fn tab_pill(look: Look, id: Option<&str>, name: String, on: bool) -> El {
    let ink = if on { look.brand_foreground } else { look.ink };
    let tab = el()
        .key(tab_key(id))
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
        .child(phrase(look, theme::SM, ink, name).nowrap());
    if on {
        tab.fill(look.brand)
    } else {
        tab.hover(look.ink.alpha(0.08))
    }
}
