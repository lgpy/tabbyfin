//! An item's context menu: play or resume it, play a series or season from its next episode,
//! mark it watched or favorite, add it to a playlist, download it. The rules (what's offered for
//! which kind, what's checked) are [`crate::item_menu`]'s.
//!
//! The menu returns what was chosen instead of carrying it out: `Services::carry_out` does that
//! (`tabbyfin_engine::item_actions`), and hands back *Add to playlist…* for the page to open its
//! own dialog.
//!
//! It's a [`PopupMenu`] opened by a right-click, so once open the keyboard walks it like any other
//! menu. One menu is shared by every card (only one can be open), so the card that opened it is
//! remembered and only that one draws it.

use egui::{Id, Response};
use egui_material_icons::icons::{
    ICON_ADD_TO_QUEUE, ICON_CHECK, ICON_CHECK_CIRCLE, ICON_CLOSE, ICON_DELETE, ICON_DOWNLOAD, ICON_FAVORITE,
    ICON_PLAY_ARROW, ICON_PLAYLIST_ADD, ICON_PLAYLIST_PLAY, ICON_QUEUE_PLAY_NEXT, ICON_REFRESH, ICON_REPLAY,
};

use jellyfin::models::{BaseItemDto, BaseItemKind};

use crate::downloads::{Downloads, Offer};
use crate::i18n::tr;
use crate::item_menu::{
    Mark, can_add_to_playlist, can_mark, can_queue, is_favorite, is_playable, is_played, resume_point,
};
use crate::theme;
use crate::widgets::popup::{Entry, PopupMenu};
use crate::widgets::text::timestamp;

pub use tabbyfin_engine::item_actions::MenuAction;

/// The menu worn by `response`: right-click it to open it. `downloads` says which download
/// entry it has. Kinds with none of the entries (libraries, people) get no menu.
pub fn item_menu(response: &Response, item: &BaseItemDto, downloads: &Downloads) -> Option<MenuAction> {
    item_menu_in(response, item, downloads, false)
}

/// [`item_menu`] for a row of a list (a season's episodes, a playlist's entries): `in_list` adds
/// *Play from here*.
pub fn item_menu_in(
    response: &Response,
    item: &BaseItemDto,
    downloads: &Downloads,
    in_list: bool,
) -> Option<MenuAction> {
    let queue = queueing(&response.ctx) && can_queue(item);
    if !can_mark(item) && !queue {
        return None;
    }
    menu(response, item, downloads, queue, in_list && is_playable(item))
}

/// Whether the menus offer *Play next* and *Add to queue*: something is playing or queued.
/// [`Services::tick`] keeps it current, since the cards that draw the menus only have their
/// `Response`.
pub fn set_queueing(ctx: &egui::Context, queueing: bool) {
    ctx.data_mut(|data| data.insert_temp(Id::unique("item_menu_queueing"), queueing));
}

fn queueing(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(Id::unique("item_menu_queueing")))
        .unwrap_or(false)
}

fn menu(
    response: &Response,
    item: &BaseItemDto,
    downloads: &Downloads,
    queue: bool,
    from_here: bool,
) -> Option<MenuAction> {
    let ctx = &response.ctx;
    let id = Id::unique("item_context_menu");
    let owner = id.with("owner");
    // A right click, or a long press with touch.
    let opening = response.secondary_clicked() || response.long_touched();
    if opening {
        ctx.data_mut(|data| data.insert_temp(owner, response.id));
    } else if ctx.data(|data| data.get_temp::<Id>(owner)) != Some(response.id) {
        return None;
    }
    let tokens = theme::tokens(&ctx.global_style().visuals);
    let mut actions = Vec::new();
    let mut entries = Vec::new();
    if is_playable(item) {
        match resume_point(item) {
            Some(position) => {
                actions.push(MenuAction::Play { start: Some(position) });
                entries
                    .push(Entry::new(tr!("item-resume-from", time = timestamp(position.into()))).icon(ICON_PLAY_ARROW));
                actions.push(MenuAction::Play { start: None });
                entries.push(Entry::new(tr!("item-play-from-beginning")).icon(ICON_REPLAY));
            }
            None => {
                actions.push(MenuAction::Play { start: None });
                entries.push(Entry::new(tr!("item-play")).icon(ICON_PLAY_ARROW));
            }
        }
    } else if matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season) {
        // Which episode, and whether it resumes, takes a request; the item page's button shows
        // it, and this asks the page to play it.
        actions.push(MenuAction::UpNext);
        entries.push(Entry::new(tr!("item-play")).icon(ICON_PLAY_ARROW));
    }
    if from_here {
        actions.push(MenuAction::PlayFromHere);
        entries.push(Entry::new(tr!("item-play-from-here")).icon(ICON_PLAYLIST_PLAY));
    }
    if queue {
        actions.push(MenuAction::PlayNext);
        entries.push(Entry::new(tr!("item-play-next")).icon(ICON_QUEUE_PLAY_NEXT));
        actions.push(MenuAction::AddToQueue);
        entries.push(Entry::new(tr!("item-add-to-queue")).icon(ICON_ADD_TO_QUEUE));
    }
    if resume_point(item).is_some() {
        actions.push(MenuAction::RemoveFromContinue);
        entries.push(
            Entry::new(tr!("item-remove-from-continue"))
                .icon(ICON_CLOSE)
                .separated(),
        );
    }
    if !can_mark(item) {
        let chosen = PopupMenu::new(id)
            .title(&item.name)
            .opening_at_pointer(opening)
            .show(response, &entries)
            .chosen;
        return chosen.map(|index| actions[index]);
    }
    // Named and drawn like the item page's toggles: the icon shows whether it's on.
    let played = is_played(item);
    actions.push(MenuAction::Mark(Mark::Played(!played)));
    let watched = if played {
        Entry::new(tr!("item-watched"))
            .icon(ICON_CHECK_CIRCLE)
            .tint(tokens.success)
    } else {
        Entry::new(tr!("item-watched")).icon(ICON_CHECK.outlined())
    };
    entries.push(watched.toggled(played).separated());
    let favorite = is_favorite(item);
    actions.push(MenuAction::Mark(Mark::Favorite(!favorite)));
    let heart = if favorite {
        Entry::new(tr!("item-favorite")).icon(ICON_FAVORITE).tint(tokens.red)
    } else {
        Entry::new(tr!("item-favorite")).icon(ICON_FAVORITE.outlined())
    };
    entries.push(heart.toggled(favorite));
    if can_add_to_playlist(item) {
        actions.push(MenuAction::AddToPlaylist);
        entries.push(
            Entry::new(tr!("item-add-to-playlist"))
                .icon(ICON_PLAYLIST_ADD)
                .separated(),
        );
    }
    if let Some(offer) = downloads.offer(item) {
        let folder = matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season);
        let entry = match offer {
            Offer::Download if folder => Entry::new(tr!("item-download-all-episodes")).icon(ICON_DOWNLOAD),
            Offer::Download => Entry::new(tr!("item-download")).icon(ICON_DOWNLOAD),
            Offer::Cancel => Entry::new(tr!("item-cancel-download")).icon(ICON_CLOSE),
            Offer::Remove => Entry::new(tr!("item-remove-download")).icon(ICON_DELETE.outlined()),
            Offer::Retry => Entry::new(tr!("item-retry-download")).icon(ICON_REFRESH),
        };
        actions.push(MenuAction::Download(offer));
        // Its own group after Add to playlist, or after Favorite where there's none.
        entries.push(if can_add_to_playlist(item) {
            entry
        } else {
            entry.separated()
        });
    }
    let chosen = PopupMenu::new(id)
        .title(&item.name)
        .opening_at_pointer(opening)
        .show(response, &entries)
        .chosen;
    chosen.map(|index| actions[index])
}
