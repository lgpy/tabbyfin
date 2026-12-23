//! The account button at the end of the bar and its menu: accounts, Downloads, Settings, signing
//! out.

use rune::El;
use tabbyfin_i18n::tr;

use crate::scene::Scene;
use crate::screens::State;
use crate::ui::avatar;

/// The button, which opens the menu.
pub fn button(_: &State, scene: Scene) -> El {
    let saved = scene.services.session.saved_server();
    let (name, server) = (saved.username.clone(), saved.server_name.unwrap_or(saved.url));
    let account = tr!("shell-account-on", name = name, server = server);
    avatar(scene.look, &saved.username, 40.)
        .key("account")
        .role("img")
        .label(account.clone())
        .help(account)
}
