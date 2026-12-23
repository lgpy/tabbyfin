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

/// The settings that change how things look, read once from the saved config.
#[derive(Debug, Clone, Copy, Default)]
pub struct Appearance {
    theme: ThemePreference,
    text_size: Option<u16>,
}

impl Appearance {
    pub fn of(config: &Config) -> Self {
        Self {
            theme: config.theme,
            text_size: config.text_size,
        }
    }

    /// The look for this frame: the chosen theme, or the system's.
    pub fn look<S>(self, cx: &Cx<S>) -> Look {
        let dark = match self.theme {
            ThemePreference::System => cx.system_dark(),
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
        };
        let scale = self
            .text_size
            .map_or_else(|| cx.system_text_scale(), |percent| f32::from(percent) / 100.);
        Look::new(dark, scale.clamp(0.75, 2.))
    }
}

/// The colours a page draws with, and how big its text is.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    scale: f32,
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
    pub warning: Color,
}

/// The brand over a picture, the dark theme's in both: the light theme's would sink into a dark
/// picture.
pub fn picture_brand() -> Color {
    Color::srgb(0xc396e7)
}

/// A progress bar's track on a picture: white at 27 %.
pub fn picture_track() -> Color {
    Color::WHITE.alpha(0.27)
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
                backdrop_top: Color::srgb(0x0e0b16),
                backdrop_bottom: Color::srgb(0x1d1633),
                surface: Color::srgb(0x1a1526),
                surface_border: Color::srgb(0x2c2440),
                inset: Color::srgb(0x120e1b),
                inset_hover: Color::srgb(0x221b31),
                ink: Color::srgb(0xf4f0fa),
                ink_muted: Color::srgb(0xa89fbb),
                brand: Color::srgb(0xc396e7),
                brand_foreground: Color::srgb(0x1d1230),
                warning: Color::srgb(0xfacc15),
            }
        } else {
            Self {
                scale,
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
                warning: Color::srgb(0xeab308),
            }
        }
    }

    /// Body text at `size` points, scaled by the text size setting.
    pub fn text(self, size: f32) -> TextStyle {
        TextStyle::new(size * self.scale, 400.)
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

    #[test]
    fn text_follows_the_size_setting_and_themes_differ() {
        let dark = Look::new(true, 1.5);
        assert_eq!(dark.text(SM).size, 21.);
        assert_ne!(dark.ink, Look::new(false, 1.).ink);
        assert_eq!(avatar("dev"), avatar("dev"));
    }
}
