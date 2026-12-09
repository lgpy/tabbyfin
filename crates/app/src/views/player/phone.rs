//! The player's controls on a touch screen: a phone in landscape, full screen (docs/android.md,
//! *Touch UI*; docs/DESIGN.md has the layout).
//!
//! Along the top, Back with the title and the episode line beside it, and at the right the
//! chapters, a subtitles toggle and the settings. In the middle, play/pause on a soft disc with
//! the 10-second skips beside it and the previous and next episode further out. Along the
//! bottom, the clock over the seek bar's left end, and the seek bar across the safe area. The
//! menus open as a sheet ([`Sheet`], drawn with [`crate::widgets::sheet`]): the settings menu's
//! tabs and rows, with the versions under General, or the chapters.
//!
//! The video runs edge to edge, under the display cutout and the gesture bar; the controls keep
//! to the safe area, inset as far on both sides so they stay centred on the picture
//! ([`safe_area`], from [`rune::Cx::safe_area`]'s insets).

use rune::{Cx, El, Tx, col, el, row, text};

use super::{GLYPH_ARROW_BACK, PlayerPage, SettingsTab, View, control_button, label_badge, seek_icons, speed_text};
use crate::app::State;
use crate::i18n::tr;
use crate::playback::{PlayOptions, SubtitleChoice, UiCommand};
use crate::theme::over_video;
use crate::theme::{Tokens, text as text_style};
use crate::widgets::media_row;
use crate::widgets::sheet;
use crate::widgets::text::timestamp;

/// Between the safe area's edge and the controls.
const PAD: f32 = 12.;
/// The bars' buttons, and the middle's: play/pause, the skips and the episodes.
const BUTTON: f32 = 44.;
const PLAY: f32 = 72.;
const SKIP: f32 = 56.;
const EPISODE: f32 = 48.;
/// How far from the middle the skips and the episodes sit, on a phone wide enough.
const SKIP_DX: f32 = 112.;
const EPISODE_DX: f32 = 212.;
/// The seek bar's row: tall enough for a finger, its track in the middle.
const SEEK_ROW: f32 = 40.;
/// The clock's row over the seek bar.
const CLOCK_ROW: f32 = 28.;
/// The prompt's distance above the safe area's bottom while the controls show: over the clock.
pub(super) const PROMPT_ABOVE: f32 = SEEK_ROW + CLOCK_ROW + 12.;
/// The up-next card's room inside, and its name's column beside the buttons: one row, low
/// enough to fit between the middle's buttons and the clock.
pub(super) const UP_NEXT_PAD: f32 = 8.;
pub(super) const UP_NEXT_NAME_W: f32 = 160.;

/// A phone's menu, open as a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sheet {
    /// The settings menu's tabs: audio, subtitles, and the speed and versions.
    Settings,
    Chapters,
}

/// Where the controls go in a window of `window` ([width, height]) with the safe-area insets
/// `insets` ([left, top, right, bottom] points, as [`rune::Cx::safe_area`] reports): the
/// larger of the two side insets on both sides, so the controls stay centred on the picture,
/// and [`PAD`] inside that. Returns [x, y, width, height].
pub(super) fn safe_rect(window: [f32; 2], insets: [f32; 4]) -> [f32; 4] {
    let [win_w, win_h] = window;
    let side = insets[0].max(insets[2]);
    let x = side + PAD;
    let right = win_w - side - PAD;
    let top = insets[1] + PAD;
    let bottom = win_h - insets[3] - PAD;
    [x, top, (right - x).max(0.), (bottom - top).max(0.)]
}

impl State {
    /// Opens `sheet`, or closes it when it's the one open (a phone top button).
    pub(crate) fn player_toggle_sheet(&mut self, sheet: Sheet) {
        if let Some(player) = self.player_page_mut() {
            player.sheet = if player.sheet == Some(sheet) { None } else { Some(sheet) };
            player.show_controls();
        }
    }

    pub(crate) fn player_set_sheet(&mut self, sheet: Option<Sheet>) {
        if let Some(player) = self.player_page_mut() {
            player.sheet = sheet;
        }
    }

    /// Opens the settings sheet on a tab (the cast phone's track rows).
    pub(crate) fn player_open_sheet_settings(&mut self, tab: SettingsTab) {
        if let Some(player) = self.player_page_mut() {
            player.settings_tab = tab;
            player.sheet = Some(Sheet::Settings);
            player.show_controls();
        }
    }

    pub(crate) fn player_open_sheet_chapters(&mut self) {
        if let Some(player) = self.player_page_mut() {
            player.sheet = Some(Sheet::Chapters);
            player.show_controls();
        }
    }

    /// Turns subtitles off, or back on: the track last turned off, else the default one (the
    /// phone's subtitles button).
    pub(crate) fn player_toggle_subtitles(&mut self, shown: Option<i32>, default: Option<i32>) {
        let choice = match shown {
            Some(index) => {
                if let Some(player) = self.player_page_mut() {
                    player.last_subtitle = Some(index);
                }
                SubtitleChoice::Off
            }
            None => match self.player_page().and_then(|p| p.last_subtitle).or(default) {
                Some(index) => SubtitleChoice::Stream(index),
                None => return,
            },
        };
        self.services_mut().change_subtitle(choice);
        if let Some(player) = self.player_page_mut() {
            player.show_controls();
        }
    }
}

impl PlayerPage {
    /// The controls over the video, in `safe` inside the whole window ([x, y, width, height]
    /// insets are the window's own): a veil over the picture, the top row, the middle buttons
    /// and the clock over the seek bar.
    pub(super) fn phone_controls(&self, view: &View, s: &State, cx: &mut Cx<State>, safe: [f32; 4]) -> El {
        let (win_w, win_h) = cx.window_size();
        let scale = s.text_scale(cx);
        let frame = col().key("phone-controls").absolute(0., 0.).w(win_w).h(win_h).child(
            el().key("phone-veil")
                .absolute(0., 0.)
                .w(win_w)
                .h(win_h)
                .fill(over_video::VEIL),
        );
        let top_band = el()
            .key("phone-top-band")
            .absolute(0., 0.)
            .w(win_w)
            .h(safe[1] + BUTTON + 32.)
            .gradient(over_video::SCRIM, over_video::CLEAR);
        let bottom_band = el()
            .key("phone-bottom-band")
            .absolute(0., win_h - (SEEK_ROW + CLOCK_ROW + 48.))
            .w(win_w)
            .h(SEEK_ROW + CLOCK_ROW + 48.)
            .gradient(over_video::CLEAR, over_video::SCRIM_STRONG);
        let middle = self.phone_middle(view, scale, safe, win_h);
        let bottom = self.phone_bottom(view, s, cx, safe);
        frame
            .child(top_band)
            .child(bottom_band)
            .child(self.phone_top(view, scale, safe))
            .child(middle)
            .child(bottom)
    }

    /// Back, the title and the episode line; at the right the chapters, subtitles and settings,
    /// and the SyncPlay and transcoding badges before them.
    fn phone_top(&self, view: &View, scale: f32, safe: [f32; 4]) -> El {
        let settings_open = self.sheet == Some(Sheet::Settings);
        let settings_tip = tr!("player-sheet-settings");
        let mut right = row().key("phone-top-right").gap(8.).center_y();
        for name in view.badges().iter().rev() {
            right = right.child(label_badge(name, scale));
        }
        if view.subtitles_button {
            let on = view.subtitle_shown.is_some();
            let tip = tr!("player-subtitles");
            let shown = view.subtitle_shown;
            let default = view.subtitle_default;
            right = right.child(
                control_button(
                    super::GLYPH_CLOSED_CAPTION,
                    BUTTON,
                    &tip,
                    Some(on),
                    &Tokens::DARK,
                    scale,
                )
                .on_press(move |s: &mut State| s.player_toggle_subtitles(shown, default)),
            );
        }
        if view.chapter_count >= 2 {
            let open = self.sheet == Some(Sheet::Chapters);
            let tip = tr!("player-chapters");
            right = right.child(
                control_button(super::GLYPH_VIEW_LIST, BUTTON, &tip, Some(open), &Tokens::DARK, scale)
                    .on_press(|s: &mut State| s.player_toggle_sheet(Sheet::Chapters)),
            );
        }
        right = right.child(
            control_button(
                super::GLYPH_TUNE,
                BUTTON,
                &settings_tip,
                Some(settings_open),
                &Tokens::DARK,
                scale,
            )
            .on_press(|s: &mut State| s.player_toggle_sheet(Sheet::Settings)),
        );
        let mut titles = col().key("phone-titles").gap(0.).child(
            text(view.title.clone())
                .key("phone-title")
                .font(text_style::style("lg", scale))
                .color(over_video::FOREGROUND)
                .truncate(),
        );
        if let Some(aside) = &view.title_aside {
            titles = titles.child(
                text(aside.clone())
                    .key("phone-title-aside")
                    .font(text_style::style("sm", scale))
                    .color(over_video::MUTED_FOREGROUND)
                    .truncate(),
            );
        }
        let back_tip = tr!("player-back");
        row()
            .key("phone-top")
            .absolute(safe[0], safe[1])
            .w(safe[2])
            .h(BUTTON)
            .gap(12.)
            .center_y()
            .child(
                control_button(GLYPH_ARROW_BACK, BUTTON, &back_tip, None, &Tokens::DARK, scale)
                    .on_press_tx(|s: &mut State, tx: &mut Tx| s.player_exit(tx)),
            )
            .child(titles)
            .child(el().grow(1.0))
            .child(right)
    }

    /// Play/pause in the middle, the skips beside it and the previous and next episode further
    /// out, closer in on a narrow screen.
    fn phone_middle(&self, view: &View, scale: f32, safe: [f32; 4], win_h: f32) -> El {
        let width = safe[2];
        let center_x = safe[0] + width / 2.;
        let center_y = win_h / 2.;
        let shrink = (width / 2. / (EPISODE_DX + EPISODE / 2. + 8.)).min(1.);
        let mut frame = el()
            .key("phone-middle")
            .absolute(0., 0.)
            .w(safe[2] + safe[0] * 2.)
            .h(win_h);
        let disc = el()
            .key("phone-play-disc")
            .absolute(center_x - PLAY / 2., center_y - PLAY / 2.)
            .size(PLAY, PLAY)
            .radius(PLAY / 2.)
            .fill(over_video::SURFACE_SUBTLE);
        frame = frame.child(disc);
        let (icon, tip) = if view.paused {
            (super::GLYPH_PLAY, tr!("player-play"))
        } else {
            (super::GLYPH_PAUSE, tr!("player-pause"))
        };
        frame = frame.child(
            control_button(icon, PLAY, &tip, None, &Tokens::DARK, scale)
                .absolute(center_x - PLAY / 2., center_y - PLAY / 2.)
                .on_press(|s: &mut State| s.player_toggle_pause()),
        );
        let seconds = view.seek_step;
        let (back_icon, forward_icon) = seek_icons(seconds);
        for (side, icon, tip, by) in [
            (
                -1.0f32,
                back_icon,
                tr!("player-back-seconds", seconds = seconds),
                -seconds,
            ),
            (
                1.0f32,
                forward_icon,
                tr!("player-forward-seconds", seconds = seconds),
                seconds,
            ),
        ] {
            let at = center_x + side * SKIP_DX * shrink;
            frame = frame.child(
                control_button(icon, SKIP, &tip, None, &Tokens::DARK, scale)
                    .absolute(at - SKIP / 2., center_y - SKIP / 2.)
                    .on_press(move |s: &mut State| s.player_seek_by(by)),
            );
        }
        if let Some(tip) = &view.previous_tip {
            let at = center_x - EPISODE_DX * shrink;
            frame = frame.child(
                control_button(super::GLYPH_SKIP_PREVIOUS, EPISODE, tip, None, &Tokens::DARK, scale)
                    .absolute(at - EPISODE / 2., center_y - EPISODE / 2.)
                    .on_press(|s: &mut State| s.player_play_previous()),
            );
        }
        if let Some(tip) = &view.next_tip {
            let at = center_x + EPISODE_DX * shrink;
            frame = frame.child(
                control_button(super::GLYPH_SKIP_NEXT, EPISODE, tip, None, &Tokens::DARK, scale)
                    .absolute(at - EPISODE / 2., center_y - EPISODE / 2.)
                    .on_press(|s: &mut State| s.player_play_next()),
            );
        }
        frame
    }

    /// The clock (played and total, or what's left; a tap switches them) with the speed when
    /// it isn't 1x, over the seek bar.
    fn phone_bottom(&self, view: &View, s: &State, cx: &mut Cx<State>, safe: [f32; 4]) -> El {
        let scale = s.text_scale(cx);
        let mut clock_row = row()
            .key("phone-clock-row")
            .w_full()
            .h(CLOCK_ROW)
            .gap(8.)
            .center_y()
            .child(
                text(view.time.clone())
                    .key("phone-clock")
                    .role("button")
                    .font(text_style::style("sm", scale))
                    .color(over_video::FOREGROUND)
                    .on_press(|st: &mut State| st.player_toggle_remaining()),
            );
        if (view.speed - 1.).abs() > 1e-6 {
            clock_row = clock_row.child(label_badge(&speed_text(view.speed), scale));
        }
        let seek = self.seek_bar_el(view, s, cx, 0., safe[2], CLOCK_ROW, SEEK_ROW);
        col()
            .key("phone-bottom")
            .absolute(safe[0], safe[1] + safe[3] - SEEK_ROW - CLOCK_ROW)
            .w(safe[2])
            .child(clock_row)
            .child(seek)
    }

    /// The open sheet: the settings (tabs at the top, rows, versions under General) or the
    /// chapters, drawn as a bottom sheet over the dimmed picture. A tap beside it, or Back,
    /// closes it.
    pub(super) fn phone_sheet(&self, view: &View, s: &State, cx: &mut Cx<State>) -> El {
        let Some(sheet) = self.sheet else {
            return el().key("phone-sheet-none");
        };
        let scale = s.text_scale(cx);
        let tokens = &Tokens::DARK;
        let (title, content) = match sheet {
            Sheet::Settings => {
                let title = match &view.settings {
                    Some(menu) => {
                        let tab = menu.tab(self.settings_tab);
                        tab.label()
                    }
                    None => tr!("player-sheet-settings"),
                };
                let body = match &view.settings {
                    Some(menu) => {
                        let tab = menu.tab(self.settings_tab);
                        let mut body = col()
                            .key("phone-settings-sheet")
                            .w_full()
                            .gap(0.)
                            .child(self.settings_tabs_el(menu, scale))
                            .child(el().h(8.))
                            .child(self.settings_body_el(menu, tab, false, tokens, scale, s, cx));
                        if tab == SettingsTab::General && view.versions.len() >= 2 {
                            body = body.child(self.versions_el(view, tokens, scale));
                        }
                        body
                    }
                    None => el().key("phone-settings-none"),
                };
                (title, body)
            }
            Sheet::Chapters => (tr!("player-chapters"), self.chapters_el(view, s, cx)),
        };
        let scrolled = el()
            .key("phone-sheet-scroll")
            .w_full()
            .max_h(cx.window_size().1 * 0.85)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(content);
        sheet::sheet(
            Some(&title),
            None,
            tokens,
            scale,
            scrolled,
            |st: &mut State| st.player_set_sheet(None),
            s,
            cx,
        )
    }

    /// The versions under the General tab, the playing one ticked.
    fn versions_el(&self, view: &View, tokens: &Tokens, scale: f32) -> El {
        let mut list = col()
            .key("phone-versions")
            .w_full()
            .gap(0.)
            .child(el().h(8.))
            .child(crate::widgets::popup::separator(16., over_video::MENU_BORDER))
            .child(el().h(8.))
            .child(
                text(tr!("player-version").to_uppercase())
                    .key("phone-versions-label")
                    .font(text_style::style("xs", scale))
                    .color(over_video::MUTED_FOREGROUND),
            );
        for version in &view.versions {
            let id = version.id.clone();
            let current = version.id == view.source_id;
            let mut row_el = row()
                .key("phone-version-row")
                .role("menuitem")
                .label(version.name.clone())
                .w_full()
                .h(34. * scale)
                .px(10.)
                .gap(10.)
                .center_y()
                .child(
                    text(version.name.clone())
                        .key("phone-version-name")
                        .grow(1.0)
                        .shrink()
                        .truncate_fade()
                        .font(text_style::style("sm", scale))
                        .color(if current { over_video::BRAND } else { tokens.ink }),
                );
            if current {
                row_el = row_el.child(
                    text("\u{e5ca}")
                        .key("phone-version-check")
                        .font(text_style::icon_at(18. * scale, true))
                        .color(tokens.ink),
                );
            }
            if !current {
                row_el = row_el.on_press(move |st: &mut State| {
                    st.services_mut().reload(PlayOptions {
                        media_source_id: Some(id.clone()),
                        ..Default::default()
                    });
                    st.player_set_sheet(None);
                });
            }
            list = list.child(row_el);
        }
        list
    }

    /// The chapters as the desktop's menu has them: each one's image, name and start, the
    /// current one tinted.
    pub(super) fn chapters_el(&self, view: &View, s: &State, cx: &mut Cx<State>) -> El {
        let Some(menu) = &view.chapters else {
            return el().key("phone-chapters-none");
        };
        let mut list = col().key("phone-chapters").w_full().gap(2.);
        for chapter in &menu.rows {
            let name = chapter
                .name
                .clone()
                .unwrap_or_else(|| tr!("player-chapter-number", number = ((chapter.index + 1) as i32)));
            let start = timestamp(chapter.start);
            let current = menu.current == Some(chapter.index);
            let at = chapter.start;
            list = list.child(media_row::chapter(
                chapter_request(menu, chapter).as_ref(),
                &name,
                &start,
                current,
                super::chapter_colours(),
                move |st: &mut State| {
                    st.services_mut().control(UiCommand::SeekTo(at));
                    st.player_set_sheet(None);
                    st.player_close_chapters();
                },
                s,
                cx,
            ));
        }
        list
    }
}

/// A chapter row's image request (its extracted thumbnail at twice the drawn width).
pub(super) fn chapter_request(
    menu: &super::ChaptersMenu,
    chapter: &crate::markers::Chapter,
) -> Option<jellyfin::ImageRequest> {
    chapter.image_tag.as_ref().map(|tag| jellyfin::ImageRequest {
        index: Some(chapter.index as u32),
        ..jellyfin::ImageRequest::new(&menu.item_id, jellyfin::models::ImageType::Chapter, Some(tag.clone()))
            .fill_width((media_row::CHAPTER_THUMB_W * 2.) as u32)
    })
}
