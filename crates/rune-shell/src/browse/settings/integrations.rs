//! Integrations: the optional LAPSE subtitle-sync and Intro Skipper plugins, their state and
//! the device preferences that go with them.

use jellyfin::models::InstalledPlugin;
use jellyfin::{Error, LapseAccess};
use rune::{El, Tx};
use tabbyfin_core::markers::{SkipAction, SkipActions};
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use super::model::*;
use super::rows;
use super::{Requests, SettingsPage, Work, with_page, with_page_requests};
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Button, Round, icons, phrase, place_key};

/// Where LAPSE's installation steps are.
const LAPSE_GUIDE: &str = "https://github.com/Schwponaco-org/lapse-jellyfin-plugin#install";
/// Where Intro Skipper's installation steps are.
const INTRO_SKIPPER_GUIDE: &str = "https://github.com/intro-skipper/intro-skipper#installation";
/// Intro Skipper's plugin id, which stays the same across releases.
const INTRO_SKIPPER_ID: &str = "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b";

/// The optional LAPSE plugin's state, asked of `/Lapse/Access`. A missing plugin is a 404;
/// the plugin answers 200 with `CanEditSubtitles` false when sync is off for the account.
pub(super) enum Lapse {
    Checking(Task<jellyfin::Result<LapseAccess>>),
    Available,
    NoAccess,
    /// The server has no LAPSE plugin: show the setup guide.
    Missing,
    Failed,
}

impl Lapse {
    pub(super) fn start(requests: &Requests) -> Self {
        let client = requests.client.clone();
        Lapse::Checking(requests.spawn(async move { client.lapse_access().await }))
    }

    fn text(&self) -> String {
        match self {
            Lapse::Checking(_) => tr!("settings-subtitle-sync-checking"),
            Lapse::Available => tr!("settings-subtitle-sync-available"),
            Lapse::NoAccess => tr!("settings-subtitle-sync-no-access"),
            Lapse::Missing => tr!("settings-subtitle-sync-missing"),
            Lapse::Failed => tr!("settings-subtitle-sync-failed"),
        }
    }

    fn checking(&self) -> bool {
        matches!(self, Lapse::Checking(_))
    }
}

/// The server's installed plugins, asked of `/Plugins`. An account without the administrator's
/// right gets a 403, which is a state of its own rather than a failure.
pub(super) enum Plugins {
    Loading(Task<jellyfin::Result<Vec<InstalledPlugin>>>),
    Ready(Vec<InstalledPlugin>),
    AdminRequired,
    Failed,
}

impl Plugins {
    pub(super) fn start(requests: &Requests) -> Self {
        let client = requests.client.clone();
        Plugins::Loading(requests.spawn(async move { client.installed_plugins().await }))
    }

    fn intro_skipper(&self) -> IntroSkipper {
        match self {
            Plugins::Loading(_) => IntroSkipper::Checking,
            Plugins::AdminRequired => IntroSkipper::AdminRequired,
            Plugins::Failed => IntroSkipper::Failed,
            Plugins::Ready(plugins) => {
                let mut installed = plugins.iter().filter(|plugin| is_intro_skipper(plugin)).peekable();
                if installed.peek().is_none() {
                    IntroSkipper::Missing
                } else if installed.any(plugin_is_active) {
                    IntroSkipper::Available
                } else {
                    IntroSkipper::NotActive
                }
            }
        }
    }

    fn checking(&self) -> bool {
        matches!(self, Plugins::Loading(_))
    }
}

/// Whether a plugin is Intro Skipper: by its id (the server answers GUIDs without dashes), or
/// by its name when it was installed by hand with another id.
fn is_intro_skipper(plugin: &InstalledPlugin) -> bool {
    let id = plugin.id.replace('-', "");
    let expected = INTRO_SKIPPER_ID.replace('-', "");
    id.eq_ignore_ascii_case(&expected) || plugin.name.eq_ignore_ascii_case("Intro Skipper")
}

/// Whether the server says the plugin runs. `Restart` waits for the next server start, which
/// still leaves its segments to be asked for.
fn plugin_is_active(plugin: &InstalledPlugin) -> bool {
    plugin.status.eq_ignore_ascii_case("Active") || plugin.status.eq_ignore_ascii_case("Restart")
}

/// What the Intro Skipper row says: the plugin is there and running, or why it isn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IntroSkipper {
    Checking,
    Available,
    Missing,
    NotActive,
    AdminRequired,
    Failed,
}

impl IntroSkipper {
    fn text(self) -> String {
        match self {
            IntroSkipper::Checking => tr!("settings-intro-skipper-checking"),
            IntroSkipper::Available => tr!("settings-intro-skipper-available"),
            IntroSkipper::Missing => tr!("settings-intro-skipper-missing"),
            IntroSkipper::NotActive => tr!("settings-intro-skipper-not-active"),
            IntroSkipper::AdminRequired => tr!("settings-intro-skipper-admin"),
            IntroSkipper::Failed => tr!("settings-intro-skipper-failed"),
        }
    }
}

impl SettingsPage {
    pub(super) fn start_integrations(&mut self, requests: &Requests) {
        self.lapse = Lapse::start(requests);
        self.plugins = Plugins::start(requests);
    }

    pub(super) fn loading_integrations(&self) -> bool {
        self.lapse.checking() || self.plugins.checking()
    }

    pub(super) fn poll_integrations(&mut self, work: &mut Work) -> bool {
        let mut changed = false;
        if let Lapse::Checking(task) = &mut self.lapse
            && let Some(result) = task.poll()
        {
            self.lapse = match result {
                Ok(access) if access.can_edit_subtitles => Lapse::Available,
                Ok(_) => Lapse::NoAccess,
                Err(Error::NotFound) => Lapse::Missing,
                Err(err) => {
                    tracing::warn!("couldn't check the LAPSE plugin: {err}");
                    let _ = work.failed(err);
                    Lapse::Failed
                }
            };
            changed = true;
        }
        if let Plugins::Loading(task) = &mut self.plugins
            && let Some(result) = task.poll()
        {
            self.plugins = match result {
                Ok(plugins) => Plugins::Ready(plugins),
                Err(Error::Forbidden) => Plugins::AdminRequired,
                Err(err) => {
                    tracing::warn!("couldn't list the server's plugins: {err}");
                    let _ = work.failed(err);
                    Plugins::Failed
                }
            };
            changed = true;
        }
        changed
    }

    fn check_lapse(&mut self, requests: &Requests) {
        if self.lapse.checking() {
            return;
        }
        self.lapse = Lapse::start(requests);
    }

    fn check_plugins(&mut self, requests: &Requests) {
        if self.plugins.checking() {
            return;
        }
        self.plugins = Plugins::start(requests);
    }

    pub(super) fn subtitle_sync_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();
        let status_row = subtitle_sync_row();
        if search.shows(&status_row) {
            let at = rows::place(section, index);
            let colour = match self.lapse {
                Lapse::Available => look.success,
                Lapse::Failed => look.danger,
                _ => look.ink_muted,
            };
            let status = self.lapse.text();
            let busy = self.lapse.checking();
            let label = tr!("settings-subtitle-sync-check-again");
            let button = Round::new(place_key(at), &icons::REFRESH, label.clone())
                .size(30., 18.)
                .tooltip(label)
                .disabled(busy)
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| {
                    with_page_requests(state, |page, requests, _| page.check_lapse(requests));
                });
            let control = rune::row()
                .items_center()
                .gap(8.)
                .child(
                    phrase(look, theme::SM, colour, status)
                        .key("subtitle-sync-status")
                        .nowrap(),
                )
                .child(button);
            out.push(rows::setting_el(look, &status_row, None, control));
        }

        if matches!(self.lapse, Lapse::Missing) {
            let guide = subtitle_sync_guide_row();
            if search.shows(&guide) {
                let at = rows::place(section, index);
                let link = Button::link(place_key(at), tr!("settings-subtitle-sync-guide-open"))
                    .build(look)
                    .on_press(|_: &mut State, tx: &mut Tx| open_link(tx, LAPSE_GUIDE));
                out.push(rows::setting_el(look, &guide, None, link));
            }
        }

        let auto_select = subtitle_sync_auto_select_row();
        if search.shows(&auto_select) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &auto_select,
                at,
                self.config.subtitle_sync_auto_select.unwrap_or(true),
                Some(true),
                |state, value| {
                    with_page(state, |page, _| {
                        page.save(|config| config.subtitle_sync_auto_select = value)
                    });
                },
            ));
        }

        let reset_delay = subtitle_sync_reset_delay_row();
        if search.shows(&reset_delay) {
            let at = rows::place(section, index);
            out.push(rows::toggle(
                look,
                &reset_delay,
                at,
                self.config.subtitle_sync_reset_delay.unwrap_or(true),
                Some(true),
                |state, value| {
                    with_page(state, |page, _| {
                        page.save(|config| config.subtitle_sync_reset_delay = value)
                    });
                },
            ));
        }
        out
    }

    pub(super) fn intro_skipper_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();
        let status_row = intro_skipper_row();
        if search.shows(&status_row) {
            let at = rows::place(section, index);
            let status = self.plugins.intro_skipper();
            let colour = match status {
                IntroSkipper::Available => look.success,
                IntroSkipper::Failed => look.danger,
                _ => look.ink_muted,
            };
            let busy = self.plugins.checking();
            let refresh = tr!("settings-intro-skipper-refresh");
            let open = tr!("settings-intro-skipper-open");
            let refresh_button = Round::new(place_key(at), &icons::REFRESH, refresh.clone())
                .size(30., 18.)
                .tooltip(refresh)
                .disabled(busy)
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| {
                    with_page_requests(state, |page, requests, _| page.check_plugins(requests));
                });
            let open_button = Round::new("intro-skipper-open", &icons::OPEN_IN_NEW, open.clone())
                .size(30., 18.)
                .tooltip(open)
                .build(look)
                .on_press(|state: &mut State, tx: &mut Tx| {
                    let url = state
                        .browser()
                        .map(|browser| browser.services.session.client.base_url().as_str().to_owned());
                    if let Some(url) = url {
                        open_link(tx, &url);
                    }
                });
            let control = rune::row()
                .items_center()
                .gap(6.)
                .child(
                    phrase(look, theme::SM, colour, status.text())
                        .key("intro-skipper-status")
                        .nowrap(),
                )
                .child(refresh_button)
                .child(open_button);
            out.push(rows::setting_el(look, &status_row, None, control));
        }

        if self.plugins.intro_skipper() == IntroSkipper::Missing {
            let guide = intro_skipper_guide_row();
            if search.shows(&guide) {
                let at = rows::place(section, index);
                let link = Button::link(place_key(at), tr!("settings-intro-skipper-guide-open"))
                    .build(look)
                    .on_press(|_: &mut State, tx: &mut Tx| open_link(tx, INTRO_SKIPPER_GUIDE));
                out.push(rows::setting_el(look, &guide, None, link));
            }
        }

        let actions = [
            (SkipAction::Ask, tr!("settings-skip-ask")),
            (SkipAction::Skip, tr!("settings-skip-skip")),
            (SkipAction::Off, tr!("settings-skip-off")),
        ]
        .to_vec();
        for kind in SKIP_KINDS {
            let setting = skip_row(kind);
            if !search.shows(&setting) {
                continue;
            }
            let at = rows::place(section, index);
            out.push(rows::picker(
                look,
                &setting,
                at,
                actions.clone(),
                self.config.skip_actions.get(kind),
                Some(SkipActions::default_for(kind)),
                move |state, value| {
                    with_page(state, |page, _| {
                        page.save(|config| config.skip_actions.set(kind, value));
                    });
                },
            ));
        }
        out
    }
}

fn open_link(tx: &mut Tx, url: &str) {
    if let Err(err) = tx.open_url(url) {
        tracing::warn!("couldn't open a link: {err:?}");
    }
}
