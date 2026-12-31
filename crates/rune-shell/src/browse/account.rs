//! The account button at the end of the bar and its menu: the signed-in account, the other
//! saved accounts, adding one, downloads, settings, authorising a device with Quick Connect, a
//! newer release, and signing out behind a confirmation.

use rune::{Cursor, El, Icon, Key, KeyEvent, ScrollSpec, Tx, col, el, icon, row};
use tabbyfin_core::config::SavedServer;
use tabbyfin_engine::services::AppEvent;
use tabbyfin_i18n::tr;

use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Confirm, account_row, avatar, icons, phrase};

/// The button, which opens the menu.
pub fn button(_: &State, scene: Scene) -> El {
    let look = scene.look;
    let session = &scene.services.session;
    let saved = session.saved_server();
    let account = match &saved.server_name {
        Some(server) => tr!(
            "shell-account-on",
            name = saved.username.as_str(),
            server = server.as_str()
        ),
        None => saved.username.clone(),
    };
    el().key("account")
        .size(42., 42.)
        .shrink_by(0.)
        .center()
        .radius(21.)
        .role("button")
        .label(account.clone())
        .help(account)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 2., look.brand)
        .cursor(Cursor::Pointer)
        .press_scale(crate::ui::motion::PRESS)
        .on_press(|state: &mut State, _: &mut Tx| state.toggle_panel("account", menu))
        .child(avatar(look, &saved.username, 42.))
}

/// The panel under the account button.
fn menu(state: &State, scene: Scene) -> El {
    let look = scene.look;
    let saved = scene.services.session.saved_server();
    let current = saved.credential_account();
    let server = saved.server_name.clone().unwrap_or_else(|| saved.url.clone());
    let mut panel = col()
        .key("account-menu")
        .w(300.)
        .max_h((scene.height - 160.).max(200.))
        .gap(2.)
        .scroll(ScrollSpec::default())
        .role("menu")
        .focus_group()
        .focus_group_wrap(true)
        .on_key(|state: &mut State, event: &KeyEvent, _: &mut Tx| {
            if event.key == Key::Backspace || (event.mods.alt && event.key == Key::Left) {
                state.close_popup();
                true
            } else {
                false
            }
        })
        .child(header(look, &saved))
        .child(separator(look, "accounts-separator"));

    let accounts = state.accounts().to_vec();
    let mut other = false;
    for (index, account) in accounts.into_iter().enumerate() {
        if account.credential_account() == current {
            continue;
        }
        other = true;
        let line = account.server_name.clone().unwrap_or_else(|| account.url.clone());
        let label = tr!(
            "shell-account-on",
            name = account.username.as_str(),
            server = line.as_str()
        );
        let chosen = account.clone();
        panel = panel.child(
            account_row(
                look,
                format!("account-switch-{index}"),
                &account.username,
                line,
                label,
                None,
            )
            .on_press(move |state: &mut State, _: &mut Tx| {
                state.close_popup();
                if let Some(browser) = state.browser_mut() {
                    browser.services.events.push(AppEvent::SwitchAccount(chosen.clone()));
                }
            }),
        );
    }
    if other {
        panel = panel.child(separator(look, "accounts-separator-end"));
    }

    panel = panel
        .child(action_row(
            look,
            "account-add",
            &icons::ADD,
            tr!("shell-add-account"),
            None,
            |state, _| {
                if let Some(browser) = state.browser_mut() {
                    browser.services.events.push(AppEvent::AddAccount);
                }
            },
        ))
        .child(separator(look, "actions-separator"))
        .child(action_row(
            look,
            "account-downloads",
            &icons::DOWNLOAD,
            tr!("shell-downloads"),
            None,
            |state, tx| {
                if let Some(browser) = state.browser_mut() {
                    browser.open_downloads(tx);
                }
            },
        ))
        .child(action_row(
            look,
            "account-settings",
            &icons::SETTINGS,
            tr!("shell-settings"),
            None,
            |state, tx| {
                if let Some(browser) = state.browser_mut() {
                    browser.open_settings(tx);
                }
            },
        ));
    if state.quick_connect_enabled() && scene.services.online {
        panel = panel.child(action_row(
            look,
            "account-authorise",
            &icons::PHONELINK,
            tr!("shell-authorise-device"),
            None,
            |state, _| state.open_authorise_device(),
        ));
    }
    if let Some((title, detail, url)) = state.update_notice() {
        panel = panel.child(action_row(
            look,
            "account-update",
            &icons::OPEN_IN_NEW,
            title,
            Some(detail),
            move |_, tx| {
                if let Err(err) = tx.open_url(&url) {
                    tracing::warn!("couldn't open the update's release page: {err:?}");
                }
            },
        ));
    }
    panel = panel.child(separator(look, "sign-out-separator")).child(action_row(
        look,
        "account-sign-out",
        &icons::LOGOUT,
        tr!("shell-sign-out"),
        None,
        move |state, _| {
            let line = tr!(
                "settings-signed-in-as",
                user = saved.username.as_str(),
                server = server.as_str()
            );
            state.open_dialog(Confirm::new(
                tr!("shell-sign-out"),
                line,
                tr!("shell-sign-out"),
                |state, _| {
                    if let Some(browser) = state.browser_mut() {
                        browser.services.events.push(AppEvent::SignOut);
                    }
                },
            ));
        },
    ));
    panel
}

fn header(look: Look, saved: &SavedServer) -> El {
    let handle = saved.server_name.clone().unwrap_or_else(|| saved.username.clone());
    row()
        .key("account-menu-header")
        .w_full()
        .min_h(44.)
        .gap(12.)
        .items_center()
        .child(avatar(look, &saved.username, 36.))
        .child(
            col()
                .grow(1.)
                .shrink()
                .gap(2.)
                .child(phrase(look, theme::BASE, look.ink, saved.username.clone()).truncate())
                .child(phrase(look, theme::XS, look.ink_muted, handle).truncate()),
        )
}

fn separator(look: Look, key: &str) -> El {
    el().key(key)
        .w_full()
        .h(1.)
        .shrink_by(0.)
        .my(4.)
        .fill(look.surface_border)
}

fn action_row(
    look: Look,
    key: &str,
    glyph: &'static Icon,
    label: String,
    detail: Option<String>,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let mut line = row()
        .key(key)
        .w_full()
        .min_h(40.)
        .shrink_by(0.)
        .px(10.)
        .py(4.)
        .gap(10.)
        .items_center()
        .radius(10.)
        .role("menuitem")
        .label(label.clone())
        .focusable(true)
        .press_on_return()
        .focus_highlight(look.inset_hover)
        .cursor(Cursor::Pointer)
        .child(icon(glyph, 20.).color(look.ink_muted))
        .child(phrase(look, theme::SM, look.ink, label).grow(1.).shrink().truncate());
    if let Some(detail) = detail {
        line = line.child(phrase(look, theme::XS, look.ink_muted, detail).nowrap());
    }
    line.on_press(move |state: &mut State, tx: &mut Tx| {
        state.close_popup();
        act(state, tx);
    })
}
