//! The chapters panel: each chapter's picture, name and start, the current one marked.

use jellyfin::ImageRequest;
use jellyfin::models::ImageType;
use rune::{Cursor, El, ScrollSpec, Tx, col, row};
use tabbyfin_core::markers;
use tabbyfin_engine::playback::UiCommand;
use tabbyfin_i18n::item_text::timestamp;
use tabbyfin_i18n::tr;

use super::PlayerPage;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{phrase, picture};

/// The key the chapters panel hangs from.
pub(super) const CHAPTERS_KEY: &str = "chapters";
const CHAPTERS_W: f32 = 340.;
const CHAPTERS_MAX_H: f32 = 420.;
const THUMB_W: f32 = 128.;
const THUMB_H: f32 = 72.;

/// The panel, rebuilt each frame from what plays now.
pub(super) fn chapters_panel(_state: &State, scene: Scene) -> El {
    let look = scene.look;
    let Some(playing) = scene.services.playback.now_playing() else {
        return col().key("player-chapters-panel").w(CHAPTERS_W);
    };
    let current = markers::current_chapter(&playing.chapters, playing.position).map(|chapter| chapter.index);
    let rows = playing.chapters.iter().map(|chapter| {
        let index = chapter.index;
        let number = index + 1;
        let name = chapter
            .name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| tr!("player-chapter-number", number = number));
        let start = chapter.start;
        let time = timestamp(start);
        let request = chapter.image_tag.as_ref().map(|tag| ImageRequest {
            index: Some(index as u32),
            ..ImageRequest::new(&playing.item.id, ImageType::Chapter, Some(tag.clone()))
                .fill_width((THUMB_W * 2.) as u32)
        });
        let active = current == Some(index);
        let ink = if active { look.brand } else { look.ink };
        let mut line = row()
            .key(format!("chapter-{index}"))
            .w_full()
            .min_h(THUMB_H + 16.)
            .shrink_by(0.)
            .px(8.)
            .py(8.)
            .gap(14.)
            .items_center()
            .radius(10.)
            .hover_fill(look.inset_hover)
            .role("menuitemradio")
            .label(format!("{name}, {time}"))
            .checked(active)
            .focusable(true)
            .press_on_return()
            .focus_ring(2., -2., look.brand)
            .cursor(Cursor::Pointer)
            .on_press(move |state: &mut State, tx: &mut Tx| {
                state.close_popup();
                if let Some((page, _, services)) = state.page_mut::<PlayerPage>() {
                    services.control(UiCommand::SeekTo(start));
                    page.show_controls(tx);
                }
            });
        if active {
            line = line.fill(look.brand.alpha(0.16));
        }
        line.child(picture(scene, request.as_ref(), THUMB_W, THUMB_H, 6.))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(2.)
                    .child(phrase(look, theme::BASE, ink, name).truncate())
                    .child(phrase(look, theme::SM, look.ink_muted, time).nowrap()),
            )
    });
    let rows: Vec<El> = rows.collect();
    if rows.is_empty() {
        return col().key("player-chapters-panel").w(CHAPTERS_W);
    }
    col()
        .key("player-chapters-panel")
        .w(CHAPTERS_W)
        .max_h(CHAPTERS_MAX_H)
        .gap(2.)
        .scroll(ScrollSpec::default())
        .focus_group()
        .children(rows)
}
