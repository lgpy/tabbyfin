//! The bar floating over the pages: Back, the tabs in the middle, the account. Libraries that
//! don't fit fold into a More menu, and the bar slides away while the page scrolls down and
//! comes back as it scrolls up.

use std::cell::Cell;
use std::rc::Rc;

use jellyfin::models::BaseItemDto;
use rune::{Cursor, Curve, El, ScrollPos, Tx, Waker, el, icon, row};
use tabbyfin_core::layout::SPOTLIGHT_BAR_H;
use tabbyfin_i18n::tr;

use super::library::LibraryPage;
use super::{Browser, account, cast, syncplay};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Entry, Item, Round, icons, motion, phrase, tag};

/// How long the bar takes to slide away or back, in seconds.
const SLIDE: f32 = 0.2;
/// A tab's room either side of its label.
const TAB_PAD: f32 = 16.;
/// The room inside the tabs' pill, above and below and at either end.
const TAB_INSET: f32 = 4.;
/// The room More's caret takes after its word.
const MORE_CARET: f32 = 18.;
/// The scroll down in one direction that slides the bar away.
const RUN: f32 = 24.;
/// The scroll up that brings the bar back: any real movement.
const RETURN: f32 = 4.;

/// How the bar follows the page's scroll: it slides away on a run down and comes back on a
/// scroll up, at the page's top, and when another page comes up.
#[derive(Clone)]
pub(super) struct BarState {
    inner: Rc<BarInner>,
}

struct BarInner {
    hidden: Cell<bool>,
    /// How far the page has scrolled in one direction since it last turned, in points.
    run: Cell<f32>,
    last: Cell<f32>,
    /// The next scroll report only records where the page starts.
    fresh: Cell<bool>,
    /// How many of the libraries the bar last showed as tabs.
    shown: Cell<usize>,
    /// The bar changed and the app has to be drawn again for it to move.
    dirty: Cell<bool>,
    wake: Waker,
}

impl BarState {
    pub(super) fn new(wake: Waker) -> Self {
        Self {
            inner: Rc::new(BarInner {
                hidden: Cell::new(false),
                run: Cell::new(0.),
                last: Cell::new(0.),
                fresh: Cell::new(true),
                shown: Cell::new(0),
                dirty: Cell::new(false),
                wake,
            }),
        }
    }

    /// Starts over on another page, with the bar in place.
    pub(super) fn reset(&self) {
        self.inner.hidden.set(false);
        self.inner.run.set(0.);
        self.inner.fresh.set(true);
        self.inner.dirty.set(false);
    }

    /// Brings the bar back now, for the keyboard moving into it or a menu opening from it.
    pub(super) fn show(&self) {
        self.inner.hidden.set(false);
        self.inner.run.set(0.);
    }

    /// Whether the bar has slid away.
    pub(super) fn hidden(&self) -> bool {
        self.inner.hidden.get()
    }

    /// Takes whether the bar moved since the app last looked.
    pub(super) fn take_dirty(&self) -> bool {
        self.inner.dirty.replace(false)
    }

    /// Follows a scroll report, sliding the bar with the page.
    pub(super) fn follow(&self, pos: ScrollPos, room: f32) {
        let offset = pos.offset[1];
        let max = pos.max[1];
        if self.inner.fresh.replace(false) {
            self.inner.last.set(offset);
            self.inner.run.set(0.);
            return;
        }
        let last = self.inner.last.replace(offset);
        let hide = |hidden: bool| {
            self.inner.hidden.set(hidden);
            self.inner.dirty.set(true);
            (self.inner.wake)();
        };
        if offset <= 1. {
            self.inner.run.set(0.);
            if self.inner.hidden.get() {
                hide(false);
            }
            return;
        }
        let delta = offset - last;
        let at_end = offset >= (max - 1.).max(0.);
        if delta == 0. || (at_end && delta < 0.) {
            return;
        }
        let mut run = self.inner.run.get();
        if delta.signum() != run.signum() {
            run = 0.;
        }
        run += delta;
        self.inner.run.set(run);
        if run > RUN && max > room {
            if !self.inner.hidden.get() {
                hide(true);
            }
        } else if run < -RETURN && self.inner.hidden.get() {
            hide(false);
        }
    }

    fn shown_libs(&self) -> usize {
        self.inner.shown.get()
    }

    fn set_fit(&self, fit: Fit) {
        self.inner.shown.set(fit.shown);
    }
}

/// How many of the libraries show as tabs, and whether the rest fold into More.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fit {
    shown: usize,
    more: bool,
}

impl Fit {
    fn all(libs: usize) -> Self {
        Self {
            shown: libs,
            more: false,
        }
    }
}

impl Browser {
    pub(super) fn bar(&self, state: &State, scene: Scene) -> El {
        let look = scene.look;
        let online = self.services.online;
        let open = self.open_tab_id();
        let hidden = self.bar.hidden();
        let mut content = el()
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .opacity(if hidden { 0. } else { 1. })
            .opacity_motion(Curve::tween(SLIDE, motion::EASE_OUT));
        if online {
            let room = (scene.width - 2. * 232.).max(120.);
            let libraries = self.home.libraries();
            let home = tr!("shell-home");
            let favorites = tr!("home-favorites");
            let fit = fit_tabs(look, &home, libraries, &favorites, room);
            self.bar.set_fit(fit);
            let mut tabs = row()
                .key("tabs")
                .h(42.)
                .padding(4.)
                .max_w(room)
                .radius(21.)
                .fill(look.frost())
                .border(1., look.surface_border)
                .scroll_x()
                .focus_group()
                .child(tab(look, None, home, open.is_none()));
            for library in libraries.iter().take(fit.shown.min(libraries.len())) {
                let on = open == Some(library.id.as_str());
                tabs = tabs.child(tab(look, Some(library.clone()), library.name.clone(), on));
            }
            if fit.more && fit.shown < libraries.len() {
                tabs = tabs.child(more_tab(look, state.popup_open("more")).on_press(|state: &mut State| {
                    if let Some(browser) = state.browser_mut() {
                        browser.bar.show();
                    }
                    state.toggle_menu("more", more_menu);
                }));
            }
            tabs = tabs.child(
                tab_pill(look, Some(FAVORITES), favorites, open == Some(FAVORITES)).on_press(
                    |state: &mut State, tx: &mut Tx| {
                        if let Some(browser) = state.browser_mut() {
                            browser.open_favorites(tx);
                        }
                    },
                ),
            );
            content = content.child(row().pin(Some(0.), Some(0.), Some(0.), Some(0.)).center().child(tabs));
        }
        if self.can_go_back() {
            content = content.child(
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
        let bar = el()
            .key("bar")
            .pin(Some(0.), Some(0.), Some(0.), None)
            .h(SPOTLIGHT_BAR_H)
            .child(content.child(right.child(account::button(state, scene))));
        if hidden { bar.inert() } else { bar }
    }
}

/// The libraries that didn't fit, in the server's order, the open one marked.
fn more_menu(state: &State) -> Vec<Entry> {
    let Some(browser) = state.browser() else {
        return Vec::new();
    };
    let open = browser.open_tab_id().map(str::to_owned);
    let shown = browser.bar.shown_libs();
    let hidden: Vec<_> = browser.home.libraries().iter().skip(shown).cloned().collect();
    let mut entries = vec![Entry::Heading(tr!("shell-more-tabs"))];
    entries.extend(hidden.into_iter().map(|library| {
        let id = library.id.clone();
        let name = library.name.clone();
        Entry::Item(
            Item::new(format!("more-{id}"), name, move |state: &mut State, tx: &mut Tx| {
                if let Some(browser) = state.browser_mut() {
                    let page = LibraryPage::new(&library, false, browser.requests());
                    browser.open_tab(Some(page), tx);
                }
            })
            .checked(open.as_deref() == Some(id.as_str())),
        )
    }));
    entries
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
        .cursor(Cursor::Pointer)
        .child(phrase(look, theme::SM, ink, name).nowrap());
    if on {
        tab.fill(look.brand)
    } else {
        tab.hover(look.ink.alpha(0.08))
    }
}

/// The More tab, which opens the menu of the libraries that didn't fit.
fn more_tab(look: Look, open: bool) -> El {
    let name = tr!("shell-more-tabs");
    let mut tab = el()
        .key("more")
        .h(34.)
        .px(16.)
        .shrink_by(0.)
        .center()
        .radius(17.)
        .role("button")
        .label(name.clone())
        .focusable(true)
        .press_on_return()
        .expanded(open)
        .focus_ring(2., 1., look.brand)
        .cursor(Cursor::Pointer)
        .hover(look.ink.alpha(0.08))
        .child(
            row()
                .gap(2.)
                .items_center()
                .child(phrase(look, theme::SM, look.ink, name).nowrap())
                .child(icon(&icons::EXPAND_MORE, 18.).color(look.ink_muted)),
        );
    if open {
        tab = tab.fill(look.inset_hover);
    }
    tab
}

/// How wide a tab's label lays out, estimated from the text size so the tabs fit the pill.
fn tab_label_width(look: Look, name: &str) -> f32 {
    let size = look.text(theme::SM).size;
    name.chars().count() as f32 * size * 0.56 + 2. * TAB_PAD
}

fn more_tab_width(look: Look, more: &str) -> f32 {
    tab_label_width(look, more) + MORE_CARET
}

/// Which tabs fit in `room`: every library while they fit, otherwise as many as fit after Home
/// with More for the rest, Favorites always last.
fn fit_tabs(look: Look, home: &str, libraries: &[BaseItemDto], favorites: &str, room: f32) -> Fit {
    let widths: Vec<f32> = libraries
        .iter()
        .map(|library| tab_label_width(look, &library.name))
        .collect();
    let home = tab_label_width(look, home);
    let favorites = tab_label_width(look, favorites);
    let more = more_tab_width(look, &tr!("shell-more-tabs"));
    fit_widths(home, &widths, favorites, more, room)
}

fn fit_widths(home: f32, libraries: &[f32], favorites: f32, more: f32, room: f32) -> Fit {
    let inset = 2. * TAB_INSET;
    let libs = libraries.len();
    let all = home + libraries.iter().sum::<f32>() + favorites + inset;
    if all <= room {
        return Fit::all(libs);
    }
    for shown in (0..libs).rev() {
        let width = home + libraries[..shown].iter().sum::<f32>() + more + favorites + inset;
        if width <= room {
            return Fit { shown, more: true };
        }
    }
    Fit { shown: 0, more: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libraries_that_do_not_fit_fold_into_more() {
        let fit = fit_widths(60., &[80., 90., 70.], 80., 70., 400.);
        assert_eq!(fit, Fit::all(3));
        let fit = fit_widths(60., &[80., 90., 70.], 80., 70., 300.);
        assert_eq!(fit, Fit { shown: 1, more: true });
        let fit = fit_widths(60., &[80., 90., 70.], 80., 70., 100.);
        assert_eq!(fit, Fit { shown: 0, more: true });
        assert_eq!(fit_widths(60., &[], 80., 70., 300.), Fit::all(0));
    }

    #[test]
    fn a_scroll_down_hides_the_bar_and_a_scroll_up_brings_it_back() {
        let bar = BarState::new(std::sync::Arc::new(|| {}));
        let at = |offset: f32| {
            ScrollPos::from_parts(
                [0., offset],
                [0., 400.],
                [0., 800.],
                [0., 800.],
                rune::Direction::Ltr,
                rune::ScrollSource::Direct,
            )
        };
        bar.follow(at(100.), 152.);
        bar.follow(at(110.), 152.);
        assert!(!bar.hidden(), "a small jiggle does not move the bar");
        bar.follow(at(140.), 152.);
        assert!(bar.hidden(), "a run down hides it");
        bar.follow(at(130.), 152.);
        assert!(!bar.hidden(), "any real scroll up brings it back");
    }
}
