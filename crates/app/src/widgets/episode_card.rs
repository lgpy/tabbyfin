//! An episode's card in a show's grid: its still 16:9, "n. Name" with the length at the right,
//! and two lines of its synopsis under them. The episode to play next carries a brand ring, a
//! brand play disc and how far through it is; a watched one the played badge.
//!
//! The card is a button (a press opens the episode's page) with the play disc a button of its
//! own on top of it (a press plays the episode), as Home's cards are. Its synopsis waits behind
//! spoiler protection where the setting hides it, as its picture does (`image::show_item`).
//!
//! Ported from the egui widget of the same name: [`show`] takes the card's width and the two
//! presses, and the page lays the cards out in rows of [`columns`].

use rune::{Cx, El, col, el, row, text};

use jellyfin::models::BaseItemDto;

use crate::app::State;
use crate::i18n::tr;
use crate::item_menu::is_played;
use crate::theme::text as text_style;
use crate::widgets::text::{is_placeholder_episode_name, landscape_image, runtime_text};
use crate::widgets::{badge, card, focus, image, progress};

/// The room between two cards, and between two rows of them.
pub const GAP: f32 = 24.;
pub const ROW_GAP: f32 = 28.;
/// A card's width the grid aims for: five fit the content width of a 1920-point window, three
/// a 1000-point one, so cards stay about 280-380 wide.
const TARGET_W: f32 = 348.;
/// Between a still and its title, and between the title and the synopsis.
const TEXT_GAP: f32 = 8.;
const LINE_GAP: f32 = 4.;
/// How many lines of the synopsis a card shows.
const OVERVIEW_LINES: usize = 2;
/// The next episode's ring, its play disc and the disc's icon.
const RING: f32 = 3.;
const DISC: f32 = 48.;
const DISC_ICON: f32 = 28.;
const PLAY: &str = "\u{e037}";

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

/// The card's title: its number and name, or its name where Jellyfin only numbered it
/// "Episode 3".
pub fn title(episode: &BaseItemDto) -> String {
    match episode.index_number {
        Some(number) if !is_placeholder_episode_name(&episode.name) => format!("{number}. {}", episode.name),
        _ => episode.name.clone(),
    }
}

/// An episode to draw as a card. Build it with [`show`].
pub struct EpisodeCard<'a> {
    pub episode: &'a BaseItemDto,
    /// The card's width; its still is 16:9 of it.
    pub width: f32,
    /// The episode Play would start: ringed, with a play disc and its progress.
    pub next: bool,
    /// The page's cursor is on it.
    pub selected: bool,
}

/// Draws `card`'s episode at `width` wide. `on_press` is the card's press (opening the
/// episode) and `on_play` the play disc's, where the card has one (`next`).
pub fn show<F, G>(card: EpisodeCard<'_>, on_press: F, on_play: G, s: &State, cx: &mut Cx<State>) -> El
where
    F: Fn(&mut State) + 'static,
    G: Fn(&mut State) + 'static,
{
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let episode = card.episode;
    let width = card.width;
    let still_h = width * 9. / 16.;
    let title = title(episode);
    let mut still = el()
        .key("episode-still")
        .size(width, still_h)
        .radius(image::RADIUS)
        .child(image::show_item(
            landscape_image(episode).as_ref(),
            episode,
            width,
            still_h,
            image::RADIUS,
            s,
            cx,
        ));
    if is_played(episode) {
        still = still.child(badge::check(tokens.brand, tokens.brand_foreground).absolute(8., 8.));
    }
    if card.next {
        if let Some(fraction) = card_progress(episode) {
            still = still.child(
                el().key("episode-progress")
                    .w((width - 20.).max(0.))
                    .absolute(10., still_h - 15.)
                    .child(progress::bar(fraction, progress::PICTURE_TRACK, tokens.brand, 5.)),
            );
        }
        still = still.child(
            el().key("episode-plays-disc")
                .size(DISC, DISC)
                .radius(DISC / 2.)
                .fill(tokens.brand)
                .hover(tokens.brand_hover)
                .center()
                .role("button")
                .label(tr!("item-play-episode", episode = title.as_str()))
                .focusable(false)
                .child(
                    text(PLAY.to_owned())
                        .font(text_style::icon_at(DISC_ICON * scale, true))
                        .color(tokens.brand_foreground),
                )
                .absolute(width / 2. - DISC / 2., still_h / 2. - DISC / 2.)
                .on_press(on_play),
        );
    }
    if card.selected {
        still =
            still.child(focus::ring_el(width, still_h, image::RADIUS, focus::Place::Inside, &tokens).absolute(0., 0.));
    } else if card.next {
        still = still.child(
            el().key("episode-next-ring")
                .size(width, still_h)
                .radius(image::RADIUS + RING)
                .border(RING, tokens.brand)
                .absolute(-RING, -RING),
        );
    }
    let overview = synopsis(s, episode);
    let length = episode.run_time_ticks.map(runtime_text).unwrap_or_default();
    let mut words = col().key("episode-words").w(width).gap(LINE_GAP);
    let mut title_row = row().key("episode-title-row").w_full().gap(TEXT_GAP).center_y().child(
        text(title.clone())
            .key("episode-title")
            .grow(1.0)
            .shrink()
            .truncate_fade()
            .font(text_style::style("base", scale))
            .color(tokens.ink),
    );
    if !length.is_empty() {
        title_row = title_row.child(
            text(length)
                .key("episode-length")
                .font(text_style::style("xs", scale))
                .color(tokens.ink_muted),
        );
    }
    words = words.child(title_row);
    if !overview.is_empty() {
        words = words.child(
            text(overview)
                .key("episode-overview")
                .w_full()
                .wrap()
                .max_lines(OVERVIEW_LINES)
                .font(text_style::style("sm", scale))
                .color(tokens.ink_muted),
        );
    }
    col()
        .key("episode-card")
        .role("button")
        .label(title)
        .w(width)
        .gap(TEXT_GAP)
        .focusable(false)
        .on_press(on_press)
        .child(still)
        .child(words)
}

/// How far through `episode` is, at its resume point.
fn card_progress(episode: &BaseItemDto) -> Option<f32> {
    card::progress(episode)
}

/// The episode's synopsis, or nothing while spoiler protection hides it.
fn synopsis(s: &State, episode: &BaseItemDto) -> String {
    episode
        .overview
        .clone()
        .filter(|_| !s.services().hides_spoiler(episode))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{card_width, columns};

    #[test]
    fn the_columns_aim_at_the_target_width() {
        assert_eq!(columns(348.), 1);
        assert_eq!(card_width(1000., 3), (1000. - 48.) / 3.);
        assert_eq!(card_width(1000., 3) > 280., true);
    }
}
