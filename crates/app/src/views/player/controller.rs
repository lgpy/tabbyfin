//! The player page while casting: a remote for the TV rather than a player (`docs/chromecast.md`,
//! *UI*).
//!
//! There's no picture on this screen, so the page drops the player's forced dark and draws in the
//! app's own theme: the backdrop and its glow, `theme::tokens_of`'s colours, the app's text
//! sizes. On the desktop it's one centred column - the item's backdrop as a 16:9 card, its
//! title and meta line, the seek bar with its times, the transport, the TV's volume and a chip
//! per track choice. On a phone in portrait the backdrop runs across the top and fades into a
//! sheet under it, with the transport over a wide play button and the track choices as full-width
//! rows. A phone in landscape gets the desktop's column, inside its safe area.
//!
//! Every control is the cast's: `Services::control` sends pause, seeks, the TV's volume and mute
//! to the receiver, `play_next` and `play_previous` skip its queue, and the chips and rows open
//! the player's own menus (`settings_menu`, `chapters_menu`, `versions_menu`) or the phone's
//! sheets (`phone::Sheet`). The receiver has no speed, delay, subtitle size or fullscreen, so
//! none of those are here, and the controls never hide: there's no video to watch behind them.

use rune::{Cx, El, Tx, col, el, row, text};

use super::{CastView, PlayerPage, SettingsTab, View, control_button, seek_icons};
use crate::app::State;
use crate::i18n::tr;
use crate::playback::UiCommand;
use crate::theme::{Tokens, text as text_style};
use crate::widgets::backdrop;
use crate::widgets::button::{self, Focus, State as ButtonState};
use crate::widgets::image;
use crate::widgets::mascot;
use crate::widgets::round_button;
use crate::widgets::text::timestamp;

/// The desktop column's width (the seek bar's), and the card's, at full size.
const COLUMN_W: f32 = 560.;
const CARD_W: f32 = 480.;
/// The seek bar's row: the track and, under it, the elapsed and remaining times.
const SEEK_ROW_H: f32 = 40.;
/// A chip's height, and the volume block's width beside them.
const CHIP_H: f32 = 36.;
const VOLUME_W: f32 = 280.;
/// The top row's pill.
const PILL_H: f32 = 34.;
/// The desktop column at full size: from the window's top to its last row. Other window sizes
/// scale it down so it stays whole.
const COLUMN_H: f32 = 760.;
/// Where the column starts, and the card, at full size.
const COLUMN_TOP: f32 = 90.;
/// The phone's backdrop across the top, the sheet's top as a share of the window, and its
/// corners.
const HERO_SHARE: f32 = 0.43;
const SHEET_SHARE: f32 = 0.33;
const SHEET_RADIUS: f32 = 28.;
/// The tracks' rows on the phone, and the Stop casting button under them.
const ROW_H: f32 = 48.;
const STOP_H: f32 = 42.;
/// The phone content at full size, to scale a short screen down to.
const PHONE_H: f32 = 560.;

/// Material Symbols glyphs (filled set).
const GLYPH_AUDIOTRACK: &str = "\u{e405}";
const GLYPH_CC: &str = "\u{e996}";
const GLYPH_CAST_CONNECTED: &str = "\u{e308}";
const GLYPH_EXPAND_MORE: &str = "\u{e5cf}";
const GLYPH_TV: &str = "\u{e63b}";
const GLYPH_VIEW_LIST: &str = "\u{e8ef}";
const GLYPH_VOLUME_OFF: &str = "\u{e04f}";
const GLYPH_VOLUME_UP: &str = "\u{e050}";

impl PlayerPage {
    /// The page while casting: the controller, in the app's own theme (there's no video to keep
    /// dark for). `bounds` is the window (or a landscape phone's safe area).
    pub(super) fn cast_view(&self, view: &View, s: &State, cx: &mut Cx<State>, bounds: [f32; 4], phone: bool) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let animated = s.animations(cx);
        if phone && bounds[3] >= bounds[2] {
            self.cast_phone(view, s, cx, bounds, &tokens, scale, animated)
        } else {
            self.cast_desktop(view, s, cx, bounds, phone, &tokens, scale, animated)
        }
    }

    /// The desktop's controller: one column in the middle, the TV named at the top.
    #[allow(clippy::too_many_arguments)]
    fn cast_desktop(
        &self,
        view: &View,
        s: &State,
        cx: &mut Cx<State>,
        bounds: [f32; 4],
        phone: bool,
        tokens: &Tokens,
        scale: f32,
        animated: bool,
    ) -> El {
        let cast = view.cast.clone().unwrap_or_default();
        let [bx, by, bw, bh] = bounds;
        let shrink = (((bh - 24.) / COLUMN_H).min((bw - 48.) / COLUMN_W)).clamp(0.5, 1.);
        let column_w = COLUMN_W * shrink;
        let top = by + COLUMN_TOP * shrink;
        let card_w = CARD_W * shrink;
        let card_h = card_w * 9. / 16.;
        let mut column = col()
            .key("cast-column")
            .absolute(bx + (bw - column_w) / 2., top)
            .w(column_w)
            .center()
            .gap(0.);
        column = column.child(
            el().key("cast-card")
                .size(card_w, card_h)
                .radius(tokens.radius_surface)
                .shadow(10. * shrink, 36. * shrink, tokens.surface_shadow)
                .child(image::show(
                    cast.backdrop.as_ref(),
                    cast.item.as_ref(),
                    card_w,
                    card_h,
                    tokens.radius_surface,
                    s,
                    cx,
                )),
        );
        if view.loading {
            column = column.child(loader_el(card_w, scale, animated));
        }
        column = column.child(el().h(24. * shrink));
        column = column.child(
            text(cast_title(view))
                .key("cast-title")
                .font(text_style::style("2xl", scale))
                .color(tokens.ink)
                .truncate(),
        );
        let meta = cast_meta(&cast);
        if !meta.is_empty() {
            column = column.child(el().h(4. * shrink)).child(
                text(meta)
                    .key("cast-meta")
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted)
                    .truncate(),
            );
        }
        column = column.child(el().h(28. * shrink));
        column = column.child(self.cast_seek_el(view, s, column_w, SEEK_ROW_H * shrink, cast.can_seek, tokens, scale));
        column = column.child(el().h(32. * shrink));
        column = column.child(cast_transport_el(
            view,
            column_w,
            68. * shrink,
            (68., 26.),
            cast.can_seek,
            tokens,
            scale,
        ));
        column = column.child(el().h(24. * shrink));
        // The volume and the chips: on one row when they fit, the chips under the volume when
        // they don't.
        let chips = cast_chips(view);
        let chips_w: f32 = chips.iter().map(|(_, value)| chip_width(value, scale)).sum::<f32>()
            + (chips.len().saturating_sub(1) as f32) * 8.;
        let volume_w = VOLUME_W * shrink;
        let room = (bw - 48.).max(0.);
        let mut block = col().key("cast-volume-chips").center().gap(8. * shrink);
        if volume_w + 32. * shrink + chips_w <= room {
            block = block.child(
                row()
                    .key("cast-volume-chips-row")
                    .gap(32. * shrink)
                    .center_y()
                    .child(self.cast_volume_el(view, s, volume_w, shrink, tokens, scale))
                    .child(self.chip_row_el(view, s, &chips, shrink, scale, tokens)),
            );
        } else {
            block = block
                .child(self.cast_volume_el(view, s, volume_w, shrink, tokens, scale))
                .child(self.chip_row_el(view, s, &chips, shrink, scale, tokens));
        }
        column = column.child(block);
        // The menus hang from their chips: the settings panel from the chip of its tab (or the
        // audio chip), the chapters panel from its chip; versions open a popup menu.
        let mut frame = col()
            .key("cast-frame")
            .absolute(bx, by)
            .w(bw)
            .h(bh)
            .child(backdrop::glow(420., tokens).absolute(bx + bw / 2. - 420., by + 200. - 357.))
            .child(self.cast_top_el(view, bounds, false, tokens, scale))
            .child(column);
        if !phone
            && self.settings_open
            && let Some(menu) = &view.settings
            && let Some(anchor) = self.cast_settings_anchor(view)
        {
            frame = frame.child(self.settings_panel_el(menu, s, cx, anchor, scale));
        }
        if !phone && self.chapters_open && view.chapter_count >= 2 {
            frame = frame.child(self.chapters_panel_el(view, s, cx, "player-cast-chip-chapters", scale));
        }
        let _ = animated;
        frame
    }

    /// The chip row: each chip's press opens what it chooses (the settings on its tab, the
    /// chapters, the versions menu).
    fn chip_row_el(
        &self,
        view: &View,
        s: &State,
        chips: &[(Chip, String)],
        shrink: f32,
        scale: f32,
        tokens: &Tokens,
    ) -> El {
        let mut chips_row = row().key("cast-chips").gap(8.).center_y();
        for (kind, value) in chips {
            let icon = kind.icon();
            let key = kind.key();
            let mut chip_el = chip_el(icon, key, value, shrink, scale, tokens);
            chip_el = match kind {
                Chip::Audio => {
                    let lit = self.settings_open && self.settings_tab == SettingsTab::Audio;
                    chip_el.on_press(move |s: &mut State| s.player_press_settings_button(SettingsTab::Audio, lit))
                }
                Chip::Subtitles => {
                    let lit = self.settings_open && self.settings_tab == SettingsTab::Subtitles;
                    chip_el.on_press(move |s: &mut State| s.player_press_settings_button(SettingsTab::Subtitles, lit))
                }
                Chip::Chapters => chip_el.on_press(|s: &mut State| s.player_toggle_chapters()),
                Chip::Version => {
                    let versions = view.versions.clone();
                    let source_id = view.source_id.clone();
                    let version_chip = chip_el.on_press(move |s: &mut State| {
                        use crate::widgets::popup::{Entry, MenuOptions, Opened};
                        let entries: Vec<Entry> = versions
                            .iter()
                            .map(|v| Entry::new(v.name.clone()).checked(v.id == source_id).check_at_end())
                            .collect();
                        let owned = versions.clone();
                        s.open_menu(
                            key,
                            entries,
                            Opened::Pointer,
                            MenuOptions {
                                width: Some(240.),
                                title: Some(tr!("player-version")),
                                kit_trigger: true,
                                ..Default::default()
                            },
                            None,
                            move |st: &mut State, index: usize| {
                                if let Some(v) = owned.get(index) {
                                    st.services_mut().reload(crate::playback::PlayOptions {
                                        media_source_id: Some(v.id.clone()),
                                        ..Default::default()
                                    });
                                }
                            },
                        );
                    });
                    crate::widgets::popup::kit_trigger(s, key, version_chip, tokens, scale)
                }
            };
            chips_row = chips_row.child(chip_el);
        }
        chips_row
    }

    /// The anchor key of the settings panel while casting: the chip of the open tab, else the
    /// audio chip, else the subtitles chip.
    fn cast_settings_anchor(&self, view: &View) -> Option<&'static str> {
        let audio = view.audio_button.then_some(Chip::Audio.key());
        let subs = view.subtitles_button.then_some(Chip::Subtitles.key());
        match self.settings_tab {
            SettingsTab::Audio => audio.or(subs),
            SettingsTab::Subtitles => subs.or(audio),
            SettingsTab::General => audio.or(subs),
        }
    }

    /// The phone's controller: the backdrop across the top, fading into a sheet with everything
    /// else, laid out for a thumb. Track rows open the sheets; Stop casting sits at the bottom.
    #[allow(clippy::too_many_arguments)]
    fn cast_phone(
        &self,
        view: &View,
        s: &State,
        cx: &mut Cx<State>,
        bounds: [f32; 4],
        tokens: &Tokens,
        scale: f32,
        animated: bool,
    ) -> El {
        let cast = view.cast.clone().unwrap_or_default();
        let [bx, by, bw, bh] = bounds;
        let hero_h = bh * HERO_SHARE;
        let sheet_top = by + bh * SHEET_SHARE;
        let side = 16.;
        let inner_w = (bw - 2. * side).max(0.);
        let shrink = (((bh - sheet_top) - STOP_H - ROW_H * 3.) / PHONE_H).clamp(0.5, 1.);
        let mut sheet_col = col()
            .key("cast-phone-sheet-col")
            .absolute(bx + side, sheet_top)
            .w(inner_w)
            .gap(0.);
        sheet_col = sheet_col.child(el().h(28. * shrink));
        sheet_col = sheet_col.child(
            text(cast_title(view))
                .key("cast-phone-title")
                .font(text_style::style("xl", scale))
                .color(tokens.ink)
                .truncate(),
        );
        let meta = cast_meta(&cast);
        if !meta.is_empty() {
            sheet_col = sheet_col.child(el().h(2. * shrink)).child(
                text(meta)
                    .key("cast-phone-meta")
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted)
                    .truncate(),
            );
        }
        sheet_col = sheet_col.child(el().h(24. * shrink));
        sheet_col =
            sheet_col.child(self.cast_seek_el(view, s, inner_w, SEEK_ROW_H * shrink, cast.can_seek, tokens, scale));
        sheet_col = sheet_col.child(el().h(16. * shrink));
        sheet_col = sheet_col.child(cast_transport_el(
            view,
            inner_w,
            76. * shrink,
            (76., 6.),
            cast.can_seek,
            tokens,
            scale,
        ));
        sheet_col = sheet_col.child(el().h(16. * shrink));
        sheet_col = sheet_col.child(self.cast_volume_el(view, s, inner_w, shrink, tokens, scale));
        sheet_col = sheet_col.child(el().h(24. * shrink));
        // The tracks as full-width rows under the volume.
        let mut rows: Vec<(Chip, String, String)> = Vec::new();
        if view.audio_button {
            rows.push((Chip::Audio, tr!("player-audio"), cast.audio.clone().unwrap_or_default()));
        }
        if view.subtitles_button {
            rows.push((
                Chip::Subtitles,
                tr!("player-subtitles"),
                cast.subtitle.clone().unwrap_or_default(),
            ));
        }
        if view.chapter_count >= 2 {
            rows.push((
                Chip::Chapters,
                tr!("player-chapters"),
                cast.chapter.clone().unwrap_or_else(|| tr!("player-chapters")),
            ));
        }
        for (kind, name, value) in rows {
            let mut row_el = cast_row_el(kind.icon(), &name, &value, ROW_H * shrink, scale, tokens);
            row_el = match kind {
                Chip::Audio => row_el.on_press(|st: &mut State| st.player_open_sheet_settings(SettingsTab::Audio)),
                Chip::Subtitles => {
                    row_el.on_press(|st: &mut State| st.player_open_sheet_settings(SettingsTab::Subtitles))
                }
                Chip::Chapters => row_el.on_press(|st: &mut State| st.player_open_sheet_chapters()),
                Chip::Version => row_el,
            };
            sheet_col = sheet_col.child(row_el);
        }
        let mut frame = col()
            .key("cast-phone-frame")
            .absolute(bx, by)
            .w(bw)
            .h(bh)
            .child(image::banner(
                cast.backdrop.as_ref(),
                cast.item.as_ref(),
                960,
                bw,
                hero_h,
                s,
                cx,
            ))
            .child(
                el().key("cast-phone-fade")
                    .absolute(bx, by + hero_h * 0.44)
                    .w(bw)
                    .h(hero_h * 0.56)
                    .gradient(tokens.backdrop_bottom.alpha(0.), tokens.backdrop_bottom),
            )
            .child(
                el().key("cast-phone-sheet")
                    .absolute(bx, sheet_top)
                    .w(bw)
                    .h(by + bh - sheet_top + SHEET_RADIUS)
                    .radius(SHEET_RADIUS)
                    .fill(tokens.surface)
                    .border(1., tokens.surface_border),
            )
            .child(sheet_col)
            .child(self.cast_top_el(view, bounds, true, tokens, scale));
        if view.loading {
            frame = frame.child(loader_el(bw, scale, animated).absolute(bx + bw / 2. - 64., by + hero_h / 2. - 64.));
        }
        frame = frame.child(
            el().key("cast-phone-stop-wrap")
                .absolute(bx + side, by + bh - STOP_H)
                .w(inner_w)
                .child(cast_stop_el(inner_w, tokens, scale)),
        );
        frame
    }

    /// The top row: Back (or the phone's chevron), the TV's name on a pill in the middle, and on
    /// the desktop *Stop casting* at the right.
    fn cast_top_el(&self, view: &View, bounds: [f32; 4], phone: bool, tokens: &Tokens, scale: f32) -> El {
        let cast = view.cast.clone().unwrap_or_default();
        let (icon, tip) = if phone {
            (GLYPH_EXPAND_MORE, tr!("player-close"))
        } else {
            (super::GLYPH_ARROW_BACK, tr!("player-back"))
        };
        let size = if phone { 44. } else { 40. };
        let center = if phone {
            [bounds[0] + 32., bounds[1] + 44.]
        } else {
            [bounds[0] + 36., bounds[1] + 36.]
        };
        let text = if cast.reconnecting {
            tr!("cast-bar-reconnecting", device = cast.device.as_str())
        } else {
            cast.device.clone()
        };
        let max_w = bounds[2] - if phone { 200. } else { 440. };
        let mut bar = row()
            .key("cast-top")
            .absolute(bounds[0], center[1] - size / 2.)
            .w(bounds[2])
            .center_y()
            .child(
                control_button(icon, size, &tip, None, tokens, scale)
                    .on_press_tx(|s: &mut State, tx: &mut Tx| s.player_exit(tx)),
            )
            .child(el().grow(1.0))
            .child(device_pill(&text, max_w, tokens, scale))
            .child(el().grow(1.0));
        if !phone {
            bar = bar.child(
                el().key("cast-stop-wrap")
                    .w(150.)
                    .child(cast_stop_el(150., tokens, scale)),
            );
        }
        bar
    }

    /// The seek bar: the track, the elapsed and remaining times under its ends, and dragging to
    /// seek. The bar follows the pointer while it's dragged, not playback, and seeks when it's
    /// released.
    #[allow(clippy::too_many_arguments)]
    fn cast_seek_el(
        &self,
        view: &View,
        s: &State,
        width: f32,
        height: f32,
        can_seek: bool,
        tokens: &Tokens,
        scale: f32,
    ) -> El {
        let _ = s;
        let Some(duration) = view.duration.filter(|d| !d.is_zero()) else {
            return el().key("cast-seek-none").size(width, height);
        };
        let shown = self.scrub.unwrap_or(view.position).min(duration);
        let fraction = (shown.as_secs_f64() / duration.as_secs_f64()).clamp(0., 1.) as f32;
        let track_h = 4.;
        let mut bar = col().key("cast-seek").w(width).h(height).gap(0.);
        let mut track = row()
            .key("cast-seek-track")
            .w_full()
            .h(track_h)
            .radius(track_h / 2.)
            .fill(tokens.inset)
            .child(el().key("cast-seek-filled").grow(fraction).h_full().fill(tokens.brand))
            .child(el().key("cast-seek-rest").grow((1. - fraction).max(0.)).h_full());
        track = track.child(
            el().key("cast-seek-thumb")
                .absolute(width * fraction - 7., 0.)
                .size(14., 14.)
                .radius(7.)
                .fill(tokens.brand),
        );
        bar = bar.child(el().key("cast-seek-track-wrap").h(14.).child(track));
        bar = bar.child(
            row()
                .key("cast-seek-times")
                .w_full()
                .child(
                    text(timestamp(shown))
                        .key("cast-seek-elapsed")
                        .font(text_style::style("xs", scale))
                        .color(tokens.ink_muted),
                )
                .child(el().grow(1.0))
                .child(
                    text(format!("-{}", timestamp(duration.saturating_sub(shown))))
                        .key("cast-seek-left")
                        .font(text_style::style("xs", scale))
                        .color(tokens.ink_muted),
                ),
        );
        if can_seek {
            bar = bar.on_drag(move |st: &mut State, drag: &mut rune::Drag, _tx: &mut Tx| {
                st.player_cast_scrub(drag, duration, width);
            });
        }
        bar
    }

    /// The TV's volume: mute, a slider and the level. Applied while dragging, so the change is
    /// heard right away.
    fn cast_volume_el(&self, view: &View, _s: &State, width: f32, shrink: f32, tokens: &Tokens, scale: f32) -> El {
        let muted = view.muted || view.volume == 0.;
        let (icon, tip) = if muted {
            (GLYPH_VOLUME_OFF, tr!("player-unmute"))
        } else {
            (GLYPH_VOLUME_UP, tr!("player-mute"))
        };
        let level = if self.adjusting_volume {
            self.volume
        } else {
            view.volume
        };
        let slider_w = (width - 32. * shrink - 4. * shrink - 40. * shrink).max(80.);
        let fraction = (level / 100.).clamp(0., 1.) as f32;
        let track_h = 4. * shrink;
        row()
            .key("cast-volume")
            .gap(4. * shrink)
            .center_y()
            .child(
                round_button::icon_button(
                    icon,
                    &tip,
                    32. * shrink,
                    20. * shrink,
                    None,
                    false,
                    true,
                    None,
                    tokens,
                    scale,
                )
                .on_press(|s: &mut State| {
                    s.services_mut().control(UiCommand::ToggleMute);
                }),
            )
            .child(
                el().key("cast-volume-slider")
                    .w(slider_w)
                    .h(24. * shrink)
                    .center()
                    .child(
                        row()
                            .key("cast-volume-track")
                            .w_full()
                            .h(track_h)
                            .radius(track_h / 2.)
                            .fill(tokens.inset)
                            .child(
                                el().key("cast-volume-filled")
                                    .grow(fraction)
                                    .h_full()
                                    .fill(tokens.brand),
                            )
                            .child(el().key("cast-volume-rest").grow((1. - fraction).max(0.)).h_full()),
                    )
                    .on_drag(move |st: &mut State, drag: &mut rune::Drag, _tx: &mut Tx| {
                        st.player_cast_volume_drag(drag, slider_w);
                    }),
            )
            .child(
                text(format!("{level:.0}"))
                    .key("cast-volume-level")
                    .w(40. * shrink)
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            )
    }
}

/// What a chip or row chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chip {
    Audio,
    Subtitles,
    Chapters,
    Version,
}

impl Chip {
    fn icon(self) -> &'static str {
        match self {
            Chip::Audio => GLYPH_AUDIOTRACK,
            Chip::Subtitles => GLYPH_CC,
            Chip::Chapters => GLYPH_VIEW_LIST,
            Chip::Version => GLYPH_TV,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Chip::Audio => "player-cast-chip-audio",
            Chip::Subtitles => "player-cast-chip-subtitles",
            Chip::Chapters => "player-cast-chip-chapters",
            Chip::Version => "player-cast-chip-version",
        }
    }
}

/// The controller's track chips, in the order they show: each a value with its icon, and what it
/// opens.
fn cast_chips(view: &View) -> Vec<(Chip, String)> {
    let cast = view.cast.clone().unwrap_or_default();
    let mut chips = Vec::new();
    if view.audio_button {
        chips.push((Chip::Audio, cast.audio.unwrap_or_else(|| tr!("player-audio"))));
    }
    if view.subtitles_button {
        chips.push((
            Chip::Subtitles,
            cast.subtitle.unwrap_or_else(|| tr!("player-subtitles")),
        ));
    }
    if view.chapter_count >= 2 {
        chips.push((Chip::Chapters, tr!("player-chapters")));
    }
    if view.versions.len() >= 2 {
        let name = view.version_name.clone().unwrap_or_else(|| tr!("player-version"));
        chips.push((Chip::Version, name));
    }
    chips
}

/// The item's name, or what the receiver reported before the server's item arrives.
fn cast_title(view: &View) -> String {
    view.title.clone()
}

/// The item's meta line (`views::item::meta_line`: year, runtime, rating), with an episode's
/// series before it.
fn cast_meta(cast: &CastView) -> String {
    let Some(item) = &cast.item else {
        return String::new();
    };
    let line = crate::views::item::meta_line(item);
    match (&item.series_name, item.kind) {
        (Some(series), jellyfin::models::BaseItemKind::Episode) if !series.is_empty() => {
            format!("{series} \u{00b7} {line}")
        }
        _ => line,
    }
}

/// The transport: previous, back 10 s, a big play/pause, forward 10 s and next, centred in a
/// `width` by `height` row.
fn cast_transport_el(
    view: &View,
    width: f32,
    height: f32,
    (play, gap): (f32, f32),
    can_seek: bool,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let shrink = height / 68.;
    let play = play * shrink;
    let step = play / 2. + gap * shrink + 24. * shrink;
    let far = step + 48. * shrink + gap * shrink * 0.6;
    let center_x = width / 2.;
    let center_y = height / 2.;
    let at = |dx: f32, size: f32| (center_x + dx - size / 2., center_y - size / 2.);
    let mut transport = el().key("cast-transport").size(width, height);
    let (icon, tip) = if view.paused {
        (super::GLYPH_PLAY, tr!("player-play"))
    } else {
        (super::GLYPH_PAUSE, tr!("player-pause"))
    };
    let playing = !view.loading;
    let (px, py) = at(0., play);
    let mut play_el = el()
        .key("cast-play")
        .role("button")
        .label(tip.clone())
        .absolute(px, py)
        .size(play, play)
        .radius(play / 2.)
        .fill(if playing { tokens.brand } else { tokens.brand.alpha(0.4) })
        .center()
        .child(round_button::glyph(icon, play * 0.5, tokens.brand_foreground, true));
    if playing {
        play_el = play_el.on_press(|s: &mut State| {
            s.services_mut().control(UiCommand::TogglePause);
        });
    }
    transport = transport.child(play_el);
    let seconds = view.seek_step;
    let (back_icon, forward_icon) = seek_icons(seconds);
    for (dx, icon, tip, by) in [
        (
            -step,
            back_icon,
            tr!("player-back-seconds", seconds = seconds),
            -seconds,
        ),
        (
            step,
            forward_icon,
            tr!("player-forward-seconds", seconds = seconds),
            seconds,
        ),
    ] {
        let size = 48. * shrink;
        let (x, y) = at(dx, size);
        transport = transport.child(
            round_button::icon_button(
                icon,
                &tip,
                size,
                30. * shrink,
                None,
                false,
                can_seek,
                None,
                tokens,
                scale,
            )
            .absolute(x, y)
            .on_press(move |s: &mut State| {
                s.services_mut().control(UiCommand::SeekBy(by));
            }),
        );
    }
    if let Some(tip) = &view.previous_tip {
        let size = 44. * shrink;
        let (x, y) = at(-far, size);
        transport = transport.child(
            round_button::icon_button(
                super::GLYPH_SKIP_PREVIOUS,
                tip,
                size,
                28. * shrink,
                None,
                false,
                playing,
                None,
                tokens,
                scale,
            )
            .absolute(x, y)
            .on_press(|s: &mut State| s.player_play_previous()),
        );
    }
    if let Some(tip) = &view.next_tip {
        let size = 44. * shrink;
        let (x, y) = at(far, size);
        transport = transport.child(
            round_button::icon_button(
                super::GLYPH_SKIP_NEXT,
                tip,
                size,
                28. * shrink,
                None,
                false,
                playing,
                None,
                tokens,
                scale,
            )
            .absolute(x, y)
            .on_press(|s: &mut State| s.player_play_next()),
        );
    }
    transport
}

/// A track chip: an icon and the value on the inset, as a button.
fn chip_el(icon: &str, key: &'static str, value: &str, shrink: f32, scale: f32, tokens: &Tokens) -> El {
    let height = CHIP_H * shrink;
    row()
        .key(key)
        .role("button")
        .label(value.to_owned())
        .h(height)
        .radius(height / 2.)
        .fill(tokens.inset)
        .hover(tokens.inset_hover)
        .pl(12.)
        .pr(14.)
        .gap(6.)
        .center_y()
        .child(round_button::glyph(icon, 18., tokens.ink_muted, true))
        .child(
            text(value.to_owned())
                .key("cast-chip-value")
                .font(text_style::style("sm", scale))
                .color(tokens.ink)
                .truncate(),
        )
}

/// How wide a chip's text makes it (estimated; see `widgets::pill::text_width`).
fn chip_width(value: &str, scale: f32) -> f32 {
    12. + 18. + 6. + crate::widgets::pill::text_width(value, text_style::SM * scale) + 14.
}

/// A phone's track row: an icon, the choice's name and its value at the right, full width.
fn cast_row_el(icon: &str, name: &str, value: &str, height: f32, scale: f32, tokens: &Tokens) -> El {
    row()
        .key(format!("cast-row-{name}"))
        .role("button")
        .label(name.to_owned())
        .w_full()
        .h(height)
        .radius(tokens.radius_control)
        .hover(tokens.inset_hover)
        .pl(12.)
        .gap(16.)
        .center_y()
        .child(round_button::glyph(icon, 20., tokens.ink_muted, true))
        .child(
            text(name.to_owned())
                .key("cast-row-name")
                .font(text_style::style("base", scale))
                .color(tokens.ink),
        )
        .child(el().grow(1.0))
        .child(
            text(value.to_owned())
                .key("cast-row-value")
                .font(text_style::style("sm", scale))
                .color(tokens.ink_muted)
                .truncate(),
        )
}

/// *Stop casting*, in the controller's row: `quiet_danger`, the action that leaves the TV.
fn cast_stop_el(width: f32, tokens: &Tokens, scale: f32) -> El {
    button::quiet_danger(
        &tr!("cast-stop"),
        Some(width),
        ButtonState::Ready,
        Focus::Skip,
        tokens,
        scale,
    )
    .h(STOP_H)
    .on_press(|s: &mut State| s.services_mut().stop_cast())
}

/// Where it plays: a `brand` cast mark and the TV's name on a pill, centred on its row. The
/// text is cut to `max_w` (truncation, as the egui version cut it with an ellipsis).
fn device_pill(label_text: &str, max_w: f32, tokens: &Tokens, scale: f32) -> El {
    let text_w = crate::widgets::pill::text_width(label_text, text_style::SM * scale).min(max_w.max(24.));
    let width = 16. + 18. + 8. + text_w + 16.;
    row()
        .key("cast-device-pill")
        .w(width)
        .h(PILL_H)
        .radius(PILL_H / 2.)
        .fill(tokens.surface)
        .border(1., tokens.surface_border)
        .px(16.)
        .gap(8.)
        .center_y()
        .child(round_button::glyph(GLYPH_CAST_CONNECTED, 18., tokens.brand, true))
        .child(
            text(label_text.to_owned())
                .key("cast-device-name")
                .font(text_style::style("sm", scale))
                .color(tokens.ink)
                .truncate(),
        )
}

/// The mascot in the middle of the video, until the first frame has loaded.
fn loader_el(size: f32, scale: f32, animated: bool) -> El {
    el().key("player-loader")
        .size(size, size)
        .center()
        .child(mascot::show(mascot::Face::Cute, size, animated, scale))
}
