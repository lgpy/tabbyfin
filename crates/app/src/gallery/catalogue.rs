//! The gallery's catalogue: every widget module in `crates/app/src/widgets/`, grouped the way
//! the showcase sorts them, with the summary and states each cell covers. The list is static so
//! the header can count and filter cells without building them, and a test in `tests.rs` reads
//! the widgets folder to keep it complete as new modules are added.

/// The six sections the gallery draws, in reading order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Foundations,
    Controls,
    Display,
    Rows,
    Overlays,
    Player,
}

impl Group {
    /// Every group, in drawing order.
    pub const ALL: [Group; 6] = [
        Group::Foundations,
        Group::Controls,
        Group::Display,
        Group::Rows,
        Group::Overlays,
        Group::Player,
    ];

    /// The stable key used in ids and task mentions.
    pub fn key(self) -> &'static str {
        match self {
            Group::Foundations => "foundations",
            Group::Controls => "controls",
            Group::Display => "display",
            Group::Rows => "rows",
            Group::Overlays => "overlays",
            Group::Player => "player",
        }
    }

    /// The heading shown above the group's cells.
    pub fn title(self) -> &'static str {
        match self {
            Group::Foundations => "Foundations",
            Group::Controls => "Controls",
            Group::Display => "Display",
            Group::Rows => "Rows and covers",
            Group::Overlays => "Overlays",
            Group::Player => "Player and video",
        }
    }

    /// Its index in [`Group::ALL`].
    pub fn index(self) -> usize {
        Group::ALL.iter().position(|group| *group == self).unwrap_or(0)
    }
}

/// One widget module's entry in the gallery.
#[derive(Clone, Copy, Debug)]
pub struct CellMeta {
    pub module: &'static str,
    pub group: Group,
    /// What the widget is for, in a sentence.
    pub summary: &'static str,
    /// The variants and states this cell's live example covers.
    pub states: &'static str,
    /// Wide widgets own a full-width lane instead of sharing the cell grid.
    pub wide: bool,
}

impl CellMeta {
    /// The module name as prose: `round_button` becomes "Round button".
    pub fn human_name(&self) -> String {
        human_name(self.module)
    }

    /// The source path shown at the bottom of the cell.
    pub fn path(&self) -> String {
        format!("crates/app/src/widgets/{}.rs", self.module)
    }
}

/// Turns a module name into a readable title.
pub fn human_name(module: &str) -> String {
    let mut out = String::new();
    for (index, word) in module.split('_').enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

/// Every cell, sorted by group and then alphabetically by module. A new widget module belongs
/// here and in `cells.rs`; the registration test fails if the file exists without an entry.
pub const CATALOGUE: &[CellMeta] = &[
    // Foundations
    CellMeta {
        module: "backdrop",
        group: Group::Foundations,
        summary: "The window's gradient backdrop, glow and the veils pictures fade through.",
        states: "fill, glow, gradient, fade_into, wash, horizontal",
        wide: false,
    },
    CellMeta {
        module: "focus",
        group: Group::Foundations,
        summary: "The keyboard's focus ring, inside rows and outside free-standing controls.",
        states: "ring outside, ring inside, ring_widget",
        wide: false,
    },
    CellMeta {
        module: "label",
        group: Group::Foundations,
        summary: "The app's text styles beyond the body text.",
        states: "muted, note, title, heading, overline, page_title",
        wide: false,
    },
    CellMeta {
        module: "progress",
        group: Group::Foundations,
        summary: "The shared round progress track and fill used by cards, heroes and downloads.",
        states: "interactive fraction, picture track, theme track",
        wide: false,
    },
    CellMeta {
        module: "surface",
        group: Group::Foundations,
        summary: "The raised panel, its headings, notices and waiting line.",
        states: "frame, heading, heading_left, waiting, notice danger/info/success/warning",
        wide: false,
    },
    CellMeta {
        module: "text",
        group: Group::Foundations,
        summary: "Card titles, episode labels, timestamps, runtimes and credit-kind names.",
        states: "card_text, episode_label, timestamp, runtime_text, kind_label",
        wide: false,
    },
    // Controls
    CellMeta {
        module: "button",
        group: Group::Controls,
        summary: "The app's cozy buttons and the small actions that are not boxes.",
        states: "brand, danger, quiet, quiet_danger, subtle, link, text, disabled, loading, focus, frosted",
        wide: false,
    },
    CellMeta {
        module: "field",
        group: Group::Controls,
        summary: "Single-line text fields with labels, leading icons, trailing buttons and search.",
        states: "empty hint, filled, password eye, disabled trailing, search pill",
        wide: false,
    },
    CellMeta {
        module: "pill",
        group: Group::Controls,
        summary: "Round pills: tags, filter states and Spotlight's control pills.",
        states: "icon_tag, filter off/included/excluded, control on/off, caret, ringed",
        wide: false,
    },
    CellMeta {
        module: "round_button",
        group: Group::Controls,
        summary: "Round icon and avatar buttons for bars, rows and field ends.",
        states: "icon, avatar, toggle on/off, ringed, disabled, framed",
        wide: false,
    },
    CellMeta {
        module: "segmented",
        group: Group::Controls,
        summary: "One choice out of a few short options on a sunk track.",
        states: "chosen pill glides between choices, pointer and keyboard",
        wide: false,
    },
    CellMeta {
        module: "select",
        group: Group::Controls,
        summary: "A sunk select box with a popup list of checked choices.",
        states: "closed, open menu, picked value, frosted/button variants",
        wide: false,
    },
    CellMeta {
        module: "stepper",
        group: Group::Controls,
        summary: "A value changed a step at a time, with reset once it moved.",
        states: "decrease, increase, reset, moved and at rest",
        wide: false,
    },
    CellMeta {
        module: "tabs",
        group: Group::Controls,
        summary: "Equal tabs with an icon and label on a sunk track.",
        states: "General, Audio, Subtitles; selected tab changes on click",
        wide: false,
    },
    CellMeta {
        module: "toggle",
        group: Group::Controls,
        summary: "The cozy on/off switch and its labelled row.",
        states: "switch off/on, row off/on/ringed",
        wide: false,
    },
    CellMeta {
        module: "track_picker",
        group: Group::Controls,
        summary: "One control that sets audio and subtitle languages independently.",
        states: "opener, open panel, language rows, Off disabled audio, picked track",
        wide: false,
    },
    // Display
    CellMeta {
        module: "avatar",
        group: Group::Display,
        summary: "A person as a stable pastel circle with their initial.",
        states: "several names, stable colour, empty name",
        wide: false,
    },
    CellMeta {
        module: "badge",
        group: Group::Display,
        summary: "The small marks a card, row or bar carries: watched tick, status dot, label.",
        states: "check, dot, dot_at, label",
        wide: false,
    },
    CellMeta {
        module: "code",
        group: Group::Display,
        summary: "A short code to read off, split in two halves, with its copy button.",
        states: "code, copy button, copied confirmation",
        wide: false,
    },
    CellMeta {
        module: "image",
        group: Group::Display,
        summary: "Server and generated pictures drawn into a rounded rectangle, plus dimming.",
        states: "generated poster, landscape, rounded texture, dimmed",
        wide: false,
    },
    CellMeta {
        module: "mascot",
        group: Group::Display,
        summary: "Mewdusa the jellycat: loader, confused empty face and the watching form face.",
        states: "loader, confused, watching with open/shut eyes and puzzled face",
        wide: false,
    },
    CellMeta {
        module: "state",
        group: Group::Display,
        summary: "What a page shows instead of content: spinner, message, empty and failed.",
        states: "spinner, message, icon_message, empty, error with Retry",
        wide: false,
    },
    // Rows and covers
    CellMeta {
        module: "avatar_row",
        group: Group::Rows,
        summary: "A person or group as one row of a list, with status, remove and action.",
        states: "single account, group stack, status dot, remove, action, person rows",
        wide: false,
    },
    CellMeta {
        module: "card",
        group: Group::Rows,
        summary: "Image-first cards: posters, landscapes, people, chapters and placeholders.",
        states: "poster, selected poster, landscape, landscape_left, person_round, chapter_without_image, placeholder",
        wide: true,
    },
    CellMeta {
        module: "episode_card",
        group: Group::Rows,
        summary: "An episode's still, number and name, synopsis, watched badge and play disc.",
        states: "watched, next with play disc, selected ring",
        wide: true,
    },
    CellMeta {
        module: "hero",
        group: Group::Rows,
        summary: "The item hero: picture, veils, words, actions and progress bar.",
        states: "overline, title, meta, synopsis, Resume and Details actions, progress",
        wide: true,
    },
    CellMeta {
        module: "list_row",
        group: Group::Rows,
        summary: "One-line list rows, plain in a block or sunk on their own, with handles.",
        states: "sunk, compact, numbered, playing, handles, highlighted, ringed",
        wide: false,
    },
    CellMeta {
        module: "media_row",
        group: Group::Rows,
        summary: "An episode or season in a list, a playlist entry, and the player's chapter row.",
        states: "full episode, watched toggle, compact, entry, season, chapter current/not",
        wide: true,
    },
    CellMeta {
        module: "season_line",
        group: Group::Rows,
        summary: "A show's seasons as a poster rail beside the open season's facts and progress.",
        states: "poster rail, open season ring, facts, progress; click a poster",
        wide: true,
    },
    CellMeta {
        module: "shelf",
        group: Group::Rows,
        summary: "A titled horizontal rail of cards with paging arrows and drag.",
        states: "titled shelf, overflowing arrows, see-all link, cards",
        wide: true,
    },
    // Overlays
    CellMeta {
        module: "dialog",
        group: Group::Overlays,
        summary: "A modal dialog in a surface: heading, body and right-aligned actions.",
        states: "open button, modal with notice and row, main and cancel",
        wide: false,
    },
    CellMeta {
        module: "menu",
        group: Group::Overlays,
        summary: "An item's context menu, opened by right-click and carrying real item actions.",
        states: "right-click sample card, item menu entries, picked action",
        wide: false,
    },
    CellMeta {
        module: "popup",
        group: Group::Overlays,
        summary: "The app's popup menu with rows, icons, checks, details, separators and danger.",
        states: "closed, open menu, toggles, checked row, danger row, picked entry",
        wide: false,
    },
    CellMeta {
        module: "sheet",
        group: Group::Overlays,
        summary: "A bottom sheet over the page, with a handle, rows and dismissal.",
        states: "open button, sheet, rows, close on tap",
        wide: false,
    },
    // Player and video
    CellMeta {
        module: "countdown_pill",
        group: Group::Player,
        summary: "The player's countdown pill with a ring over the picture.",
        states: "ring fractions, press to advance, over-video colours",
        wide: false,
    },
    CellMeta {
        module: "prompt",
        group: Group::Player,
        summary: "The player's quiet prompt pill and note with its compact action.",
        states: "quiet pill, note action, press feedback",
        wide: false,
    },
    CellMeta {
        module: "subtitles",
        group: Group::Player,
        summary: "Subtitle cues drawn over the picture, in box or outline style.",
        states: "generated frame, box/outline toggle, cue position and scale",
        wide: true,
    },
    CellMeta {
        module: "video",
        group: Group::Player,
        summary: "The video surface and its sample controller; generated frames stand in for a session.",
        states: "generated frame cycle, play/pause, seek bar, video::import(None)",
        wide: true,
    },
];

/// Whether a cell matches the search needle: its module, readable name, summary, states or group.
pub fn matches(cell: &CellMeta, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    cell.module.contains(needle)
        || cell.human_name().to_lowercase().contains(needle)
        || cell.summary.to_lowercase().contains(needle)
        || cell.states.to_lowercase().contains(needle)
        || cell.group.title().to_lowercase().contains(needle)
        || cell.group.key().contains(needle)
}

/// The matching cells of a group, in catalogue (alphabetical) order.
pub fn visible(group: Group, needle: &str) -> impl Iterator<Item = &'static CellMeta> {
    CATALOGUE
        .iter()
        .filter(move |cell| cell.group == group && matches(cell, needle))
}

/// The number of matching cells in each group, in [`Group::ALL`] order.
pub fn counts(needle: &str) -> [usize; 6] {
    Group::ALL.map(|group| visible(group, needle).count())
}
