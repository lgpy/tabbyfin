//! The bar floating over the pages: the mascot or Back and the tabs at the left, Search and the
//! account at the right. Libraries that don't fit fold into a More menu, and the bar slides away
//! while the page scrolls down and comes back as it scrolls up.

use std::cell::Cell;
use std::rc::Rc;

use jellyfin::models::BaseItemDto;
use rune::{Cursor, Curve, El, ScrollPos, Tx, Waker, el, icon, row};
use tabbyfin_core::layout::SPOTLIGHT_BAR_H;
use tabbyfin_i18n::tr;

use super::library::LibraryPage;
use super::search::SearchPage;
use super::{Browser, account, cast, syncplay};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Entry, Item, Round, SIDE, icons, mascot, motion, phrase, tag};

/// How long the bar takes to slide away or back, in seconds.
const SLIDE: f32 = 0.2;
/// Where the bar's row starts, how tall it is, and the mascot at its start.
const TOP: f32 = 21.;
const ROUND: f32 = 42.;
const MARK: f32 = 42.;
/// Between the mascot and the first tab's word.
const LEAD_GAP: f32 = 30.;
/// A tab's room either side of its label.
const TAB_PAD: f32 = 15.;
/// Search is a box this wide in a window at least that wide, and a round button in a narrower one.
const SEARCH_W: f32 = 300.;
const SEARCH_BOX_FROM: f32 = 1100.;
/// The room More's caret takes after its word.
const MORE_CARET: f32 = 18.;
/// The scroll down in one direction that slides the bar away.
const RUN: f32 = 24.;
/// How far the page has to have scrolled for the bar to need something behind it.
const OVER: f32 = 16.;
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

    /// Whether the page has scrolled under the bar.
    fn over_page(&self) -> bool {
        !self.inner.fresh.get() && self.inner.last.get() > OVER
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
        if (last > OVER) != (offset > OVER) {
            self.inner.dirty.set(true);
            (self.inner.wake)();
        }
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
        let hidden = self.bar.hidden();
        let mut content = el()
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .opacity(if hidden { 0. } else { 1. })
            .opacity_motion(Curve::tween(SLIDE, motion::EASE_OUT));
        if self.bar.over_page() {
            // The page runs under the bar here, and the tabs have nothing of their own behind them.
            let solid = look.backdrop_top.alpha(0.96);
            content = content.child(
                el().pin(Some(0.), Some(0.), Some(0.), None)
                    .h(SPOTLIGHT_BAR_H + 36.)
                    .linear_gradient(
                        std::f32::consts::PI,
                        [(0., solid), (0.6, solid), (1., look.backdrop_top.alpha(0.))],
                    ),
            );
        }
        let mut left = row()
            .pin(Some(SIDE), Some(TOP), None, None)
            .h(ROUND)
            .items_center()
            .gap(LEAD_GAP - TAB_PAD);
        // Its arrow, not its button's edge, is in line with the page.
        const REACH: f32 = 10.;
        if self.offers_back() {
            left = left.child(
                Round::new("back", &icons::ARROW_BACK, tr!("widget-back"))
                    .size(ROUND, 24.)
                    .on_picture()
                    .build(look)
                    .ml(-REACH)
                    .mr(REACH - 4.)
                    .on_press(|state: &mut State, tx: &mut Tx| state.back(tx)),
            );
        } else {
            left = left.child(mascot::mark(MARK).key("mark"));
        }
        let boxed = scene.width >= SEARCH_BOX_FROM;
        if online {
            let room = tabs_room(scene.width, boxed, cast::shows_button(scene));
            left = left.child(self.tabs(state, scene, room));
        }
        let mut right = row().pin(None, Some(TOP), Some(SIDE), None).gap(10.).items_center();
        if online {
            let search = if boxed {
                search_box(look)
            } else {
                Round::new("search", &icons::SEARCH, tr!("shell-search"))
                    .size(ROUND, 22.)
                    .frosted()
                    .build(look)
            };
            // The search page has its own box.
            if self.page::<SearchPage>().is_none() {
                right = right.child(search.on_press(|state: &mut State, tx: &mut Tx| {
                    if let Some(browser) = state.browser_mut() {
                        browser.open_search(tx);
                    }
                }));
            }
            right = right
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
            .child(content.child(left).child(right.child(account::button(state, scene))));
        if hidden { bar.inert() } else { bar }
    }

    /// Home, the libraries that fit in `room`, and Favorites, in plain words.
    fn tabs(&self, state: &State, scene: Scene, room: f32) -> El {
        let look = scene.look;
        let open = self.open_tab_id();
        let libraries = self.home.libraries();
        let home = tr!("shell-home");
        let favorites = tr!("home-favorites");
        let fit = fit_tabs(look, &home, libraries, &favorites, room);
        self.bar.set_fit(fit);
        let mut tabs = row()
            .key("tabs")
            .h(ROUND)
            .items_center()
            .max_w(room)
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
        tabs.child(
            tab_words(look, Some(FAVORITES), favorites, open == Some(FAVORITES)).on_press(
                |state: &mut State, tx: &mut Tx| {
                    if let Some(browser) = state.browser_mut() {
                        browser.open_favorites(tx);
                    }
                },
            ),
        )
    }
}

/// The room the tabs have between the mark and what's at the bar's right.
fn tabs_room(width: f32, boxed: bool, cast: bool) -> f32 {
    let search = if boxed { SEARCH_W } else { ROUND };
    let rounds = if cast { 3. } else { 2. };
    let right = search + rounds * (ROUND + 10.);
    (width - 2. * SIDE - ROUND - LEAD_GAP - right).max(120.)
}

/// Search as a box to type in: it opens the search page, whose field takes the typing.
fn search_box(look: Look) -> El {
    row()
        .key("search")
        .size(SEARCH_W, ROUND)
        .shrink_by(0.)
        .px(16.)
        .gap(10.)
        .items_center()
        .radius(ROUND / 2.)
        .fill(look.frost())
        .border(1., look.surface_border)
        .hover_fill(look.surface)
        .hover_border(look.ink_muted)
        .role("button")
        .label(tr!("shell-search"))
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 2., look.brand)
        .cursor(Cursor::Pointer)
        .child(icon(&icons::SEARCH, 20.).color(look.ink_muted))
        .child(phrase(look, theme::SM, look.ink_muted, tr!("shell-search")).nowrap())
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
    tab_words(look, id, name, on).on_press(move |state: &mut State, tx: &mut Tx| {
        if let Some(browser) = state.browser_mut() {
            let page = library
                .as_ref()
                .map(|library| LibraryPage::new(library, false, browser.requests()));
            browser.open_tab(page, tx);
        }
    })
}

/// A tab: its name, with a line under the open one's.
fn tab_words(look: Look, id: Option<&str>, name: String, on: bool) -> El {
    let words = if on {
        phrase(look, theme::BASE, look.ink, name.clone()).font(look.medium(theme::BASE))
    } else {
        phrase(look, theme::BASE, look.ink_muted, name.clone()).group_color(look.ink)
    };
    let tab = el()
        .key(tab_key(id))
        .h(ROUND)
        .px(TAB_PAD)
        .shrink_by(0.)
        .center()
        .radius(10.)
        .hover_group()
        .role("tab")
        .label(name)
        .focusable(true)
        .focus_selected(on)
        .press_on_return()
        .focus_ring(2., -4., look.brand)
        .cursor(Cursor::Pointer)
        .child(words.nowrap());
    if on {
        tab.child(
            el().pin(Some(TAB_PAD), None, Some(TAB_PAD), Some(0.))
                .h(3.)
                .radius(1.5)
                .fill(look.brand),
        )
    } else {
        tab
    }
}

/// The More tab, which opens the menu of the libraries that didn't fit.
fn more_tab(look: Look, open: bool) -> El {
    let name = tr!("shell-more-tabs");
    let ink = if open { look.ink } else { look.ink_muted };
    el().key("more")
        .h(ROUND)
        .px(TAB_PAD)
        .shrink_by(0.)
        .center()
        .radius(10.)
        .hover_group()
        .role("button")
        .label(name.clone())
        .focusable(true)
        .press_on_return()
        .expanded(open)
        .focus_ring(2., -4., look.brand)
        .cursor(Cursor::Pointer)
        .child(
            row()
                .gap(2.)
                .items_center()
                .child(phrase(look, theme::BASE, ink, name).group_color(look.ink).nowrap())
                .child(icon(&icons::EXPAND_MORE, 18.).color(ink)),
        )
}
/// How wide a tab's label lays out, estimated from the text size so the tabs fit the pill.
fn tab_label_width(look: Look, name: &str) -> f32 {
    let size = look.text(theme::BASE).size;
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
    let libs = libraries.len();
    let all = home + libraries.iter().sum::<f32>() + favorites;
    if all <= room {
        return Fit::all(libs);
    }
    for shown in (0..libs).rev() {
        let width = home + libraries[..shown].iter().sum::<f32>() + more + favorites;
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
        let fit = fit_widths(60., &[80., 90., 70.], 80., 70., 380.);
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
