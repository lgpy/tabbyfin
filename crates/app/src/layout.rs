//! The window's layout size and whether it's driven by touch, which the pages and widgets read
//! to fit a phone.
//!
//! Touch is Android's: a desktop window stays [`Size::Expanded`] however narrow it gets, so
//! nothing on the desktop changes. The sizes are Android's window size classes, by the width
//! the app lays out in, in points, which are Android's dp. Width and touch come from Rune's
//! view context (`Cx` size and `touch_controls`); the root view derives the size once per
//! frame and pages read it off the state.

/// Under this many points wide, the layout is [`Size::Compact`]: a phone in portrait.
pub const COMPACT_BELOW: f32 = 600.;
/// Under this, [`Size::Medium`]: a phone in landscape, a small tablet in portrait.
pub const MEDIUM_BELOW: f32 = 840.;
/// The least a touch target measures across: Android's 48 dp.
pub const TARGET: f32 = 48.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// A phone in portrait: a floating top row and dock for navigation, one column for the rest.
    Compact,
    /// The desktop's layout with touch targets.
    Medium,
    /// The desktop's layout.
    Expanded,
}

/// The layout size for a window `width` points wide; [`Size::Expanded`] without touch.
pub fn of_width(width: f32, touch: bool) -> Size {
    if !touch {
        return Size::Expanded;
    }
    if width < COMPACT_BELOW {
        Size::Compact
    } else if width < MEDIUM_BELOW {
        Size::Medium
    } else {
        Size::Expanded
    }
}

pub fn compact(size: Size) -> bool {
    size == Size::Compact
}

/// A page's distance from the window's sides: 24 points, 16 on a phone.
pub fn side(size: Size) -> f32 {
    if compact(size) { 16. } else { 24. }
}

/// The room Spotlight's bar takes at the top of the window: a page that doesn't lead with a
/// picture keeps clear of it there.
pub const SPOTLIGHT_BAR_H: f32 = 76.;

/// The room a phone's floating top row takes from the window's top: its 40-point buttons 8
/// down, and 8 under them. A page that doesn't lead with a picture keeps clear of it.
pub const PHONE_TOP_H: f32 = 56.;

/// A phone's floating dock: 60 tall, 8 above the gesture bar. Its bottom sits the gesture inset
/// plus [`PHONE_DOCK_LIFT`] above the window's bottom.
pub const PHONE_DOCK_H: f32 = 60.;
pub const PHONE_DOCK_LIFT: f32 = 8.;
/// What a page keeps at its end so its last row clears the dock.
pub const PHONE_DOCK_ROOM: f32 = PHONE_DOCK_H + PHONE_DOCK_LIFT;

/// The room a page keeps at its end so its last row clears a phone's floating dock: the dock's
/// height and lift on a phone, none on the desktop's layouts (whose bar floats at the top).
pub fn page_end(size: Size) -> f32 {
    if compact(size) { PHONE_DOCK_ROOM } else { 0. }
}

/// [`SPOTLIGHT_BAR_H`] or [`PHONE_TOP_H`], where the page's own top is free (no picture behind
/// the bar). A page that scrolls as a whole adds it inside its scroll content, so it goes with
/// the page's scroll instead of standing empty under a bar that has slid away.
pub fn bar_room(size: Size) -> f32 {
    if compact(size) { PHONE_TOP_H } else { SPOTLIGHT_BAR_H }
}

/// How much bigger Spotlight's cards get on a wide window: 1 up to a 1000-point one, then with the
/// width up to half again at 1500, so a 1920-point window shows bigger posters rather than a few
/// of them and a lot of nothing.
pub fn wide_scale(width: f32) -> f32 {
    (width / 1000.).clamp(1., 1.5)
}

/// How the page's main scroll area moved in a frame, for the bar that rides on it to hide while
/// the page scrolls down and come back as it scrolls up. The shell notes it from the scroll
/// container's reported offset each poll.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageScroll {
    /// Points the content moved up this frame (the offset grew); negative when it moved down.
    pub delta: f32,
    /// The area's offset from its top now.
    pub offset: f32,
    /// Scrolled as far down as it goes.
    pub at_end: bool,
    /// How far it scrolls at all.
    pub max: f32,
}

impl PageScroll {
    /// Notes `offset` (of at most `max`) against the previous sighting: the delta since then,
    /// 0 for a new area. Returns the new reading.
    pub fn note(previous: PageScroll, offset: f32, max: f32) -> PageScroll {
        PageScroll {
            delta: offset - previous.offset,
            offset,
            at_end: offset >= max - 0.5,
            max,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Size, of_width};

    #[test]
    fn desktop_is_always_expanded() {
        assert_eq!(of_width(320., false), Size::Expanded);
        assert_eq!(of_width(320., true), Size::Compact);
        assert_eq!(of_width(700., true), Size::Medium);
        assert_eq!(of_width(1200., true), Size::Expanded);
    }
}
