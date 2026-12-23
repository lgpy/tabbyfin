//! Settings: a menu of sections on the left and every section's rows in a scrolling column on
//! the right, filtered by a search field. Device settings save to this computer's config file;
//! integrations read the server's plugins; the Jellyfin server sections load and save the
//! signed-in user's configuration on the server.

mod about;
mod appearance;
mod audio;
mod defs;
mod home;
mod integrations;
mod model;
mod playback;
mod rows;
mod server;
mod storage;
mod subtitles;
mod track_languages;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use rune::{Cursor, El, Key, KeyEvent, TextEdit, Tx, Waker, col, el, icon, row};
use tabbyfin_core::browse::Section;
use tabbyfin_core::config::Config;
use tabbyfin_core::layout::SPOTLIGHT_BAR_H;
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::services::Services;
use tabbyfin_engine::toast::Toast;
use tabbyfin_i18n::tr;

use self::audio::Devices;
use self::home::Libraries;
use self::integrations::{Lapse, Plugins};
use self::model::*;
use self::server::ServerSettings;
use self::storage::Job;
use self::track_languages::KnownLanguageMenu;
use super::{Page, Requests, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{icons, input, phrase, place_key, search_box, tag};

/// The width of the Spotlight block: menu, gap and the readable column.
const BLOCK_W: f32 = 1116.;
/// The menu's width, and the width of the column of rows.
const MENU_W: f32 = 232.;
const COLUMN_MAX_W: f32 = 760.;
/// Where the menu stays, and where a section's heading goes when it's chosen there.
const MENU_TOP: f32 = SPOTLIGHT_BAR_H + 16.;
const HEADING_TOP: f32 = MENU_TOP + 4.;

pub struct SettingsPage {
    /// The config as the page last read or wrote it, for the controls' values.
    config: Config,
    search: TextEdit,
    /// What a storage button started (clearing the image cache, opening the logs folder).
    job: Option<Task<Job>>,
    devices: Devices,
    /// The known-language menu's choices, fixed while it is open.
    known_languages_menu: Option<KnownLanguageMenu>,
    track_search: TextEdit,
    server: ServerSettings,
    lapse: Lapse,
    plugins: Plugins,
    libraries: Libraries,
    /// The section the menu marks.
    section: Pane,
    /// A section to scroll to once the next layout is drawn: (pane, ready to scroll).
    pending_scroll: Option<(Pane, bool)>,
    /// When the scroll a menu entry started is over: its section is marked already, and the last
    /// ones can't reach the page's top.
    settles: f64,
    /// Where the headings are in the window.
    headings: Headings,
    /// The device's config couldn't be written: a toast on the next frame.
    unsaved: bool,
    /// A save failed and no save has worked since, so the next failure stays quiet.
    save_failed: bool,
    /// How many walkable rows the last frame drew in each visible section.
    places: RefCell<Vec<(Pane, usize)>>,
}

/// Where each section's heading was last drawn, to mark in the menu the one being read.
#[derive(Clone)]
struct Headings {
    tops: Rc<RefCell<HashMap<Pane, f32>>>,
    moved: Rc<Cell<bool>>,
    wake: Waker,
}

impl Headings {
    fn new(wake: Waker) -> Self {
        Self {
            tops: Rc::default(),
            moved: Rc::default(),
            wake,
        }
    }

    fn put(&self, pane: Pane, top: f32) {
        self.tops.borrow_mut().insert(pane, top);
        if !self.moved.replace(true) {
            (self.wake)();
        }
    }

    /// The section whose rows are at the page's top, once the headings moved.
    fn reading(&self) -> Option<Pane> {
        if !self.moved.replace(false) {
            return None;
        }
        let tops = self.tops.borrow();
        Pane::shown()
            .take_while(|pane| tops.get(pane).is_none_or(|top| *top <= HEADING_TOP + 40.))
            .last()
    }
}

/// Writes a change through the config file: loaded fresh, changed, saved, and kept for the
/// controls. Returns whether the write succeeded.
fn save(page: &mut SettingsPage, change: impl FnOnce(&mut Config)) -> bool {
    match Config::update(change) {
        Ok(config) => {
            page.config = config;
            page.save_failed = false;
            true
        }
        Err(err) => {
            tracing::warn!("failed to save config: {err:#}");
            page.unsaved |= !page.save_failed;
            page.save_failed = true;
            false
        }
    }
}

pub(super) fn with_page<R>(state: &mut State, act: impl FnOnce(&mut SettingsPage, &mut Services) -> R) -> Option<R> {
    let (page, _, services) = state.page_mut::<SettingsPage>()?;
    Some(act(page, services))
}

pub(super) fn with_page_requests<R>(
    state: &mut State,
    act: impl FnOnce(&mut SettingsPage, &Requests, &mut Services) -> R,
) -> Option<R> {
    let (page, requests, services) = state.page_mut::<SettingsPage>()?;
    Some(act(page, requests, services))
}

/// Moves the row cursor up or down from a combobox, whose Up and Down Rune uses to press the
/// control. Returns whether the key was handled.
pub(super) fn walk(state: &mut State, from: tabbyfin_core::browse::Position, down: bool, tx: &mut Tx) -> bool {
    let target = {
        let Some(page) = state.page::<SettingsPage>() else {
            return false;
        };
        let places = page.places.borrow();
        let count = places.get(from.section).map_or(0, |(_, count)| *count);
        if down {
            if from.index + 1 < count {
                Some(tabbyfin_core::browse::Position {
                    section: from.section,
                    index: from.index + 1,
                })
            } else {
                places
                    .iter()
                    .enumerate()
                    .skip(from.section + 1)
                    .find(|(_, (_, count))| *count > 0)
                    .map(|(section, _)| tabbyfin_core::browse::Position { section, index: 0 })
            }
        } else if from.index > 0 {
            Some(tabbyfin_core::browse::Position {
                section: from.section,
                index: from.index - 1,
            })
        } else {
            places
                .iter()
                .enumerate()
                .take(from.section)
                .rev()
                .find(|(_, (_, count))| *count > 0)
                .map(|(section, (_, count))| tabbyfin_core::browse::Position {
                    section,
                    index: count - 1,
                })
        }
    };
    if let Some(at) = target {
        tx.scroll_into_view(place_key(at));
        tx.focus_when_shown(place_key(at), true);
    }
    true
}

/// Leaves the search and scrolls to `pane`, as a menu entry or a note's link does.
fn jump_to(state: &mut State, pane: Pane) {
    if let Some((page, _, _)) = state.page_mut::<SettingsPage>() {
        page.search.text.clear();
        page.section = pane;
        page.pending_scroll = Some((pane, false));
    }
}

impl SettingsPage {
    pub fn new(requests: &Requests) -> Self {
        Self {
            config: Config::load(),
            search: TextEdit::default(),
            job: None,
            devices: Devices::start(requests),
            known_languages_menu: None,
            track_search: TextEdit::default(),
            server: ServerSettings::default(),
            lapse: Lapse::start(requests),
            plugins: Plugins::start(requests),
            libraries: Libraries::start(requests),
            section: Pane::Appearance,
            pending_scroll: None,
            settles: 0.,
            headings: Headings::new(requests.wake.clone()),
            unsaved: false,
            save_failed: false,
            places: RefCell::default(),
        }
    }

    fn save(&mut self, change: impl FnOnce(&mut Config)) -> bool {
        save(self, change)
    }

    fn menu_entry(&self, look: Look, pane: Pane, selected: bool, matches: Option<usize>) -> El {
        let title = pane.title();
        let found = matches.is_none_or(|count| count > 0);
        let ink = if found { look.ink } else { look.ink_muted };
        let icon_ink = if selected { look.brand } else { look.ink_muted };
        let mut entry = row()
            .key(format!("settings-section-{}", pane.slug()))
            .w_full()
            .min_h(42.)
            .px(10.)
            .gap(10.)
            .items_center()
            .radius(theme::RADIUS)
            .hover_fill(look.inset_hover)
            .role("button")
            .label(title.clone())
            .focusable(true)
            .press_on_return()
            .focus_ring(2., -2., look.brand)
            .cursor(Cursor::Pointer)
            .on_press(move |state: &mut State, _: &mut Tx| jump_to(state, pane));
        if selected {
            entry = entry
                .fill(look.inset_hover)
                .child(el().size(3., 20.).radius(1.5).fill(look.brand));
        }
        entry = entry
            .child(icon(pane.icon(), 18.).color(icon_ink))
            .child(phrase(look, theme::SM, ink, title).truncate().grow(1.).shrink());
        if let Some(count) = matches.filter(|&count| count > 0) {
            entry = entry.child(phrase(look, theme::XS, look.ink_muted, count.to_string()).nowrap());
        }
        entry
    }

    fn menu(&self, look: Look, search: &Search, rows: Option<&[Row]>) -> El {
        let searching = search.active();
        let mut menu = col().w_full().gap(2.);
        for (index, store) in Store::ALL.into_iter().enumerate() {
            if index > 0 {
                menu = menu.child(el().h(10.));
            }
            menu = menu.child(phrase(look, theme::XS, look.ink_muted, store.title().to_uppercase()).px(10.));
            for pane in Pane::shown().filter(|pane| pane.store() == store) {
                let count = rows.map(|rows| search.matches(pane, rows));
                let selected = !searching && self.section == pane;
                menu = menu.child(self.menu_entry(look, pane, selected, count));
            }
        }
        menu
    }

    fn heading(&self, look: Look, pane: Pane, explain: bool, services: &Services) -> El {
        let store = pane.store();
        let mut words = col().grow(1.).shrink().gap(2.);
        let mut title_line = row().items_center().gap(10.).child(
            phrase(look, theme::XXL, look.ink, pane.title())
                .role("heading")
                .key(format!("settings-heading-title-{}", pane.slug())),
        );
        title_line = title_line.child(tag(look, Some(store.icon()), store.title()));
        words = words.child(title_line);
        if explain && let Some(line) = store.kept_line() {
            words = words.child(phrase(look, theme::SM, look.ink_muted, line));
        }
        if store == Store::Server {
            let saving = services.config_saves.busy();
            if saving {
                words = words.child(phrase(look, theme::SM, look.ink_muted, tr!("settings-saving")));
            } else if self.server.saved {
                words = words.child(
                    row()
                        .items_center()
                        .gap(4.)
                        .child(icon(&icons::CLOUD_DONE, 16.).color(look.ink_muted))
                        .child(phrase(look, theme::SM, look.ink_muted, tr!("settings-saved-to-server"))),
                );
            }
        }
        row()
            .key(rows::heading_key(pane))
            .on_layout_any({
                let headings = self.headings.clone();
                move |[_, top, _, _], _| headings.put(pane, top)
            })
            .w_full()
            .items_start()
            .gap(12.)
            .child(
                el().size(40., 40.)
                    .shrink_by(0.)
                    .center()
                    .radius(20.)
                    .fill(look.inset_hover)
                    .child(icon(pane.icon(), 20.).color(look.brand)),
            )
            .child(words)
    }

    fn search_field(&self, look: Look, title: &str) -> El {
        let hint = tr!("shell-search-page", page = title.to_lowercase());
        let edit = input(look, "settings-search", &self.search, hint)
            .on_edit(|state: &mut State| match state.page_mut::<SettingsPage>() {
                Some((page, _, _)) => &mut page.search,
                None => unreachable!("the settings page is open while its search field is drawn"),
            })
            .on_input_key(|state: &mut State, event: &KeyEvent, tx: &mut Tx| {
                let plain = !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo);
                if plain && event.key == Key::Escape {
                    if let Some((page, _, _)) = state.page_mut::<SettingsPage>() {
                        page.search = TextEdit::default();
                    }
                    tx.blur();
                    return true;
                }
                false
            });
        search_box(
            look,
            "settings-search",
            edit,
            !self.search.text.is_empty(),
            |state: &mut State, tx: &mut Tx| {
                if let Some((page, _, _)) = state.page_mut::<SettingsPage>() {
                    page.search = TextEdit::default();
                }
                tx.focus("settings-search", true);
            },
        )
    }
}

impl Page for SettingsPage {
    fn loading(&self) -> bool {
        self.server.loading() || self.loading_integrations() || self.libraries.loading()
    }

    fn reload(&mut self, requests: &Requests) {
        self.server.retry();
        self.lapse = Lapse::start(requests);
        self.plugins = Plugins::start(requests);
        self.libraries = Libraries::start(requests);
        self.devices = Devices::start(requests);
        self.job = None;
    }

    fn poll(&mut self, work: &mut Work) -> bool {
        let mut changed = false;
        changed |= self.devices.poll();
        changed |= self.server.poll(work);
        changed |= self.poll_integrations(work);
        changed |= self.libraries.poll();
        changed |= self.poll_job(work);
        if std::mem::take(&mut self.unsaved) {
            work.services.toast(Toast::error(tr!("settings-config-save-failed")));
            changed = true;
        }
        if let Some((pane, ready)) = self.pending_scroll.take() {
            if ready {
                work.tx.scroll_key_to(rows::heading_key(pane), HEADING_TOP);
                self.settles = work.clock + 1.;
            } else {
                self.pending_scroll = Some((pane, true));
            }
            changed = true;
        }
        if let Some(pane) = self.headings.reading()
            && work.clock >= self.settles
            && pane != self.section
        {
            self.section = pane;
            changed = true;
        }
        changed
    }

    fn sections(&self) -> Vec<Section> {
        self.places
            .borrow()
            .iter()
            .map(|(_, count)| Section::grid(*count, 1))
            .collect()
    }

    fn on_key(&mut self, event: &KeyEvent, work: &mut Work) -> bool {
        let plain = !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo);
        if (event.mods.cmd || event.mods.ctrl) && event.key == Key::Command('f') {
            work.tx.focus("settings-search", true);
            return true;
        }
        if plain && event.key == Key::Escape {
            let focused = work.tx.focused() == Some("settings-search") || work.tx.text_focused();
            if focused {
                self.search = TextEdit::default();
                work.tx.blur();
                return true;
            }
        }
        false
    }

    fn view(&self, state: &State, scene: Scene) -> El {
        let look = scene.look;
        let title = tr!("settings-title");
        let search = Search::new(&self.search.text);
        let filter_rows = search.active().then(all_rows);
        let visible: Vec<Pane> = Pane::shown()
            .filter(|&pane| filter_rows.as_ref().is_none_or(|rows| search.matches(pane, rows) > 0))
            .collect();
        let no_sections = visible.is_empty();

        let block_w = BLOCK_W.min((scene.width - 48.).max(320.));
        let field = self.search_field(look, &title);
        let heading = phrase(look, 38., look.ink, title)
            .key("settings-title")
            .role("heading")
            .pt(4.);

        let mut counts = Vec::with_capacity(visible.len());
        let mut sections = col().w_full().gap(36.);
        let mut last_store = None;
        for (section, pane) in visible.into_iter().enumerate() {
            let first_of_store = last_store != Some(pane.store());
            last_store = Some(pane.store());
            let mut index = 0usize;
            let children = match pane {
                Pane::Appearance => self.appearance_rows(look, &search, section, &mut index),
                Pane::Home => self.home_rows(look, &search, section, &mut index),
                Pane::Playback => self.playback_rows(look, &search, section, &mut index),
                Pane::TrackLanguages => self.track_languages_rows(look, &search, section, &mut index),
                Pane::Audio => self.audio_rows(look, &search, section, &mut index),
                Pane::Subtitles => self.subtitles_rows(look, &search, section, &mut index),
                Pane::Downloads => Vec::new(),
                Pane::Storage => self.storage_rows(look, &search, section, &mut index),
                Pane::About => self.about_rows(look, &search, section, &mut index),
                Pane::SubtitleSync => self.subtitle_sync_rows(look, &search, section, &mut index),
                Pane::IntroSkipper => self.intro_skipper_rows(look, &search, section, &mut index),
                Pane::Account => self.account_rows(state, look, &search, section, &mut index),
                Pane::Languages => self.languages_rows(look, &search, section, &mut index),
            };
            counts.push((pane, index));
            sections = sections.child(
                col()
                    .key(format!("settings-pane-{}", pane.slug()))
                    .w_full()
                    .gap(14.)
                    .child(self.heading(look, pane, first_of_store, scene.services))
                    .child(rows::rows(children)),
            );
        }
        *self.places.borrow_mut() = counts;

        let content = if search.active() && no_sections {
            col().w_full().child(
                phrase(
                    look,
                    theme::SM,
                    look.ink_muted,
                    tr!("settings-no-match", query = self.search.text.trim()),
                )
                .key("settings-no-match"),
            )
        } else {
            sections
        };

        let menu = self.menu(look, &search, filter_rows.as_deref());
        let body = row()
            .w(block_w)
            .shrink_by(0.)
            .gap(28.)
            .items_start()
            .child(
                col()
                    .key("settings-menu")
                    .w(MENU_W)
                    .shrink_by(0.)
                    .gap(24.)
                    .sticky_top(MENU_TOP)
                    .child(field)
                    .child(menu),
            )
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .max_w(COLUMN_MAX_W)
                    .gap(24.)
                    .child(heading)
                    .child(content),
            );
        row().w_full().justify_center().pt(MENU_TOP).pb(32.).px(24.).child(body)
    }
}

#[cfg(test)]
mod tests;
