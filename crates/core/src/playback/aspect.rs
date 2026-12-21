//! Engine-independent picture modes.

/// How the picture fills the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Aspect {
    /// The whole picture, in its own aspect, with bars where it doesn't fill the window.
    #[default]
    Fit,
    /// Fills the window, cropping what overflows.
    Fill,
    /// Fills the window, distorting the picture.
    Stretch,
    /// The picture taken as 16:9 whatever the file says.
    Widescreen,
    /// The picture taken as 4:3.
    Standard,
}

impl Aspect {
    pub const ALL: [Self; 5] = [Self::Fit, Self::Fill, Self::Stretch, Self::Widescreen, Self::Standard];

    /// The next mode, after the last the first: what the key cycles through.
    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|&aspect| aspect == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::Aspect;

    #[test]
    fn aspect_cycles_through_every_mode_and_wraps_to_fit() {
        assert_eq!(Aspect::default(), Aspect::Fit);
        let mut mode = Aspect::Fit;
        for expected in [
            Aspect::Fill,
            Aspect::Stretch,
            Aspect::Widescreen,
            Aspect::Standard,
            Aspect::Fit,
        ] {
            mode = mode.next();
            assert_eq!(mode, expected);
        }
    }
}
