//! UI-independent adaptive layout policy. Shells supply their content width and navigation state;
//! this module owns the shared size classes and spacing decisions without prescribing a toolkit.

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

/// The size for a window `width` points wide, with touch.
pub fn of_width(width: f32) -> Size {
    if width < COMPACT_BELOW {
        Size::Compact
    } else if width < MEDIUM_BELOW {
        Size::Medium
    } else {
        Size::Expanded
    }
}

/// The layout size for a window `width`, or [`Size::Expanded`] without touch.
pub fn size_for(width: f32, touch: bool) -> Size {
    if touch { of_width(width) } else { Size::Expanded }
}

/// A page's distance from the window's sides: 24 points, 16 on a compact phone layout.
pub fn side_for(compact: bool) -> f32 {
    if compact { 16. } else { 24. }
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

/// The narrowest a phone's grid makes a card, with 12 points between them and the 16-point
/// sides: three across the phone.
pub const COMPACT_CARD_MIN_W: f32 = 84.;
pub const COMPACT_CARD_GAP: f32 = 12.;
/// The room a phone's grid keeps at its right edge for the letter bar, inside its side margin:
/// the bar is 10-point letters there, in the picked design.
pub const COMPACT_LETTERS_ROOM: f32 = 16.;
/// A poster card's width at scale 1.
const POSTER_W: f32 = 150.;

/// With touch: the cards per row that fit `width` at `narrowest` or wider, with `padding` on
/// both sides, and how much bigger than a poster card they are to fill the row.
pub fn touch_columns(width: f32, padding: f32, narrowest: f32, gap: f32) -> (usize, f32) {
    let inner = (width - 2. * padding).max(0.);
    let columns = (((inner + gap) / (narrowest + gap)).floor() as usize).max(1);
    let card = (inner - gap * (columns - 1) as f32) / columns as f32;
    (columns, (card / POSTER_W).max(0.1))
}

/// A phone library grid's cards per row and poster scale at `width` points, keeping the jump
/// bar's room while `letters` is shown.
pub fn compact_library_columns(width: f32, letters: bool) -> (usize, f32) {
    let letters_room = if letters { COMPACT_LETTERS_ROOM } else { 0. };
    touch_columns(
        width - letters_room,
        side_for(true),
        COMPACT_CARD_MIN_W,
        COMPACT_CARD_GAP,
    )
}

/// The room a page keeps at its end so its last row clears a phone's floating dock: the dock's
/// height and lift on a compact tab root, none on a pushed page or the wider layouts.
pub fn page_end(compact: bool, phone_dock: bool) -> f32 {
    if compact && phone_dock { PHONE_DOCK_ROOM } else { 0. }
}

/// [`SPOTLIGHT_BAR_H`] or [`PHONE_TOP_H`] where the page's own top is free. A compact page under
/// a solid top bar starts below it and needs none.
pub fn bar_room(compact: bool, solid_bar: bool) -> f32 {
    if compact {
        if solid_bar { 0. } else { PHONE_TOP_H }
    } else {
        SPOTLIGHT_BAR_H
    }
}

/// How much bigger Spotlight's cards get on a wide window: 1 up to a 1000-point one, then with the
/// width up to half again at 1500, so a 1920-point window shows bigger posters rather than a few
/// of them and a lot of nothing.
pub fn wide_scale(width: f32) -> f32 {
    (width / 1000.).clamp(1., 1.5)
}

/// How a page's main scroll area moved across the samples taken since the shell last read it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageScroll {
    /// Points the content moved up (the offset grew); negative when it moved down.
    pub delta: f32,
    /// The area's offset from its top now.
    pub offset: f32,
    /// Scrolled as far down as it goes, within one point. The offset moves back here when the
    /// area grows (as the bar slides away), which isn't a scroll up.
    pub at_end: bool,
    /// How far it scrolls at all.
    pub max: f32,
}

impl PageScroll {
    /// Adds one area sample. `previous` is that area's previous offset, or `None` for its first
    /// sample, which adds no jump. The shell owns area IDs and when the accumulated value is taken.
    pub fn note(&mut self, previous: Option<f32>, offset: f32, max: f32) {
        self.delta += previous.map_or(0., |previous| offset - previous);
        self.offset = offset;
        self.at_end = offset >= max - 1.;
        self.max = max;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_follow_androids_window_classes() {
        assert_eq!(of_width(369.), Size::Compact);
        assert_eq!(of_width(599.), Size::Compact);
        assert_eq!(of_width(600.), Size::Medium);
        assert_eq!(of_width(820.), Size::Medium);
        assert_eq!(of_width(840.), Size::Expanded);
    }

    #[test]
    fn desktop_is_expanded_at_every_width() {
        for width in [0., 369., 599., 600., 839., 840., 1920.] {
            assert_eq!(size_for(width, false), Size::Expanded);
        }
        assert_eq!(size_for(599., true), Size::Compact);
        assert_eq!(size_for(600., true), Size::Medium);
        assert_eq!(size_for(840., true), Size::Expanded);
    }

    #[test]
    fn wide_scale_grows_only_between_1000_and_1500_points() {
        assert_eq!(wide_scale(0.), 1.);
        assert_eq!(wide_scale(1000.), 1.);
        assert_eq!(wide_scale(1250.), 1.25);
        assert_eq!(wide_scale(1500.), 1.5);
        assert_eq!(wide_scale(1920.), 1.5);
    }

    #[test]
    fn shell_flags_choose_side_and_bar_room() {
        assert_eq!(side_for(true), 16.);
        assert_eq!(side_for(false), 24.);

        assert_eq!(page_end(true, true), PHONE_DOCK_ROOM);
        assert_eq!(page_end(true, false), 0.);
        assert_eq!(page_end(false, true), 0.);

        assert_eq!(bar_room(true, false), PHONE_TOP_H);
        assert_eq!(bar_room(true, true), 0.);
        assert_eq!(bar_room(false, false), SPOTLIGHT_BAR_H);
        assert_eq!(bar_room(false, true), SPOTLIGHT_BAR_H);
    }

    #[test]
    fn page_scroll_accumulates_deltas_without_a_first_sample_jump() {
        let mut scroll = PageScroll::default();
        scroll.note(None, 10., 100.);
        assert_eq!(
            scroll,
            PageScroll {
                delta: 0.,
                offset: 10.,
                at_end: false,
                max: 100.,
            }
        );

        scroll.note(Some(10.), 25., 100.);
        scroll.note(Some(25.), 20., 100.);
        assert_eq!(scroll.delta, 10.);
        assert_eq!(scroll.offset, 20.);

        scroll.note(None, 50., 100.);
        assert_eq!(scroll.delta, 10., "a new area adds no jump");
        assert_eq!(scroll.offset, 50.);
    }

    #[test]
    fn phone_library_columns_fill_the_row_and_keep_the_letter_bars_room() {
        let (columns, scale) = compact_library_columns(369., true);
        assert_eq!(columns, 3);
        assert!(
            (scale - 99. / 150.).abs() < 1e-4,
            "three posters between the sides: {scale}"
        );
        // The letter bar's room can cost a column on a narrow window.
        assert_eq!(compact_library_columns(410., false).0, 4);
        assert_eq!(compact_library_columns(410., true).0, 3);
        // No room at all is still one column.
        assert_eq!(touch_columns(0., 16., 84., 12.).0, 1);
    }

    #[test]
    fn page_scroll_marks_the_end_with_one_point_tolerance() {
        let mut scroll = PageScroll::default();
        scroll.note(None, 98.9, 100.);
        assert!(!scroll.at_end);
        scroll.note(Some(98.9), 99., 100.);
        assert!(scroll.at_end);

        scroll.note(Some(99.), 110., 120.);
        assert!(!scroll.at_end, "growth alone is not a new end position");
        assert_eq!(scroll.max, 120.);
        scroll.note(Some(110.), 119., 120.);
        assert!(scroll.at_end);
    }
}
