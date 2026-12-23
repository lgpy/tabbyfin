//! A–B loop state shared by playback shells.

use std::time::Duration;

/// The A–B loop's state: the next press of its key sets the point after the one it has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AbLoop {
    #[default]
    Off,
    /// The start is set, the end isn't.
    A(Duration),
    /// Playing from the start to the end and back.
    Loop(Duration, Duration),
}

impl AbLoop {
    /// What a press at `position` makes of this: sets A, then B, then clears both.
    pub fn next(self, position: Duration) -> Self {
        match self {
            Self::Off => Self::A(position),
            Self::A(a) => Self::Loop(a, position),
            Self::Loop(..) => Self::Off,
        }
    }

    /// The two points, earliest first, for drawing: the end is `None` until it's set.
    pub fn points(self) -> Option<(Duration, Option<Duration>)> {
        match self {
            Self::Off => None,
            Self::A(a) => Some((a, None)),
            Self::Loop(a, b) => Some((a.min(b), Some(a.max(b)))),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::AbLoop;

    #[test]
    fn the_ab_loop_sets_a_then_b_then_clears() {
        let at = Duration::from_secs;
        let a = AbLoop::Off.next(at(30));
        assert_eq!(a, AbLoop::A(at(30)));
        assert_eq!(a.points(), Some((at(30), None)));
        let both = a.next(at(10));
        assert_eq!(both, AbLoop::Loop(at(30), at(10)));
        // Drawn earliest first, whichever was set first.
        assert_eq!(both.points(), Some((at(10), Some(at(30)))));
        assert_eq!(both.next(at(50)), AbLoop::Off);
        assert_eq!(AbLoop::Off.points(), None);
    }
}
