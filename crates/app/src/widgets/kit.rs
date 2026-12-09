//! rune-kit's Kit, built from tabbyfin's tokens.
//!
//! The generic controls (buttons first; switches, fields, selects, menus and dialogs
//! follow) are rune-kit components built on this `Kit`. Everything Jellyfin-shaped (hero,
//! cards, shelves, the mascot, video) stays hand-drawn in its own module.
//!
//! The mapping starts from `Kit::from_palette` seeded with our surface/ink/brand, then
//! overrides the slots components actually read with the exact token colours, so the kit
//! controls wear the tabbyfin look — plum surfaces, brand submits, brand focus rings —
//! rather than the seed-derived approximation. Text sizes are retargeted onto tabbyfin's
//! scale (base 16) times the user's text scale, and button metrics onto the cozy 42pt
//! height every button here uses.

use rune::{Color, Family, TextStyle};
use rune_kit::{
    ButtonMetrics, BySize, FieldMetrics, Kit, PaletteSeed, PopupRowMetrics, Radius, StateColors, SwitchLook,
    SwitchMetrics,
};

use crate::theme::Tokens;
use crate::widgets::button::COZY_HEIGHT;

const WHITE: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

/// A state banner's colours (danger/warning/...): the token as ink, washed into its
/// ground and border so a tinted surface reads at either theme.
fn state_colours(colour: Color) -> StateColors {
    StateColors {
        bg: colour.alpha(0.15),
        fg: colour,
        icon: colour,
        border: colour.alpha(0.5),
    }
}

/// Resizes a kit text style onto tabbyfin's scale, keeping its line-height ratio.
fn retarget(style: &mut TextStyle, size: f32) {
    if style.line_height > 0.0 && style.size > 0.0 {
        style.line_height *= size / style.size;
    }
    style.size = size;
}

/// The kit for these tokens at this text scale.
pub fn kit(tokens: &Tokens, scale: f32) -> Kit {
    let mut k = Kit::from_palette(PaletteSeed {
        bg: tokens.surface,
        fg: tokens.ink,
        accent: tokens.brand,
    });
    {
        let c = &mut k.c;
        c.page = tokens.backdrop_top;
        c.bg_base = tokens.backdrop_top;
        c.bg_deep = tokens.backdrop_bottom;
        c.layer_01 = tokens.surface;
        c.layer_02 = tokens.surface;
        c.layer_03 = tokens.inset_hover;
        c.layer_04 = tokens.inset_hover;
        c.bg_inverse = tokens.ink;
        c.bg_contrast = tokens.ink;
        c.bg_button_neutral = tokens.inset;
        // Submit is monochrome in the kit's own derivation (fill = fg); tabbyfin's main
        // action is the brand purple, so the contrast slots carry the brand instead.
        c.bg_icon_button_contrast = tokens.brand;
        c.bg_accent = tokens.brand;
        c.submit_highlight = tokens.brand_hover.alpha(0.35);
        c.submit_hover = WHITE.alpha(0.10);
        c.submit_fg = tokens.brand_foreground;
        c.submit_icon = tokens.brand_foreground;
        c.text_base = tokens.ink;
        c.text_muted = tokens.ink_muted;
        c.text_faint = tokens.ink_muted.alpha(0.7);
        c.text_inverse = tokens.backdrop_top;
        c.text_contrast = tokens.backdrop_top;
        c.text_accent = tokens.brand;
        c.icon_base = tokens.ink;
        c.icon_muted = tokens.ink_muted;
        c.icon_faint = tokens.ink_muted.alpha(0.7);
        c.icon_inverse = tokens.backdrop_top;
        c.icon_contrast = tokens.backdrop_top;
        c.icon_accent = tokens.brand;
        c.border_muted = tokens.surface_border.alpha(0.6);
        c.border_base = tokens.surface_border;
        c.border_strong = tokens.ink_muted.alpha(0.45);
        c.border_focus = tokens.brand;
        c.hover = tokens.ink.alpha(0.08);
        c.pressed = tokens.ink.alpha(0.16);
        c.contrast_hover = tokens.backdrop_top.alpha(0.10);
        c.contrast_pressed = tokens.backdrop_top.alpha(0.18);
        c.scrim = tokens.scrim;
        c.knob = tokens.ink_muted;
        c.knob_on = tokens.brand_foreground;
        c.success = state_colours(tokens.success);
        c.warning = state_colours(tokens.warning);
        c.info = state_colours(tokens.info);
        // The danger slots do double duty: deleting buttons fill with
        // `danger_action` (their label ink is forced back to
        // `danger_action_foreground` in button::danger), while danger menu rows
        // and notices read `fg` on a surface, where it must be the plain error
        // red. So `fg`/`icon` are the red and the button re-inks its label.
        c.danger = StateColors {
            bg: tokens.danger_action,
            fg: tokens.danger,
            icon: tokens.danger,
            border: tokens.danger_action,
        };
        // The older ("standard" appearance) role names, mapped onto the same tokens.
        c.surface_base = tokens.surface;
        c.surface_weak = tokens.inset;
        c.surface_hover = tokens.inset_hover;
        c.surface_raised = tokens.surface;
        c.surface_raised_base = tokens.surface;
        c.surface_raised_hover = tokens.inset_hover;
        c.surface_float = tokens.surface;
        c.surface_disabled = tokens.inset;
        c.border_weak = tokens.surface_border.alpha(0.5);
        c.border_hover = tokens.surface_border;
        c.border_active = tokens.brand;
        c.border_disabled = tokens.surface_border.alpha(0.4);
        c.text_strong = tokens.ink;
        c.text_weak = tokens.ink_muted;
        c.text_invert_strong = tokens.backdrop_top;
        c.icon_weaker = tokens.ink_muted.alpha(0.6);
        c.std_border = tokens.surface_border;
        c.std_icon = tokens.ink_muted;
        c.std_icon_invert = tokens.backdrop_top;
        c.std_icon_strong = tokens.ink;
        c.std_text = tokens.ink;
    }
    k.radius = Radius {
        xs: 4.0,
        sm: tokens.radius_control * 0.66,
        md: tokens.radius_control,
        lg: tokens.radius_lg,
        xl: tokens.radius_surface,
    };
    // Type: tabbyfin's sizes (base 16, sm 14, xs 12, mono 13) at the user's scale.
    retarget(&mut k.ty.ui, 16.0 * scale);
    retarget(&mut k.ty.ui_medium, 16.0 * scale);
    retarget(&mut k.ty.ui_compact, 14.0 * scale);
    retarget(&mut k.ty.small, 12.0 * scale);
    retarget(&mut k.ty.small_medium, 12.0 * scale);
    retarget(&mut k.ty.body, 16.0 * scale);
    retarget(&mut k.ty.body_medium, 16.0 * scale);
    retarget(&mut k.ty.text_small, 12.0 * scale);
    retarget(&mut k.ty.text_small_medium, 12.0 * scale);
    retarget(&mut k.ty.text_xsmall, 12.0 * scale);
    retarget(&mut k.ty.text_xsmall_medium, 12.0 * scale);
    retarget(&mut k.ty.mono, 13.0 * scale);
    k.ty.mono.family = Family::Mono;
    // Every button size is the one cozy button this design has.
    let m = || ButtonMetrics {
        height: COZY_HEIGHT,
        padding_x: 20.0,
        radius: tokens.radius_control,
        icon: 20.0,
    };
    // The switch track Settings' rows draw: 44x24 with an 18pt round knob, flat-filled
    // with a 1pt outline (surface_border off, brand on).
    let mut small_switch = SwitchMetrics::NS_SWITCH;
    small_switch.small = SwitchMetrics {
        track_width: 44.0,
        track_height: 24.0,
        knob_width: 18.0,
        knob_height: 18.0,
        inset: 3.0,
    };
    k.metrics.switch = Some(small_switch);
    k.metrics.switch_look = Some(SwitchLook {
        sheen: false,
        knob_depth: false,
        track_border: 1.0,
        track_border_off: tokens.surface_border,
        track_border_on: tokens.brand,
    });
    // Popup rows (menus and the select listbox) at our old 34pt row height.
    let mut pr = PopupRowMetrics::kit(&k);
    pr.height = 34.0 * scale;
    k.metrics.popup_row = Some(pr);
    // The field box our single-line fields drew: the cozy 42 height, 12 insets, and a
    // 2pt focus outline just inside the edge.
    let mut fm = FieldMetrics::kit(&k);
    fm.height = COZY_HEIGHT;
    fm.large_height = COZY_HEIGHT;
    fm.padding_x = 12.0;
    fm.focus_width = 2.0;
    fm.focus_offset = -2.0;
    k.metrics.field = Some(fm);
    k.metrics.button = Some(BySize {
        mini: m(),
        small: m(),
        regular: m(),
        large: m(),
        extra_large: m(),
    });
    k
}
