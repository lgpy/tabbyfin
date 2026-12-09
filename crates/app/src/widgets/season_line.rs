//! A show's season line: the seasons as small posters with their names under them, the open one
//! ringed `brand` and the others veiled, then a rule and the open season's facts filling the rest
//! of the line - its name, a line about it, and how far through it is.
//!
//! The numbers are `docs/DESIGN.md`'s (*Spotlight*, "A show's page"): posters 64 x 96,
//! 20 apart, the names `xs` centred under them, the ring 2.5 wide, the others under a 35 % veil
//! of `backdrop_top`, the rule 1 pt, the progress 4 tall and 420 wide.
//!
//! A window too narrow for the facts beside the posters puts them under the rail instead, so the
//! line never squeezes the facts to nothing. More seasons than fit scroll sideways as a shelf
//! does, with the wheel still the page's.
//!
//! Ported from the egui widget of the same name: [`show`] takes the seasons, the open one's id
//! and [`Facts`], and runs the press (and the secondary press, for the item menu) of the poster
//! at an index through the caller's closures.

use std::sync::Arc;

use rune::{Cx, El, col, el, row, text};

use jellyfin::models::BaseItemDto;

use crate::app::State;
use crate::theme::text as text_style;
use crate::widgets::focus;
use crate::widgets::image;
use crate::widgets::progress;
use crate::widgets::shelf;
use crate::widgets::text::poster_image;

/// A season's poster, the room between two of them, and how far the ring reaches past a poster's
/// edge.
pub const POSTER_W: f32 = 64.;
pub const POSTER_H: f32 = 96.;
const GAP: f32 = 20.;
const RADIUS: f32 = 8.;
const RING: f32 = 2.5;
const NAME_GAP: f32 = 8.;
const RING_ROOM: f32 = 4.;
/// The narrowest the facts' column may be beside the posters before they move under them.
const FACTS_MIN: f32 = 300.;
/// From the round of the rail's posters to the rule, and from the rule to the facts' text.
const RULE_GAP: f32 = 32.;
const FACTS_GAP: f32 = 12.;
const LINE_GAP: f32 = 4.;
const PROGRESS_GAP: f32 = 12.;
const PROGRESS_W: f32 = 420.;
/// The room between the posters and the facts when they're under them.
const STACK_GAP: f32 = 16.;

/// What the line says about the open season, from the page that loaded it.
pub struct Facts<'a> {
    /// The season's name, the line's title.
    pub name: &'a str,
    /// `2026 . 19 episodes . 7h 48m . 1 under way, 18 to watch` (with middots).
    pub line: String,
    /// How far through the season its progress bar is.
    pub progress: Option<f32>,
}

/// A show's seasons as one line: the rail and the open season's facts, `width` wide. `on_press`
/// and `on_menu` run with the pressed poster's index (the second for a secondary press).
#[allow(clippy::too_many_arguments)]
pub fn show<F, G>(
    seasons: &[BaseItemDto],
    open: Option<&str>,
    facts: &Facts<'_>,
    selected: Option<usize>,
    width: f32,
    on_press: F,
    on_menu: G,
    s: &State,
    cx: &mut Cx<State>,
) -> El
where
    F: Fn(&mut State, usize) + 'static,
    G: Fn(&mut State, usize) + 'static,
{
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let on_press = Arc::new(on_press);
    let on_menu = Arc::new(on_menu);
    let rail_needed = match seasons.is_empty() {
        true => 0.,
        false => seasons.len() as f32 * (POSTER_W + GAP) - GAP + 2. * RING_ROOM,
    };
    let beside = rail_needed + RULE_GAP + FACTS_MIN <= width;
    let mut cards: Vec<El> = Vec::with_capacity(seasons.len());
    for (index, season) in seasons.iter().enumerate() {
        let is_open = open == Some(season.id.as_str());
        let is_selected = selected == Some(index);
        let press = on_press.clone();
        let menu = on_menu.clone();
        let name_colour = if is_open { tokens.brand } else { tokens.ink_muted };
        let mut poster = el()
            .key("season-poster")
            .size(POSTER_W, POSTER_H)
            .radius(RADIUS)
            .child(image::show(
                poster_image(season).as_ref(),
                Some(season),
                POSTER_W,
                POSTER_H,
                RADIUS,
                s,
                cx,
            ));
        if !is_open {
            poster = poster.child(
                el().key("season-veil")
                    .size(POSTER_W, POSTER_H)
                    .radius(RADIUS)
                    .fill(tokens.backdrop_top.alpha(0.35))
                    .absolute(0., 0.),
            );
        }
        if is_open {
            poster = poster.child(
                el().key("season-ring")
                    .size(POSTER_W + 2. * RING, POSTER_H + 2. * RING)
                    .radius(RADIUS + RING)
                    .border(RING, tokens.brand)
                    .absolute(-RING, -RING),
            );
        } else if is_selected {
            poster = poster
                .child(focus::ring_el(POSTER_W, POSTER_H, RADIUS, focus::Place::Inside, &tokens).absolute(0., 0.));
        }
        let card_el = col()
            .key(format!("season-line-{index}"))
            .w(POSTER_W)
            .gap(NAME_GAP)
            .focusable(false)
            .role("button")
            .label(season.name.clone())
            .on_press(move |st: &mut State| press(st, index))
            .on_secondary_press(move |st: &mut State, _press: rune::PointerPress, _tx: &mut rune::Tx| menu(st, index))
            .child(poster)
            .child(
                text(season.name.clone())
                    .key("season-name")
                    .w_full()
                    .truncate_fade()
                    .font(text_style::style("xs", scale))
                    .color(name_colour),
            );
        cards.push(card_el);
    }
    let rail_w = if beside { rail_needed.min(width) } else { width };
    let rail = el()
        .key("season-line-rail")
        .w(rail_w.max(1.))
        .child(shelf::row("season-line", GAP, RING_ROOM, cards));
    let mut facts_col = col().key("season-facts").grow(1.0).shrink().gap(LINE_GAP);
    facts_col = facts_col.child(
        text(facts.name.to_owned())
            .key("season-facts-name")
            .w_full()
            .truncate_fade()
            .font(text_style::style("2xl", scale))
            .color(tokens.ink),
    );
    if !facts.line.is_empty() {
        facts_col = facts_col.child(
            text(facts.line.clone())
                .key("season-facts-line")
                .w_full()
                .wrap()
                .font(text_style::style("sm", scale))
                .color(tokens.ink_muted),
        );
    }
    if let Some(fraction) = facts.progress {
        facts_col = facts_col.child(el().key("season-facts-gap").h(PROGRESS_GAP)).child(
            el().key("season-facts-progress")
                .w(PROGRESS_W.min(width))
                .child(progress::bar(fraction, tokens.surface_border, tokens.brand, 4.)),
        );
    }
    if beside {
        row()
            .key("season-line")
            .w_full()
            .gap(0.)
            .child(rail)
            .child(el().key("season-rule-gap").w(RULE_GAP))
            .child(
                el().key("season-rule")
                    .w(1.)
                    .h(POSTER_H + NAME_GAP + 18. * scale)
                    .fill(tokens.surface_border),
            )
            .child(el().key("season-facts-gap").w(FACTS_GAP))
            .child(facts_col)
    } else {
        col()
            .key("season-line")
            .w_full()
            .gap(0.)
            .child(rail)
            .child(el().key("season-stack-gap").h(STACK_GAP))
            .child(facts_col)
    }
}
