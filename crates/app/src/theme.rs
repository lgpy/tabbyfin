//! The app's look: the theme tokens, dark, light or the system's theme, text size, zoom,
//! animations, and the colours over video (`over_video`).
//!
//! The tokens ([`Tokens`]) are the app's palette (`docs/DESIGN.md`), one set per theme: colours
//! (authored here in OKLCH, Rune's colour space, converted from the original sRGB values),
//! radii and spacing come from them alone, and widgets read them instead of literals. The
//! player is the exception: it stays dark whatever the theme, and draws with [`over_video`].
//!
//! The text-style table ([`text`]) is the app's own scale (`text_xs` … `text_2xl`): it's what
//! the text-size setting scales, and what widgets name instead of adding steps to a body size.
//! Fixed layout sizes (the item page's 40-point title, the letter bar's 11, the action icons'
//! 24) stay fixed: the setting makes text bigger, not the layout.
//!
//! Zoom is the app's own stepped levels, saved in the config; the root view applies the level
//! with `Cx::zoom`. The system colour scheme is Rune's to follow (`ColorScheme::System` reads
//! the platform's, on every OS).

use rune::{Color, ColorScheme};

use crate::config::{Config, ThemePreference};

/// Text sizes the settings offer, in percent.
pub const TEXT_SIZES: [u16; 5] = [90, 100, 115, 130, 150];

/// The zoom levels the zoom keys step through, 1.0 being 100 %.
const ZOOM_LEVELS: [f32; 10] = [0.67, 0.75, 0.8, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2.];

/// The colour scheme the config asks for, handed to Rune at launch and on change.
pub fn color_scheme(config: &Config) -> ColorScheme {
    match config.theme {
        ThemePreference::System => ColorScheme::System,
        ThemePreference::Light => ColorScheme::Light,
        ThemePreference::Dark => ColorScheme::Dark,
    }
}

/// The zoom a config asks for, snapped to a level.
pub fn zoom(config: &Config) -> f32 {
    config.ui_zoom.map_or(1., snap)
}

/// One step up (`direction` 1) or down (-1) through the zoom levels from `current`, saved as
/// `ui_zoom` for the next launch. Returns the zoom now in effect (unchanged at either end).
pub fn step_zoom(current: f32, direction: i32) -> f32 {
    let index = ZOOM_LEVELS.iter().position(|level| *level == current).unwrap_or(4) as i32;
    let next = (index + direction).clamp(0, ZOOM_LEVELS.len() as i32 - 1) as usize;
    choose_zoom(current, ZOOM_LEVELS[next])
}

/// Back to 100 %, from `current`.
pub fn reset_zoom(current: f32) -> f32 {
    choose_zoom(current, 1.)
}

/// Sets the UI zoom and remembers it in the config.
fn choose_zoom(current: f32, zoom: f32) -> f32 {
    if current == zoom {
        return zoom;
    }
    let mut config = Config::load();
    config.ui_zoom = (zoom != 1.).then_some(zoom);
    if let Err(err) = config.save() {
        tracing::warn!("couldn't save the zoom: {err}");
    }
    zoom
}

/// The level nearest a saved zoom, so stepping from it lands on the levels.
fn snap(zoom: f32) -> f32 {
    ZOOM_LEVELS
        .into_iter()
        .min_by(|a, b| (a - zoom).abs().total_cmp(&(b - zoom).abs()))
        .unwrap_or(1.)
}

/// The text size factor for a setting: the chosen percentage, or the system's (`system`, from
/// the view's `Cx::system_text_scale`).
pub fn text_scale(setting: Option<u16>, system: f32) -> f32 {
    let scale = match setting {
        Some(percent) => f32::from(percent) / 100.,
        None => system,
    };
    scale.clamp(0.75, 2.)
}

/// Whether animations are on: the config's choice, defaulting on. (The system reduced-motion
/// preference is combined in by the root view.)
pub fn animations(config: &Config) -> bool {
    config.animations.unwrap_or(true)
}

/// The app's text styles, in points at 100 %: `text_xs` (12), `text_sm` (14), `text_base`
/// (16), `text_lg` (18), `text_xl` (20) and `text_2xl` (24), plus the monospace size. Widgets
/// name the size they want instead of adding points to a body size. The families are the
/// bundled Inter (the sans slot) and IBM Plex Mono, registered in `lib.rs`; icons are the
/// bundled Material Symbols fonts, named in [`icon`] and [`icon_filled`].
pub mod text {
    use rune::tok::type_;
    use rune::{Family, TextStyle};

    /// `text_xs`: card subtitles, tags, the smallest hints.
    pub const XS: f32 = 12.;
    /// `text_sm`: card titles, menu and button labels, the muted lines under a page's title.
    pub const SM: f32 = 14.;
    /// `text_base`: an episode card's title, the synopsis, inline icons.
    pub const BASE: f32 = 16.;
    /// `text_lg`: shelf and page headings.
    pub const LG: f32 = 18.;
    /// `text_xl`.
    pub const XL: f32 = 20.;
    /// `text_2xl`: the sign-in title, a person card's initials.
    pub const XXL: f32 = 24.;
    /// The monospace size.
    pub const MONO: f32 = 13.;

    /// The named sizes the table offers, with their 100 % point sizes.
    pub const NAMED: [(&str, f32); 6] = [
        ("xs", XS),
        ("sm", SM),
        ("base", BASE),
        ("lg", LG),
        ("xl", XL),
        ("2xl", XXL),
    ];

    fn sized(base: f32, scale: f32) -> TextStyle {
        let mut style = type_::BODY;
        style.size = base * scale;
        style
    }

    /// The named style (`"xs"` … `"2xl"`) at `scale`, falling back to `sm` for an unknown name.
    pub fn style(name: &str, scale: f32) -> TextStyle {
        let base = NAMED.iter().find(|(n, _)| *n == name).map_or(SM, |(_, size)| *size);
        sized(base, scale)
    }

    /// The monospace style at `scale`.
    pub fn mono(scale: f32) -> TextStyle {
        let mut style = sized(MONO, scale);
        style.family = Family::Mono;
        style
    }

    /// An icon at a fixed point size (the action icons' 24, which don't follow the text-size
    /// setting), filled or outlined by `filled`.
    pub fn icon_at(size: f32, filled: bool) -> TextStyle {
        let mut style = sized(size, 1.);
        style.family = Family::Named(if filled {
            "Material Symbols Rounded Filled"
        } else {
            "Material Symbols Rounded"
        });
        style
    }
}

/// The app's palette, one set per theme. Colours are Rune `Color`s (linear sRGB, straight
/// alpha), authored in OKLCH converted from the original sRGB hex values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,

    /// Text selected with the pointer, in a field.
    pub selection: Color,

    /// Errors: a failed toast, an error line.
    pub danger: Color,
    /// A watched tick.
    pub success: Color,
    pub warning: Color,
    pub info: Color,
    /// The base red, which is the favorite heart (`danger` is the error red).
    pub red: Color,

    /// The radius of cards, dialogs and popups.
    pub radius_lg: f32,

    /// The window's background, a gradient from the top colour to the bottom one.
    pub backdrop_top: Color,
    pub backdrop_bottom: Color,
    /// The light pooled behind the mascot, at its brightest: lavender with its peak alpha.
    pub glow: Color,
    /// A panel raised off the backdrop, its outline and the shadow under it.
    pub surface: Color,
    pub surface_border: Color,
    pub surface_shadow: Color,
    /// Sunk into a surface: text fields and list rows.
    pub inset: Color,
    pub inset_hover: Color,
    /// Text on the surfaces, and the quieter lines under it.
    pub ink: Color,
    pub ink_muted: Color,
    /// The mascot's lavender as the main action's colour, and the text on it.
    pub brand: Color,
    pub brand_hover: Color,
    pub brand_foreground: Color,
    /// A main action that deletes something (a confirmation's *Delete*), and the text on it:
    /// deeper than `danger` in light so white text on it passes AA, lighter in dark with dark
    /// text, as `brand` is.
    pub danger_action: Color,
    pub danger_action_hover: Color,
    pub danger_action_foreground: Color,
    /// The page under a dialog: the theme's darkest plum, see-through.
    pub scrim: Color,
    /// The pastel circles behind an account's initial, picked by its name, and the initial's
    /// colour.
    pub avatars: [Color; 5],
    pub avatar_foreground: Color,
    /// The radius of a panel, and of the controls on it.
    pub radius_surface: f32,
    pub radius_control: f32,
}

/// Behind an account's initial: the mascot's lavender and periwinkle, the question mark's pink,
/// a mint and a peach. Pastels read on both themes, so the two share them.
const AVATARS: [Color; 5] = [
    Color {
        r: 0.54572,
        g: 0.30499,
        b: 0.79910,
        a: 1.0,
    },
    Color {
        r: 0.32314,
        g: 0.27050,
        b: 0.81485,
        a: 1.0,
    },
    Color {
        r: 0.83880,
        g: 0.32314,
        b: 0.43415,
        a: 1.0,
    },
    Color {
        r: 0.27468,
        g: 0.65141,
        b: 0.46778,
        a: 1.0,
    },
    Color {
        r: 0.88792,
        g: 0.45641,
        b: 0.26225,
        a: 1.0,
    },
];

impl Tokens {
    /// The tokens for a theme: the dark set over a dark window, the light set otherwise. The
    /// player forces the dark set over the picture, so its widgets get these too.
    pub fn of(dark: bool) -> Self {
        if dark { Self::DARK } else { Self::LIGHT }
    }

    /// The light theme ("a pale lilac morning").
    pub const LIGHT: Self = Self {
        dark: false,
        selection: Color {
            r: 0.09084,
            g: 0.35153,
            b: 0.97345,
            a: 1.0,
        },
        danger: Color {
            r: 0.86316,
            g: 0.05781,
            b: 0.05781,
            a: 1.0,
        },
        success: Color {
            r: 0.01600,
            g: 0.55834,
            b: 0.11193,
            a: 1.0,
        },
        warning: Color {
            r: 0.82279,
            g: 0.45079,
            b: 0.00243,
            a: 1.0,
        },
        info: Color {
            r: 0.00182,
            g: 0.46778,
            b: 0.65837,
            a: 1.0,
        },
        red: Color {
            r: 0.71569,
            g: 0.01938,
            b: 0.01938,
            a: 1.0,
        },
        radius_lg: 12.,
        backdrop_top: Color {
            r: 0.97345,
            g: 0.95597,
            b: 1.00000,
            a: 1.0,
        },
        backdrop_bottom: Color {
            r: 0.85499,
            g: 0.79130,
            b: 0.95597,
            a: 1.0,
        },
        glow: Color {
            r: 0.54572,
            g: 0.30499,
            b: 0.79910,
            a: 0.38,
        },
        surface: Color {
            r: 1.00000,
            g: 1.00000,
            b: 1.00000,
            a: 1.0,
        },
        surface_border: Color {
            r: 0.80695,
            g: 0.74540,
            b: 0.90466,
            a: 1.0,
        },
        surface_shadow: Color {
            r: 0.00518,
            g: 0.00000,
            b: 0.02956,
            a: 0.102,
        },
        inset: Color {
            r: 0.93869,
            g: 0.91310,
            b: 0.97345,
            a: 1.0,
        },
        inset_hover: Color {
            r: 0.87137,
            g: 0.82279,
            b: 0.94731,
            a: 1.0,
        },
        ink: Color {
            r: 0.01370,
            g: 0.00913,
            b: 0.02416,
            a: 1.0,
        },
        ink_muted: Color {
            r: 0.11697,
            g: 0.09531,
            b: 0.16203,
            a: 1.0,
        },
        brand: Color {
            r: 0.19807,
            g: 0.07819,
            b: 0.43415,
            a: 1.0,
        },
        brand_hover: Color {
            r: 0.14413,
            g: 0.05448,
            b: 0.34191,
            a: 1.0,
        },
        brand_foreground: Color::WHITE,
        danger_action: Color {
            r: 0.71569,
            g: 0.01938,
            b: 0.01938,
            a: 1.0,
        },
        danger_action_hover: Color {
            r: 0.48515,
            g: 0.01161,
            b: 0.01161,
            a: 1.0,
        },
        danger_action_foreground: Color::WHITE,
        scrim: Color {
            r: 0.01370,
            g: 0.00913,
            b: 0.02416,
            a: 0.302,
        },
        avatars: AVATARS,
        avatar_foreground: Color {
            r: 0.01229,
            g: 0.00605,
            b: 0.02956,
            a: 1.0,
        },
        radius_surface: 22.,
        radius_control: 12.,
    };

    /// The dark theme ("a nightlight").
    pub const DARK: Self = Self {
        dark: true,
        selection: Color {
            r: 0.01229,
            g: 0.07619,
            b: 0.68669,
            a: 1.0,
        },
        danger: Color {
            r: 0.93869,
            g: 0.16513,
            b: 0.16513,
            a: 1.0,
        },
        success: Color {
            r: 0.06848,
            g: 0.73046,
            b: 0.21586,
            a: 1.0,
        },
        warning: Color {
            r: 0.95597,
            g: 0.60383,
            b: 0.00750,
            a: 1.0,
        },
        info: Color {
            r: 0.01600,
            g: 0.65141,
            b: 0.85499,
            a: 1.0,
        },
        red: Color {
            r: 0.93869,
            g: 0.16513,
            b: 0.16513,
            a: 1.0,
        },
        radius_lg: 12.,
        backdrop_top: Color {
            r: 0.00439,
            g: 0.00335,
            b: 0.00802,
            a: 1.0,
        },
        backdrop_bottom: Color {
            r: 0.01229,
            g: 0.00802,
            b: 0.03310,
            a: 1.0,
        },
        glow: Color {
            r: 0.54572,
            g: 0.30499,
            b: 0.79910,
            a: 0.302,
        },
        surface: Color {
            r: 0.01033,
            g: 0.00750,
            b: 0.01938,
            a: 1.0,
        },
        surface_border: Color {
            r: 0.02519,
            g: 0.01764,
            b: 0.05127,
            a: 1.0,
        },
        surface_shadow: Color {
            r: 0.00000,
            g: 0.00000,
            b: 0.00000,
            a: 0.431,
        },
        inset: Color {
            r: 0.00605,
            g: 0.00439,
            b: 0.01096,
            a: 1.0,
        },
        inset_hover: Color {
            r: 0.01600,
            g: 0.01096,
            b: 0.03071,
            a: 1.0,
        },
        ink: Color {
            r: 0.90466,
            g: 0.87137,
            b: 0.95597,
            a: 1.0,
        },
        ink_muted: Color {
            r: 0.39157,
            g: 0.34670,
            b: 0.49693,
            a: 1.0,
        },
        brand: Color {
            r: 0.54572,
            g: 0.30499,
            b: 0.79910,
            a: 1.0,
        },
        brand_hover: Color {
            r: 0.64448,
            g: 0.41789,
            b: 0.87137,
            a: 1.0,
        },
        brand_foreground: Color {
            r: 0.01229,
            g: 0.00605,
            b: 0.02956,
            a: 1.0,
        },
        danger_action: Color {
            r: 0.93869,
            g: 0.16513,
            b: 0.16513,
            a: 1.0,
        },
        danger_action_hover: Color {
            r: 0.97345,
            g: 0.37626,
            b: 0.37626,
            a: 1.0,
        },
        danger_action_foreground: Color {
            r: 0.01229,
            g: 0.00605,
            b: 0.02956,
            a: 1.0,
        },
        scrim: Color {
            r: 0.00439,
            g: 0.00335,
            b: 0.00802,
            a: 0.6,
        },
        avatars: AVATARS,
        avatar_foreground: Color {
            r: 0.01229,
            g: 0.00605,
            b: 0.02956,
            a: 1.0,
        },
        radius_surface: 22.,
        radius_control: 12.,
    };
}

/// The spacing scale, in points. It's the same in both themes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space {
    pub xxs: f32,
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    pub xxl: f32,
}

/// The app's spacing tokens.
pub const SPACE: Space = Space {
    xxs: 2.,
    xs: 4.,
    sm: 8.,
    md: 12.,
    lg: 16.,
    xl: 24.,
    xxl: 32.,
};

/// Colours over the picture: the player stays dark whatever the theme, and draws with these
/// (the dark tokens, plus washes of the backdrop's top end).
pub mod over_video {
    use rune::Color;

    use super::Tokens;

    /// The dark backdrop's top end, which every wash over the picture is a shade of.
    const NIGHT: (f32, f32, f32) = (0.00439, 0.00335, 0.00802);

    /// `NIGHT` at `alpha` (0…1).
    const fn night(alpha: f32) -> Color {
        Color {
            r: NIGHT.0,
            g: NIGHT.1,
            b: NIGHT.2,
            a: alpha,
        }
    }

    /// A menu's surface over the video: the settings menu, the up-next card, a prompt.
    pub const MENU: Color = Tokens::DARK.surface;

    /// A menu's outline.
    pub const MENU_BORDER: Color = Tokens::DARK.surface_border;

    /// Text and icons in the menus.
    pub const MENU_INK: Color = Tokens::DARK.ink;

    /// A menu row's highlight, and the tracks of the speed and stepper controls.
    pub const MENU_INSET: Color = Tokens::DARK.inset_hover;

    /// The chosen settings tab, and a speed or stepper track under the pointer.
    pub const MENU_INSET_HOVER: Color = Tokens::DARK.surface_border;

    /// The settings menu's tab track, sunk into the menu, with the chosen tab in
    /// [`MENU_INSET_HOVER`] on it.
    pub const TAB_TRACK: Color = Tokens::DARK.inset;

    /// The player's one accent, the dark theme's `brand` whichever theme is chosen: the seek
    /// bar's played part, the chosen track, speed and chapter, and a prompt's main button.
    pub const BRAND: Color = Tokens::DARK.brand;

    pub const BRAND_HOVER: Color = Tokens::DARK.brand_hover;

    /// `BRAND_FOREGROUND` at 20 %: the open part of a ring on a `BRAND` fill (the skip button's).
    pub const BRAND_TRACK: Color = Color {
        r: 0.01298,
        g: 0.00700,
        b: 0.03190,
        a: 0.2,
    };

    /// The volume slider's fill past 100%, a warning that the sound is boosted: the dark
    /// theme's `warning` amber.
    pub const BOOST: Color = Tokens::DARK.warning;

    /// Text and icons on [`BRAND`].
    pub const BRAND_FOREGROUND: Color = Tokens::DARK.brand_foreground;

    /// A menu row under the pointer, as a popup's row hovers anywhere else.
    pub const ROW_HOVER: Color = MENU_INSET;

    /// A round button's circle over the video, under the pointer or while its menu is open, and
    /// a quiet pill's hover: white at 16 %, a lift on dark and bright pictures alike.
    pub const ROUND_HOVER: Color = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.161,
    };

    /// A quiet pill's outline: white at 20 %.
    pub const QUIET_OUTLINE: Color = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.200,
    };

    /// Behind the picture, and its letterbox bars: black, as the film's own bars are.
    pub const BACKDROP: Color = Color::BLACK;

    /// Where the top bar's gradient starts (it fades to [`CLEAR`]).
    pub const SCRIM: Color = night(0.702);

    /// Where the control bar's gradient starts, a little darker for the seek bar's sake.
    pub const SCRIM_STRONG: Color = night(0.800);

    pub const CLEAR: Color = night(0.0);
    /// Over the whole picture while a phone's controls show, so the ones in the middle read on
    /// a bright frame.
    pub const VEIL: Color = night(0.251);
    /// Cards and labels floating on the picture: the up-next card, the seek preview's time.
    pub const SURFACE: Color = night(0.800);

    /// Small labels in the bars (Transcoding, the speed).
    pub const SURFACE_SUBTLE: Color = night(0.502);

    /// Text and icons on the picture.
    pub const FOREGROUND: Color = Tokens::DARK.ink;

    /// Secondary text on the picture and in the menus.
    pub const MUTED_FOREGROUND: Color = Tokens::DARK.ink_muted;

    /// Chapter marks on the seek bar and the preview's outline: white at 60 %.
    pub const MARK: Color = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.600,
    };

    /// The unfilled part of the seek and volume sliders: white at 20 %, the slider bar
    /// behind its fill.
    pub const SEEK_TRACK: Color = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.200,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_snap_and_clamp() {
        // `step_zoom`/`reset_zoom` save to the config file, so they aren't exercised here;
        // the snapping they step from is `zoom`'s.
        assert_eq!(zoom(&Config::default()), 1.);
        assert_eq!(snap(1.06), 1.1);
        assert_eq!(snap(0.5), 0.67);
    }

    #[test]
    fn text_scale_clamps() {
        assert_eq!(text_scale(Some(90), 1.), 0.9);
        assert_eq!(text_scale(None, 3.), 2.);
        assert_eq!(text_scale(None, 0.5), 0.75);
    }

    #[test]
    fn over_video_is_the_dark_theme() {
        assert_eq!(over_video::MENU, Tokens::DARK.surface);
        assert_eq!(over_video::MENU_BORDER, Tokens::DARK.surface_border);
        assert_eq!(over_video::MENU_INK, Tokens::DARK.ink);
        assert_eq!(over_video::ROW_HOVER, Tokens::DARK.inset_hover);
        assert_eq!(over_video::TAB_TRACK, Tokens::DARK.inset);
        assert_eq!(over_video::BRAND, Tokens::DARK.brand);
    }
}
