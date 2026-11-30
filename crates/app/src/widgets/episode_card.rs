//! An episode's card in a show's grid: its still 16:9, "n. Name" with the length at the right,
//! and two lines of its synopsis under them. The episode to play next carries a brand ring, a
//! brand play disc and how far through it is; a watched one the played badge.
//!
//! The card is a button (a click opens the episode's page) with the play disc a button of its
//! own on top of it (a click plays the episode), as Home's cards are. Its still and synopsis
//! wait behind spoiler protection where the setting hides them.

use egui::accesskit::Role;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, CornerRadius, Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use egui_material_icons::icons::ICON_PLAY_ARROW;
use jellyfin::models::BaseItemDto;

use crate::i18n::tr;
use crate::images::ImageCache;
use crate::item_menu::is_played;
use crate::theme::{self, text};
use crate::widgets::text::{is_placeholder_episode_name, landscape_image, runtime_text};
use crate::widgets::{badge, card, focus, image, round_button};

/// The room between two cards, and between two rows of them.
pub const GAP: f32 = 24.;
pub const ROW_GAP: f32 = 28.;
/// A card's width the grid aims for: five fit the content width of a 1920-point window, three
/// a 1000-point one, so cards stay about 280–380 wide.
const TARGET_W: f32 = 348.;
/// Between a still and its title, and between the title and the synopsis.
const TEXT_GAP: f32 = 8.;
const LINE_GAP: f32 = 2.;
/// How many lines of the synopsis a card shows.
const OVERVIEW_LINES: usize = 2;
/// The next episode's ring and its play disc.
const RING: f32 = 3.;
const DISC: f32 = 48.;
const DISC_ICON: f32 = 28.;

/// How many cards fit across `width`: the count whose cards come closest to [`TARGET_W`], so a
/// window between two counts keeps its cards near the size the mockup draws them at.
pub fn columns(width: f32) -> usize {
    let fit = (((width + GAP) / (TARGET_W + GAP)).floor() as usize).max(1);
    let off = |columns: usize| (card_width(width, columns) - TARGET_W).abs();
    match off(fit + 1) < off(fit) {
        true => fit + 1,
        false => fit,
    }
}

/// A card's width in a grid of `width` points and `columns` cards.
pub fn card_width(width: f32, columns: usize) -> f32 {
    (width - GAP * columns.saturating_sub(1) as f32) / columns.max(1) as f32
}

/// An episode to draw as a card.
pub struct EpisodeCard<'a> {
    pub episode: &'a BaseItemDto,
    /// The card's width; its still is 16:9 of it.
    pub width: f32,
    /// The episode Play would start: ringed, with a play disc and its progress.
    pub next: bool,
    /// The page's cursor is on it.
    pub selected: bool,
}

/// What a card drew: the card itself (a click opens the episode) and the play disc where it has
/// one (a click plays it).
pub struct Shown {
    pub card: Response,
    pub play: Option<Response>,
}

/// Draws `card`'s episode at the `Ui`'s next place.
pub fn show(ui: &mut Ui, images: &mut ImageCache, card: EpisodeCard<'_>) -> Shown {
    let tokens = theme::tokens_of(ui);
    let episode = card.episode;
    let still_h = card.width * 9. / 16.;
    let name_font = text::font(ui, "base");
    let length_font = text::font(ui, "xs");
    let overview_font = text::font(ui, "sm");
    let name_h = ui.fonts_mut(|fonts| fonts.row_height(&name_font));
    let overview_h = ui.fonts_mut(|fonts| fonts.row_height(&overview_font));
    let overview = synopsis(ui, episode);
    let overview_rows = if overview.is_empty() { 0 } else { OVERVIEW_LINES };
    let height = still_h + TEXT_GAP + name_h + LINE_GAP + overview_rows as f32 * overview_h + LINE_GAP;
    let (rect, response) = ui.allocate_exact_size(vec2(card.width, height), Sense::click());
    let title = title(episode);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));

    let still = Rect::from_min_size(rect.min, vec2(card.width, still_h));
    image::show_item(
        ui,
        images,
        still,
        landscape_image(episode).as_ref(),
        episode,
        image::RADIUS,
    );
    if response.hovered() && ui.rect_contains_pointer(still) {
        image::dim(ui, still, image::RADIUS);
    }
    if is_played(episode) {
        badge::check(ui, still);
    }
    let mut play = None;
    if card.next {
        // Round the still, over its edge, with a play disc in the middle and its progress along
        // the bottom.
        ui.painter().rect_stroke(
            still.expand(RING),
            CornerRadius::same(image::RADIUS + RING.ceil() as u8),
            Stroke::new(2., tokens.brand),
            StrokeKind::Inside,
        );
        if let Some(fraction) = card::progress(episode) {
            card::progress_bar(ui, still, fraction);
        }
        let centre = still.center();
        ui.painter().circle_filled(centre, DISC / 2., tokens.brand);
        round_button::glyph(ui, centre, ICON_PLAY_ARROW, DISC_ICON, tokens.brand_foreground);
        let disc = ui.interact(
            Rect::from_center_size(centre, vec2(DISC, DISC)),
            response.id.with("play"),
            Sense::click(),
        );
        disc.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, tr!("item-play-episode", episode = title.as_str()))
        });
        if disc.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        play = Some(disc);
    }
    if card.selected {
        focus::ring(ui, still, image::RADIUS as f32, focus::Place::Inside);
    }

    // "3. A White Sky Asterism", the length at the card's right end.
    let length = episode.run_time_ticks.map(runtime_text).unwrap_or_default();
    let length_w = ui
        .painter()
        .layout_no_wrap(length.clone(), length_font.clone(), tokens.ink_muted)
        .size()
        .x;
    let title_w = (card.width - length_w - TEXT_GAP).max(0.);
    let title_rect = Rect::from_min_size(pos2(rect.left(), still.bottom() + TEXT_GAP), vec2(title_w, name_h));
    truncated(ui, title_rect, &title, name_font, tokens.ink, title_w);
    if !length.is_empty() {
        ui.painter().text(
            pos2(rect.right(), title_rect.top() + LINE_GAP),
            Align2::RIGHT_TOP,
            length,
            length_font,
            tokens.ink_muted,
        );
    }
    if overview_rows > 0 {
        let overview_rect = Rect::from_min_size(
            pos2(rect.left(), title_rect.bottom() + LINE_GAP),
            vec2(card.width, overview_rows as f32 * overview_h),
        );
        paragraph(
            ui,
            overview_rect,
            &overview,
            overview_font,
            tokens.ink_muted,
            overview_rows,
        );
    }
    Shown { card: response, play }
}

/// The card's title: its number and name, or its name where Jellyfin only numbered it
/// "Episode 3".
fn title(episode: &BaseItemDto) -> String {
    match episode.index_number {
        Some(number) if !is_placeholder_episode_name(&episode.name) => format!("{number}. {}", episode.name),
        _ => episode.name.clone(),
    }
}

/// The episode's synopsis, or nothing while spoiler protection hides it.
fn synopsis(ui: &Ui, episode: &BaseItemDto) -> String {
    let hidden = crate::spoilers::hides(ui.ctx(), episode);
    episode.overview.clone().filter(|_| !hidden).unwrap_or_default()
}

/// `text` on one line at `rect`'s top left, cut with … past the rectangle.
fn truncated(ui: &Ui, rect: Rect, text: &str, font: egui::FontId, color: egui::Color32, width: f32) {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping::truncate_at_width(width);
    job.wrap.max_rows = 1;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    ui.painter().galley(rect.min, galley, color);
}

/// `text` at `rect`'s top left in at most `rows` lines, ending in … where it's cut.
fn paragraph(ui: &Ui, rect: Rect, text: &str, font: egui::FontId, color: egui::Color32, rows: usize) {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap.max_width = rect.width();
    job.wrap.max_rows = rows;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    ui.painter().galley(rect.min, galley, color);
}

#[cfg(test)]
mod tests {
    use super::{card_width, columns};

    /// Five cards fit a 1920-point window's content (1840), three a 1000-point one's (920, less
    /// the scroll bar), and at any width a card stays between about 280 and 380 wide where the
    /// window has room for that (a window narrower than one card gets one).
    #[test]
    fn the_column_count_follows_the_content_width() {
        assert_eq!(columns(1840.), 5);
        assert_eq!(columns(920.), 3);
        assert_eq!(columns(904.), 3);
        assert_eq!(columns(400.), 1);
        for width in [700., 904., 920., 1200., 1400., 1840., 2400.] {
            let width_of_card = card_width(width, columns(width));
            assert!(
                (280. ..=390.).contains(&width_of_card),
                "{width}: {} cards {width_of_card} wide",
                columns(width)
            );
        }
    }
}
