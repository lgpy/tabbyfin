//! The queue panel for the solo player: repeat, shuffle, what's queued after the playing item,
//! and the Q key that opens it. Rows play on click, their handles move and remove them, and the
//! panel reads Delete, Alt+Up, Alt+Down and Q itself.

use jellyfin::RepeatMode;
use rune::{Cursor, El, Key, KeyEvent, ScrollSpec, Tx, col, el, row};
use tabbyfin_engine::playback::title;
use tabbyfin_i18n::tr;

use super::save_queue::open_save_queue;
use super::{PlayerPage, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{Button, Round, handles, icons, number_slot, phrase};

/// The key the queue panel hangs from.
pub(super) const QUEUE_KEY: &str = "queue";
const QUEUE_W: f32 = 340.;
const QUEUE_MAX_H: f32 = 420.;

/// Opens or closes the queue panel from its button.
pub(super) fn toggle_queue(state: &mut State, tx: &mut Tx) {
    if state.popup_open(QUEUE_KEY) {
        state.close_popup();
        return;
    }
    let allowed = state
        .browser()
        .is_some_and(|browser| !browser.services.in_group() && browser.services.playback.queued().len() > 0);
    if !allowed {
        return;
    }
    if let Some((page, _, _)) = state.page_mut::<PlayerPage>() {
        page.show_controls(tx);
    }
    state.toggle_panel_above(QUEUE_KEY, queue_panel);
}

impl PlayerPage {
    /// The Q key while a session plays: opens the queue panel on the first queued entry.
    pub(super) fn queue_key(&mut self, work: &mut Work) -> bool {
        if work.services.in_group() {
            return false;
        }
        if work.services.playback.queued().len() == 0 {
            return true;
        }
        // A shortcut's panel is there at once.
        work.tx.instant();
        if let Some(layers) = work.layers.as_mut() {
            layers.toggle_panel_above(QUEUE_KEY, queue_panel);
        }
        work.tx.focus_when_shown("queue-item-0", true);
        self.show_controls(work.tx);
        true
    }
}

/// The panel, rebuilt each frame from the queue as it is now.
pub(super) fn queue_panel(_state: &State, scene: Scene) -> El {
    let look = scene.look;
    let services = scene.services;
    let playing = services.playback.now_playing().map(|state| title(&state.item));
    let queued: Vec<String> = services.playback.queued().map(title).collect();
    let (repeat, shuffled) = services.playback.modes();
    let (repeat_icon, repeat_tip, repeat_on) = match repeat {
        RepeatMode::RepeatNone => (&icons::REPEAT, tr!("shell-queue-repeat-off"), false),
        RepeatMode::RepeatAll => (&icons::REPEAT, tr!("shell-queue-repeat-all"), true),
        RepeatMode::RepeatOne => (&icons::REPEAT_ONE, tr!("shell-queue-repeat-one"), true),
    };
    let shuffle_tip = if shuffled {
        tr!("shell-queue-shuffle-on")
    } else {
        tr!("shell-queue-shuffle-off")
    };
    let heading = row()
        .w_full()
        .h(30.)
        .items_center()
        .gap(4.)
        .child(phrase(look, theme::SM, look.ink_muted, tr!("shell-queue")))
        .child(el().grow(1.))
        .child(
            Round::new("queue-repeat", repeat_icon, repeat_tip)
                .size(30., 18.)
                .on(repeat_on)
                .build(look)
                .on_press(super::with(|_, services, _| services.cycle_repeat())),
        )
        .child(
            Round::new("queue-shuffle", &icons::SHUFFLE, shuffle_tip)
                .size(30., 18.)
                .on(shuffled)
                .build(look)
                .on_press(super::with(|_, services, _| services.toggle_shuffle())),
        );
    let mut list = col().w_full().gap(2.).max_h(QUEUE_MAX_H).scroll(ScrollSpec::default());
    if let Some(playing) = playing {
        list = list.child(
            row()
                .key("queue-playing")
                .w_full()
                .min_h(36.)
                .px(8.)
                .gap(8.)
                .items_center()
                .role("listitem")
                .label(tr!("shell-queue-playing", name = playing.clone()))
                .child(number_slot(look, 0, true))
                .child(phrase(look, theme::SM, look.ink, playing).truncate().grow(1.)),
        );
    }
    for (at, name) in queued.iter().enumerate() {
        let key = format!("queue-item-{at}");
        let main = row()
            .key(key.clone())
            .grow(1.)
            .min_w(0.)
            .min_h(36.)
            .px(8.)
            .gap(8.)
            .items_center()
            .radius(9.)
            .hover_fill(look.inset_hover)
            .role("button")
            .label(name.clone())
            .focusable(true)
            .press_on_return()
            .focus_highlight(look.inset_hover)
            .focus_ring(2., -2., look.brand)
            .cursor(Cursor::Pointer)
            .on_press(move |state: &mut State, tx: &mut Tx| {
                state.close_popup();
                if let Some((page, _, services)) = state.page_mut::<PlayerPage>() {
                    services.queue_jump(at);
                    page.show_controls(tx);
                }
            })
            .child(number_slot(look, at + 1, false))
            .child(phrase(look, theme::SM, look.ink, name.clone()).truncate().grow(1.));
        let moves = handles(
            look,
            &key,
            at > 0,
            at + 1 < queued.len(),
            tr!("shell-queue-remove"),
            move |state, by, tx| {
                if let Some((page, _, services)) = state.page_mut::<PlayerPage>() {
                    if by == 0 {
                        services.queue_remove(at);
                    } else if let Some(to) = services.queue_move(at, by as isize) {
                        tx.focus(format!("queue-item-{to}"), true);
                    }
                    page.show_controls(tx);
                }
            },
        );
        list = list.child(
            row()
                .key(format!("queue-item-row-{at}"))
                .w_full()
                .gap(2.)
                .items_center()
                .child(main)
                .child(moves),
        );
    }
    if queued.is_empty() {
        list = list.child(phrase(look, theme::SM, look.ink_muted, tr!("player-queue-empty")));
    }
    let mut panel = col()
        .key("player-queue-panel")
        .w(QUEUE_W)
        .gap(8.)
        .focus_group()
        .focus_group_wrap(true)
        .child(heading)
        .child(list);
    if !queued.is_empty() {
        panel = panel.child(
            Button::quiet("queue-save", tr!("player-queue-save"))
                .wide()
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| open_save_queue(state)),
        );
    }
    panel.on_key(|state: &mut State, event: &KeyEvent, tx: &mut Tx| {
        let mods = event.mods;
        let plain = !(mods.cmd || mods.ctrl || mods.alt || mods.logo);
        if plain
            && let Key::Text(typed) = &event.key
            && (typed == "q" || typed == "Q")
        {
            state.close_popup();
            return true;
        }
        let Some(at) = focused_queue_item(tx.focused().unwrap_or_default()) else {
            return false;
        };
        if plain && event.key == Key::Delete {
            if let Some((page, _, services)) = state.page_mut::<PlayerPage>() {
                services.queue_remove(at);
                let remaining = services.playback.queued().len();
                if remaining > 0 {
                    tx.focus(format!("queue-item-{}", at.min(remaining - 1)), true);
                } else {
                    tx.focus("queue-repeat", true);
                }
                page.show_controls(tx);
            }
            return true;
        }
        if mods.alt && !mods.cmd && !mods.ctrl && !mods.logo && matches!(event.key, Key::Up | Key::Down) {
            let by = if event.key == Key::Up { -1 } else { 1 };
            if let Some((page, _, services)) = state.page_mut::<PlayerPage>() {
                if let Some(to) = services.queue_move(at, by) {
                    tx.focus(format!("queue-item-{to}"), true);
                }
                page.show_controls(tx);
            }
            return true;
        }
        false
    })
}

/// The queued entry whose row has the keyboard.
fn focused_queue_item(key: &str) -> Option<usize> {
    let start = key.rfind("queue-item-")? + "queue-item-".len();
    let digits: String = key[start..].chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}
