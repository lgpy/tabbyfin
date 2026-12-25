//! The app's look in Rune's terms: the palette, type scale and radii of `docs/DESIGN.md`, the
//! same values as the egui app's `theme.rs`, picked by the saved theme and the system's.

use rune::{Color, Cx, TextStyle};
use tabbyfin_core::config::{Config, ThemePreference};

/// `text_xs` … `text_2xl`, in points at 100 %.
pub const XS: f32 = 12.;
pub const SM: f32 = 14.;
pub const BASE: f32 = 16.;
pub const LG: f32 = 18.;
pub const XL: f32 = 20.;
pub const XXL: f32 = 24.;

/// The radius of cards, and of the controls on a page.
pub const RADIUS: f32 = 12.;
/// The radius of a surface: a dialog, a popover, a cast's backdrop card.
pub const SURFACE_RADIUS: f32 = 22.;

/// The settings that change how things look, read once from the saved config.
#[derive(Debug, Clone, Copy, Default)]
pub struct Appearance {
    theme: ThemePreference,
    text_size: Option<u16>,
    still: bool,
}

impl Appearance {
    pub fn of(config: &Config) -> Self {
        Self {
            theme: config.theme,
            text_size: config.text_size,
            still: config.animations == Some(false),
        }
    }

    /// The look for this frame: the chosen theme, or the system's.
    pub fn look<S>(self, cx: &mut Cx<S>) -> Look {
        if self.still {
            cx.reduced_motion(true);
        }
        let dark = match self.theme {
            ThemePreference::System => cx.system_dark(),
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
        };
        let system_scale = cx.system_text_scale().clamp(0.75, 2.);
        let scale = self.text_size.map_or(system_scale, |percent| f32::from(percent) / 100.);
        Look {
            still: cx.is_reduced_motion(),
            system_scale,
            ..Look::new(dark, scale.clamp(0.75, 2.))
        }
    }
}

/// The colours a page draws with, and how big its text is.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    scale: f32,
    dark: bool,
    /// Animations are off.
    pub still: bool,
    /// The operating system's text scale, independent of the chosen text size.
    system_scale: f32,
    pub backdrop_top: Color,
    pub backdrop_bottom: Color,
    pub surface: Color,
    pub surface_border: Color,
    pub inset: Color,
    pub inset_hover: Color,
    pub ink: Color,
    pub ink_muted: Color,
    pub brand: Color,
    pub brand_foreground: Color,
    /// The brand over a picture, the dark theme's in both: the light theme's would sink into a
    /// dark picture.
    pub picture_brand: Color,
    /// The main action under the pointer.
    pub brand_hover: Color,
    pub warning: Color,
    pub danger: Color,
    /// A favorite's heart.
    pub red: Color,
    pub info: Color,
    pub success: Color,
    /// A main action that deletes.
    pub danger_action: Color,
    pub danger_action_hover: Color,
    pub danger_foreground: Color,
    /// The shadow under what floats.
    pub shadow: Color,
    /// The page under a dialog.
    pub scrim: Color,
    /// The circle behind a round button under the pointer.
    pub round_hover: Color,
    /// What a slider hasn't filled.
    pub track: Color,
    /// The light the mascot sits in.
    pub glow: Color,
}

/// A progress bar's track on a picture: white at 27 %.
pub fn picture_track() -> Color {
    Color::WHITE.alpha(0.27)
}

/// The contrast text asks for on what it's written on.
const READABLE: f32 = 4.6;

/// The hue (0 to 360) most of a picture is, or `None` for one that is mostly grey, whose page
/// then keeps the app's own colours. `rgba` is four bytes a pixel.
pub fn hue_of(rgba: &[u8]) -> Option<f32> {
    const BINS: usize = 24;
    let mut bins = [(0_f32, 0_f32); BINS];
    let pixels = rgba.as_chunks::<4>().0;
    let count = pixels.len();
    for &pixel in pixels {
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(|channel| f32::from(channel) / 255.);
        let value = r.max(g).max(b);
        let spread = value - r.min(g).min(b);
        // Greys and near blacks have a hue in name only.
        if value < 0.2 || spread / value < 0.3 {
            continue;
        }
        let sixth = if value == r {
            ((g - b) / spread).rem_euclid(6.)
        } else if value == g {
            (b - r) / spread + 2.
        } else {
            (r - g) / spread + 4.
        };
        let (hue, saturation) = (sixth * 60., spread / value);
        let bin = &mut bins[((hue / 360. * BINS as f32) as usize).min(BINS - 1)];
        let weight = saturation * saturation * value;
        bin.0 += weight;
        bin.1 += hue * weight;
    }
    let (weight, sum) = bins.into_iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    (weight > 0. && weight >= count as f32 * 0.006).then(|| sum / weight)
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> Color {
    let reach = saturation * lightness.min(1. - lightness);
    let channel = |offset: f32| {
        let k = (offset + hue / 30.).rem_euclid(12.);
        let level = lightness - reach * (k - 3.).min(9. - k).clamp(-1., 1.);
        (level * 255.).round() as u8
    };
    Color::srgb_u8(channel(0.), channel(8.), channel(4.))
}

/// The hue at `lightness`, moved by `step` until `on` can be read on it: yellow is lighter than
/// blue.
fn readable(hue: f32, saturation: f32, mut lightness: f32, step: f32, on: Color) -> Color {
    while (0.1..=0.95).contains(&lightness) {
        let color = hsl(hue, saturation, lightness);
        if contrast(color, on) >= READABLE {
            return color;
        }
        lightness += step;
    }
    hsl(hue, saturation, lightness.clamp(0., 1.))
}

fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Words on a picture, on the dark at its foot: light in either theme.
pub fn picture_ink() -> Color {
    Color::srgb(0xf4f0fa)
}

/// The smaller words on a picture.
pub fn picture_ink_muted() -> Color {
    Color::srgb(0xd4cbe2)
}
/// What an account's initial is written in, on either theme.
pub fn avatar_ink() -> Color {
    Color::srgb(0x1d1230)
}

/// The pastel behind `name`'s initial: the same one the egui app picks.
pub fn avatar(name: &str) -> Color {
    use std::hash::{DefaultHasher, Hash, Hasher};
    const AVATARS: [u32; 5] = [0xc396e7, 0x9a8ee9, 0xec9ab0, 0x8fd3b6, 0xf2b48c];
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    Color::srgb(AVATARS[(hasher.finish() % AVATARS.len() as u64) as usize])
}

impl Look {
    fn new(dark: bool, scale: f32) -> Self {
        if dark {
            Self {
                scale,
                dark: true,
                still: false,
                system_scale: scale,
                backdrop_top: Color::srgb(0x0e0b16),
                backdrop_bottom: Color::srgb(0x1d1633),
                surface: Color::srgb(0x1a1526),
                surface_border: Color::srgb(0x2c2440),
                inset: Color::srgb(0x120e1b),
                inset_hover: Color::srgb(0x221b31),
                ink: Color::srgb(0xf4f0fa),
                ink_muted: Color::srgb(0xa89fbb),
                brand: Color::srgb(0xc396e7),
                picture_brand: Color::srgb(0xc396e7),
                brand_foreground: Color::srgb(0x1d1230),
                brand_hover: Color::srgb(0xd2adf0),
                warning: Color::srgb(0xfacc15),
                danger: Color::srgb(0xf87171),
                red: Color::srgb(0xf87171),
                info: Color::srgb(0x22d3ee),
                success: Color::srgb(0x4ade80),
                danger_action: Color::srgb(0xf87171),
                danger_action_hover: Color::srgb(0xfca5a5),
                danger_foreground: Color::srgb(0x1d1230),
                shadow: Color::BLACK.alpha(0.43),
                scrim: Color::srgb(0x0e0b16).alpha(0.6),
                round_hover: Color::srgb(0x221b31),
                track: Color::srgb(0x2c2440),
                glow: Color::srgb(0xc396e7).alpha(0.38),
            }
        } else {
            Self {
                scale,
                dark: false,
                still: false,
                system_scale: scale,
                backdrop_top: Color::srgb(0xfcfaff),
                backdrop_bottom: Color::srgb(0xeee6fa),
                surface: Color::srgb(0xffffff),
                surface_border: Color::srgb(0xe8e0f4),
                inset: Color::srgb(0xf8f5fc),
                inset_hover: Color::srgb(0xf0eaf9),
                ink: Color::srgb(0x1f182b),
                ink_muted: Color::srgb(0x605770),
                brand: Color::srgb(0x7b4fb0),
                brand_foreground: Color::WHITE,
                picture_brand: Color::srgb(0xc396e7),
                brand_hover: Color::srgb(0x6a429e),
                warning: Color::srgb(0xeab308),
                danger: Color::srgb(0xef4444),
                red: Color::srgb(0xdc2626),
                info: Color::srgb(0x06b6d4),
                success: Color::srgb(0x22c55e),
                danger_action: Color::srgb(0xdc2626),
                danger_action_hover: Color::srgb(0xb91c1c),
                danger_foreground: Color::WHITE,
                shadow: Color::srgb(0x1f182b).alpha(0.1),
                scrim: Color::srgb(0x1f182b).alpha(0.3),
                round_hover: Color::srgb(0xf0eaf9),
                track: Color::srgb(0xe8e0f4),
                glow: Color::srgb(0xc396e7).alpha(0.3),
            }
        }
    }

    /// Whether this is the dark theme.
    pub fn is_dark(self) -> bool {
        self.dark
    }

    /// The light pooled behind the mascot at `falloff` (1 at the centre, 0 at the edge).
    pub fn glow_at(self, falloff: f32) -> Color {
        let alpha = if self.dark { 77. } else { 97. } / 255.;
        Color::srgb(0xc396e7).alpha(alpha * falloff.clamp(0., 1.))
    }

    /// The operating system's text scale, as Settings shows it while following the system.
    pub fn system_scale(self) -> f32 {
        self.system_scale
    }

    /// Body text at `size` points, scaled by the text size setting.
    pub fn text(self, size: f32) -> TextStyle {
        TextStyle::new(size * self.scale, 400.)
    }

    /// Body text at `size` points with more weight: titles, the open tab, a main button.
    pub fn medium(self, size: f32) -> TextStyle {
        TextStyle::new(size * self.scale, 500.)
    }

    /// `points` grown with the text, for a box that has to hold words.
    pub fn grown(self, points: f32) -> f32 {
        points * self.scale.max(1.)
    }

    /// This look with `hue` (0 to 360) in the place of lavender: a film's page in its poster's
    /// colours. Lightness stays as it is, so everything reads as well.
    pub fn tinted(self, hue: f32) -> Self {
        let tone = |saturation: f32, lightness: f32| hsl(hue, saturation, lightness);
        let on = tone(0.55, 0.1);
        let light = readable(hue, 0.82, 0.7, 0.02, on);
        if self.dark {
            let brand = light;
            Self {
                picture_brand: light,
                backdrop_top: tone(0.4, 0.06),
                backdrop_bottom: tone(0.4, 0.13),
                surface: tone(0.32, 0.125),
                surface_border: tone(0.3, 0.21),
                inset: tone(0.34, 0.085),
                inset_hover: tone(0.3, 0.165),
                round_hover: tone(0.3, 0.165),
                ink: tone(0.4, 0.96),
                ink_muted: tone(0.2, 0.7),
                brand,
                brand_hover: brand.mix(Color::WHITE, 0.18),
                brand_foreground: on,
                track: tone(0.3, 0.21),
                ..self
            }
        } else {
            let brand = readable(hue, 0.66, 0.42, -0.02, Color::WHITE);
            Self {
                picture_brand: light,
                backdrop_top: tone(0.6, 0.975),
                backdrop_bottom: tone(0.55, 0.905),
                surface: tone(0.7, 0.99),
                surface_border: tone(0.4, 0.86),
                inset: tone(0.5, 0.96),
                inset_hover: tone(0.5, 0.925),
                round_hover: tone(0.5, 0.925),
                ink: tone(0.35, 0.12),
                ink_muted: tone(0.2, 0.35),
                brand,
                brand_hover: brand.mix(Color::BLACK, 0.14),
                brand_foreground: Color::WHITE,
                track: tone(0.35, 0.84),
                ..self
            }
        }
    }

    /// Text that belongs to something of a fixed size: an avatar's initial.
    pub fn fixed(self, size: f32) -> TextStyle {
        TextStyle::new(size, 400.)
    }

    /// This look over a video: dark in either theme, its controls white on the picture.
    pub fn over_video(self) -> Self {
        Self {
            round_hover: Color::WHITE.alpha(0.16),
            track: Color::WHITE.alpha(0.2),
            still: self.still,
            ..Self::new(true, self.scale)
        }
    }

    /// The height a line of [`Look::text`] at `size` takes.
    pub fn line(self, size: f32) -> f32 {
        size * self.scale * 1.25
    }

    /// The see-through surface of controls over a picture.
    pub fn frost(self) -> Color {
        self.surface.alpha(0.82)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page takes the hue most of its poster is, a grey poster leaves it as it was, and words
    /// stay readable whatever the hue.
    #[test]
    fn a_posters_hue_colours_its_page_and_stays_readable() {
        let picture = |rgb: [u8; 3]| [rgb[0], rgb[1], rgb[2], 255].repeat(100);
        assert!((hue_of(&picture([200, 60, 20])).expect("orange") - 13.3).abs() < 1.);
        assert!((hue_of(&picture([20, 60, 200])).expect("blue") - 226.7).abs() < 1.);
        assert_eq!(hue_of(&picture([120, 120, 124])), None, "grey");
        assert_eq!(hue_of(&picture([12, 0, 0])), None, "nearly black");
        assert_eq!(hue_of(&[]), None);
        for dark in [true, false] {
            for hue in (0..360).step_by(15) {
                let look = Look::new(dark, 1.).tinted(hue as f32);
                assert!(contrast(look.brand, look.brand_foreground) >= 4.5, "button at {hue}");
                assert!(contrast(look.ink, look.backdrop_bottom) >= 7., "words at {hue}");
                assert!(contrast(look.ink_muted, look.backdrop_bottom) >= 4.5, "muted at {hue}");
            }
        }
    }
    #[test]
    fn text_follows_the_size_setting_and_themes_differ() {
        let dark = Look::new(true, 1.5);
        assert_eq!(dark.text(SM).size, 21.);
        assert_ne!(dark.ink, Look::new(false, 1.).ink);
        assert_eq!(avatar("dev"), avatar("dev"));
    }
}
