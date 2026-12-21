//! UI-independent cursor navigation for browsing pages: shelves, grids, and lists arranged in
//! sections. Shells map their own input actions to [`Move`], render the selected [`Position`],
//! and use [`Cursor::take_reveal`] to scroll the selection into view once after each move.
//!
//! The cursor stays hidden until input shows it. The first press only shows it where it was;
//! later presses move through the sections, skipping empty ones and clamping positions after a
//! layout changes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Up,
    Down,
    NextSection,
    PrevSection,
}

/// One section's layout: `len` items in rows of `columns`. A shelf is a single row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub len: usize,
    pub columns: usize,
}

impl Section {
    pub fn row(len: usize) -> Self {
        Self {
            len,
            columns: len.max(1),
        }
    }

    pub fn grid(len: usize, columns: usize) -> Self {
        Self {
            len,
            columns: columns.max(1),
        }
    }

    fn last_row(&self) -> usize {
        self.len.saturating_sub(1) / self.columns
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub section: usize,
    pub index: usize,
}

#[derive(Default)]
pub struct Cursor {
    position: Position,
    visible: bool,
    /// A key moved the cursor (or showed it) since the selected item was last revealed.
    reveal: bool,
}

impl Cursor {
    /// A hidden cursor that shows at `position` on the first key.
    pub fn starting_at(position: Position) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }

    /// The highlighted item, if the cursor is showing.
    pub fn selected(&self) -> Option<Position> {
        self.visible.then_some(self.position)
    }

    pub fn is_selected(&self, section: usize, index: usize) -> bool {
        self.selected() == Some(Position { section, index })
    }

    /// Hides the cursor. Returns whether it was showing.
    pub fn hide(&mut self) -> bool {
        std::mem::take(&mut self.visible)
    }

    /// Shows the cursor at `position` (e.g. returning from a search box).
    pub fn show_at(&mut self, position: Position) {
        self.position = position;
        self.visible = true;
        self.reveal = true;
    }

    /// Applies a move. The first press only shows the cursor where it was. Returns the new
    /// position, or `None` if the cursor is at an edge (or there's nothing to select).
    pub fn apply(&mut self, mv: Move, sections: &[Section]) -> Option<Position> {
        let current = clamp(self.position, sections)?;
        let next = if self.visible {
            step(current, mv, sections)?
        } else {
            current
        };
        self.position = next;
        self.visible = true;
        self.reveal = true;
        Some(next)
    }

    /// Whether the selected item should be revealed, once after each move: revealing it every
    /// frame would fight the shell's own scrolling.
    pub fn take_reveal(&mut self) -> bool {
        std::mem::take(&mut self.reveal)
    }
}

/// Keeps a position valid after the sections changed (e.g. after a reload).
fn clamp(position: Position, sections: &[Section]) -> Option<Position> {
    let section = position.section.min(sections.len().checked_sub(1)?);
    let found = (section..sections.len())
        .chain((0..section).rev())
        .find(|&s| sections[s].len > 0)?;
    let index = if found == section {
        position.index.min(sections[found].len - 1)
    } else {
        0
    };
    Some(Position { section: found, index })
}

fn step(Position { section, index }: Position, mv: Move, sections: &[Section]) -> Option<Position> {
    let current = sections[section];
    let column = index % current.columns;
    let at = |section, index| Some(Position { section, index });
    // The next non-empty section in either direction.
    let next_section = || (section + 1..sections.len()).find(|&s| sections[s].len > 0);
    let prev_section = || (0..section).rev().find(|&s| sections[s].len > 0);
    match mv {
        Move::Left => (index > 0).then(|| Position {
            section,
            index: index - 1,
        }),
        Move::Right => (index + 1 < current.len).then_some(Position {
            section,
            index: index + 1,
        }),
        // Within a grid, move a row and keep the column (the last row may be shorter).
        Move::Down if index / current.columns < current.last_row() => {
            at(section, (index + current.columns).min(current.len - 1))
        }
        Move::Up if index >= current.columns => at(section, index - current.columns),
        // Otherwise into the neighbouring section, as close to the same column as it has.
        Move::Down => {
            let next = next_section()?;
            // The column is the current section's: a narrower one has fewer, and the index
            // would otherwise land on a later row.
            let target = sections[next];
            at(next, column.min(target.columns - 1).min(target.len - 1))
        }
        Move::Up => {
            let prev = prev_section()?;
            let target = sections[prev];
            let last_row_start = target.last_row() * target.columns;
            at(
                prev,
                (last_row_start + column.min(target.columns - 1)).min(target.len - 1),
            )
        }
        Move::NextSection => at(next_section()?, 0),
        Move::PrevSection => at(prev_section()?, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Move, Position, Section};

    fn pos(section: usize, index: usize) -> Position {
        Position { section, index }
    }

    /// Shows the cursor at `start`, then applies `moves`.
    fn run(sections: &[Section], start: Position, moves: &[Move]) -> Vec<Option<Position>> {
        let mut cursor = Cursor::default();
        cursor.show_at(start);
        moves.iter().map(|&mv| cursor.apply(mv, sections)).collect()
    }

    #[test]
    fn first_press_only_shows_the_cursor() {
        let mut cursor = Cursor::default();
        let sections = [Section::row(3)];
        assert_eq!(cursor.selected(), None);
        assert_eq!(cursor.apply(Move::Right, &sections), Some(pos(0, 0)));
        assert_eq!(cursor.apply(Move::Right, &sections), Some(pos(0, 1)));
        assert!(cursor.hide());
        assert_eq!(cursor.apply(Move::Right, &sections), Some(pos(0, 1)));
    }

    #[test]
    fn shelves() {
        let sections = [Section::row(3), Section::row(10), Section::row(2)];
        let moves = [
            Move::Right,
            Move::Right,
            Move::Right,
            Move::Down,
            Move::Down,
            Move::Down,
            Move::Up,
        ];
        assert_eq!(
            run(&sections, pos(0, 0), &moves),
            [
                Some(pos(0, 1)),
                Some(pos(0, 2)),
                None,
                Some(pos(1, 2)),
                // The shorter shelf clamps to its last card.
                Some(pos(2, 1)),
                None,
                Some(pos(1, 1)),
            ]
        );
        assert_eq!(run(&sections, pos(0, 0), &[Move::Left, Move::Up]), [None, None]);
    }

    #[test]
    fn grid_rows_and_short_last_row() {
        // Rows: 0..4, 4..8, 8..10.
        let sections = [Section::grid(10, 4)];
        assert_eq!(
            run(&sections, pos(0, 7), &[Move::Down, Move::Down, Move::Up, Move::Up]),
            [Some(pos(0, 9)), None, Some(pos(0, 5)), Some(pos(0, 1))]
        );
        // Left and Right wrap between rows.
        assert_eq!(run(&sections, pos(0, 3), &[Move::Right]), [Some(pos(0, 4))]);
    }

    #[test]
    fn between_grids_keeps_the_column() {
        let sections = [Section::grid(6, 4), Section::grid(9, 4)];
        // Down from the short last row of the first grid lands in the second grid's top row.
        assert_eq!(run(&sections, pos(0, 5), &[Move::Down]), [Some(pos(1, 1))]);
        // Up from the second grid's top row lands in the first grid's last row.
        assert_eq!(run(&sections, pos(1, 3), &[Move::Up]), [Some(pos(0, 5))]);
        assert_eq!(run(&sections, pos(1, 1), &[Move::Up]), [Some(pos(0, 5))]);
    }

    #[test]
    fn tab_skips_empty_sections() {
        let sections = [Section::row(2), Section::row(0), Section::grid(5, 2)];
        assert_eq!(
            run(
                &sections,
                pos(0, 1),
                &[Move::NextSection, Move::NextSection, Move::PrevSection]
            ),
            [Some(pos(2, 0)), None, Some(pos(0, 0))]
        );
        assert_eq!(run(&sections, pos(0, 1), &[Move::Down]), [Some(pos(2, 1))]);
    }

    #[test]
    fn clamps_after_the_layout_shrinks() {
        let mut cursor = Cursor::default();
        cursor.show_at(pos(2, 7));
        assert_eq!(cursor.apply(Move::Left, &[Section::row(4)]), Some(pos(0, 2)));
        // Nothing left to select.
        assert_eq!(cursor.apply(Move::Left, &[Section::row(0)]), None);
        assert_eq!(cursor.apply(Move::Left, &[]), None);
    }

    #[test]
    fn clamping_skips_empty_sections_in_either_direction() {
        let mut forward = Cursor::default();
        forward.show_at(pos(0, 7));
        assert_eq!(
            forward.apply(Move::Right, &[Section::row(0), Section::row(4), Section::row(0)]),
            Some(pos(1, 1))
        );

        let mut backward = Cursor::default();
        backward.show_at(pos(2, 7));
        assert_eq!(
            backward.apply(Move::Right, &[Section::row(3), Section::row(0), Section::row(0)]),
            Some(pos(0, 1))
        );
    }

    #[test]
    fn a_move_reveals_the_card_once() {
        let mut cursor = Cursor::default();
        assert!(!cursor.take_reveal());
        cursor.apply(Move::Right, &[Section::row(3)]);
        assert!(cursor.take_reveal());
        assert!(!cursor.take_reveal());
    }

    #[test]
    fn moving_between_sections_of_different_widths_keeps_to_the_row() {
        // A toolbar of 8 controls above a grid of 4 columns: the last control goes down to the
        // grid's first row, not the second.
        let sections = [Section::row(8), Section::grid(12, 4)];
        assert_eq!(run(&sections, pos(0, 7), &[Move::Down]), [Some(pos(1, 3))]);
        // And a wide shelf above a narrower one the same way.
        let sections = [Section::row(7), Section::grid(9, 4)];
        assert_eq!(run(&sections, pos(0, 6), &[Move::Down]), [Some(pos(1, 3))]);
        // Up from a narrow grid into the shelf above keeps the column it has.
        assert_eq!(run(&sections, pos(1, 3), &[Move::Up]), [Some(pos(0, 3))]);
    }

    #[test]
    fn moving_up_into_a_narrower_section_stays_on_its_last_row() {
        // The grid's column 5 doesn't exist in a 3-column grid above it: the last row's end.
        let sections = [Section::grid(7, 3), Section::grid(12, 6)];
        assert_eq!(run(&sections, pos(1, 5), &[Move::Up]), [Some(pos(0, 6))]);
    }
}
