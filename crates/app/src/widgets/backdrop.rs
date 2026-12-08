//! The backdrop's light: the glow pooled behind the mascot. (The window gradient itself is
//! the root view's fill; the scroll-edge hairline returns with the shell's scroll tracking.)

use rune::{Color, El, el};

use crate::theme::Tokens;

/// How far the glow reaches, squashed vertically: an ellipse wider than it is tall.
const GLOW_SQUASH: f32 = 0.85;

/// The glow around its centre, fading out at `radius`: an element `2*radius` wide, squashed
/// vertically, to lay behind whatever it lights. The falloff is (1 - t²)³ per ring, as the
/// old mesh rings drew it.
pub fn glow(radius: f32, tokens: &Tokens) -> El {
    let (w, h) = (radius * 2., radius * 2. * GLOW_SQUASH);
    let mut stops: Vec<(f32, Color)> = Vec::new();
    for step in 0..=10 {
        let at = step as f32 / 10.;
        let falloff = (1. - at * at).powi(3);
        stops.push((at, tokens.glow.alpha(tokens.glow.a * falloff)));
    }
    el()
        .key("glow")
        .size(w, h)
        // Centre and radius are fractions of the element (see GradientGeometry::Radial).
        .radial_gradient([0.5, 0.5], (0.5, 0.5), stops.as_slice())
}

/// The backdrop colour at `y` in a window `height` tall: the gradient's colour there, held at
/// either end past them. For a veil drawn over the picture (the player's fades).
pub fn color_at(y: f32, height: f32, tokens: &Tokens) -> Color {
    let t = if height > 0. { (y / height).clamp(0., 1.) } else { 0. };
    if t == 0. {
        tokens.backdrop_top
    } else if t == 1. {
        tokens.backdrop_bottom
    } else {
        tokens.backdrop_top.mix(tokens.backdrop_bottom, t)
    }
}

#[cfg(test)]
mod tests {
    use super::color_at;
    use crate::theme::Tokens;

    #[test]
    fn the_backdrop_colour_runs_from_top_to_bottom() {
        let tokens = Tokens::DARK;
        assert_eq!(color_at(0., 200., &tokens), tokens.backdrop_top);
        assert_eq!(color_at(200., 200., &tokens), tokens.backdrop_bottom);
        assert_eq!(color_at(-50., 200., &tokens), tokens.backdrop_top);
        assert_eq!(color_at(900., 200., &tokens), tokens.backdrop_bottom);
    }
}