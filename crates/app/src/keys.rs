//! Every key binding, and who gets a key.
//!
//! Rune routes a press through IME, then the app's key-capture hook, then the focused
//! element's key handlers, then the app's `on_key`, then its built-in focus walk (Tab,
//! arrows, Space/Enter activation). The app's capture hook (wired in `app.rs`) is where this
//! table applies, mirroring who had the keyboard under egui:
//!
//! - **The app**, while no widget is busy with keys: bound presses in the active scopes are
//!   taken by capture and never reach focus handling. This is the browse cursor's world —
//!   Tab is its next section, Enter opens its card, and Rune's own arrow focus walk must not
//!   fight it.
//! - **Widgets**, while one has the keyboard: a text field is focused, or a modal dialog,
//!   menu or popup is open. Capture then takes only the app's own keys (`Scope::App`, the
//!   zoom), which type and press nothing, and lets the rest go to the widget that owns them
//!   (a field's key handler reads its Esc/Down/Enter/Tab; a menu's arrows).
//!
//! The active scopes are the top page's (`Page::scope`), the app's and the shell's. A page
//! without the cursor (Settings) has no scope of its own: capture leaves Tab, the arrows,
//! Space and Enter to Rune's focus handling there, while Esc, Backspace and the first Up
//! (into the bar, `Scope::BarEntry`) still go to the shell.
//!
//! Routing order for a taken press: the app's own (zoom) first, then the page, then the
//! shell's (Back, search). Text typed with nothing focused goes to the page last (the
//! library's letter jump).

use rune::{Key, KeyEvent, Mods};

/// Where a binding applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Whatever is on screen, sign-in included: the app-wide keys (zoom).
    App,
    /// The signed-in frame, under every page.
    Shell,
    /// A page with the browse cursor (`browse::Browse`).
    Browse,
    /// A page without a cursor of its own (Settings, Downloads): Up (and Shift+Tab) leaves it for
    /// the bar, which is how the bar is reached from there. Only those keys: Rune keeps the rest
    /// of its focus walk.
    BarEntry,
    /// The player page.
    Player,
}

/// What a bound key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    // App.
    ZoomIn,
    ZoomOut,
    ResetZoom,
    // Shell.
    Back,
    OpenSearch,
    // Browse.
    Move(crate::browse::Move),
    Activate,
    /// The item page's rows: W toggles the highlighted one watched.
    ToggleWatched,
    /// A playlist's highlighted entry: Alt+Up, Alt+Down and Delete move and remove it.
    MoveEntryUp,
    MoveEntryDown,
    RemoveEntry,
    // Player.
    TogglePause,
    SeekForward,
    SeekBackward,
    VolumeUp,
    VolumeDown,
    ToggleMute,
    NextEpisode,
    PreviousEpisode,
    NextChapter,
    PrevChapter,
    /// The skip button or the up-next card's Play now.
    Skip,
    ToggleFullscreen,
    /// The playback info overlay.
    ToggleInfo,
    /// Fullscreen first, then the up-next card, then stop.
    ExitPlayer,
    SpeedUp,
    SpeedDown,
    SubtitleDelayUp,
    SubtitleDelayDown,
    /// The queue panel.
    ToggleQueue,
    /// Fit, fill, stretch, 16:9, 4:3.
    CycleAspect,
    /// While paused: one frame forward or back.
    FrameForward,
    FrameBack,
    /// Sets the A–B loop's start, then its end, then clears it.
    CycleAbLoop,
}

/// A key in a binding: a named key, or a character as typed (a letter, digit or punctuation
/// mark; case follows the binding's Shift). Rune reports characters layout-dependently
/// (`Key::Text`), and Cmd/Ctrl chords as `Key::Command(char)`, so matching is by character,
/// not by physical key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySpec {
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Enter,
    Escape,
    Backspace,
    Delete,
    Tab,
    PageUp,
    PageDown,
    /// Space, which Rune reports as text.
    Space,
    /// A typed character, lowercase for letters.
    Char(char),
}

/// The modifiers a binding requires. `primary` is Rune's `Mods::cmd`: Ctrl off macOS, Cmd on
/// macOS (and iOS), either on the web.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModsSpec {
    pub shift: bool,
    pub alt: bool,
    pub primary: bool,
}

const NONE: ModsSpec = ModsSpec {
    shift: false,
    alt: false,
    primary: false,
};
const SHIFT: ModsSpec = ModsSpec {
    shift: true,
    alt: false,
    primary: false,
};
const ALT: ModsSpec = ModsSpec {
    shift: false,
    alt: true,
    primary: false,
};
const PRIMARY: ModsSpec = ModsSpec {
    shift: false,
    alt: false,
    primary: true,
};

pub struct Binding {
    pub scope: Scope,
    pub key: KeySpec,
    pub modifiers: ModsSpec,
    pub action: Action,
}

const fn bind(scope: Scope, modifiers: ModsSpec, key: KeySpec, action: Action) -> Binding {
    Binding {
        scope,
        key,
        modifiers,
        action,
    }
}

/// Every key binding. `PRIMARY` is Ctrl, or Cmd on macOS.
pub const BINDINGS: &[Binding] = {
    use crate::browse::Move;
    use Action::*;
    use KeySpec::*;
    use Scope::*;
    &[
        bind(App, PRIMARY, Char('='), ZoomIn),
        // The `+` key itself, and the keypad's.
        bind(App, PRIMARY, Char('+'), ZoomIn),
        bind(App, PRIMARY, Char('-'), ZoomOut),
        bind(App, PRIMARY, Char('0'), ResetZoom),
        bind(Shell, PRIMARY, Char('f'), OpenSearch),
        bind(Shell, NONE, Escape, Back),
        bind(Shell, NONE, Backspace, Back),
        bind(Shell, ALT, ArrowLeft, Back),
        bind(Browse, NONE, ArrowLeft, Move(Move::Left)),
        bind(Browse, NONE, ArrowRight, Move(Move::Right)),
        bind(Browse, NONE, ArrowUp, Move(Move::Up)),
        bind(Browse, NONE, ArrowDown, Move(Move::Down)),
        bind(Browse, NONE, Tab, Move(Move::NextSection)),
        bind(Browse, SHIFT, Tab, Move(Move::PrevSection)),
        bind(Browse, NONE, Enter, Activate),
        // A page without a cursor of its own: the first Up into the bar, as a cursor page's is
        // its last Up.
        bind(BarEntry, NONE, ArrowUp, Move(Move::Up)),
        bind(BarEntry, SHIFT, Tab, Move(Move::PrevSection)),
        // The item page's rows (`views/item/`); other pages leave these unused.
        bind(Browse, NONE, Char('w'), ToggleWatched),
        bind(Browse, ALT, ArrowUp, MoveEntryUp),
        bind(Browse, ALT, ArrowDown, MoveEntryDown),
        bind(Browse, NONE, Delete, RemoveEntry),
        bind(Player, NONE, Space, TogglePause),
        bind(Player, NONE, ArrowRight, SeekForward),
        bind(Player, NONE, ArrowLeft, SeekBackward),
        bind(Player, NONE, ArrowUp, VolumeUp),
        bind(Player, NONE, ArrowDown, VolumeDown),
        bind(Player, NONE, Char('m'), ToggleMute),
        bind(Player, SHIFT, Char('n'), NextEpisode),
        bind(Player, SHIFT, Char('p'), PreviousEpisode),
        bind(Player, NONE, PageDown, NextChapter),
        bind(Player, NONE, PageUp, PrevChapter),
        bind(Player, NONE, Enter, Skip),
        bind(Player, NONE, Char('s'), Skip),
        bind(Player, NONE, Char('f'), ToggleFullscreen),
        bind(Player, NONE, Char('i'), ToggleInfo),
        bind(Player, NONE, Escape, ExitPlayer),
        bind(Player, NONE, Char(']'), SpeedUp),
        bind(Player, NONE, Char('['), SpeedDown),
        bind(Player, NONE, Char('x'), SubtitleDelayUp),
        bind(Player, NONE, Char('z'), SubtitleDelayDown),
        bind(Player, NONE, Char('q'), ToggleQueue),
        bind(Player, NONE, Char('a'), CycleAspect),
        bind(Player, NONE, Char('.'), FrameForward),
        bind(Player, NONE, Char(','), FrameBack),
        bind(Player, NONE, Char('l'), CycleAbLoop),
    ]
};

/// A key press as the capture hook sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Press {
    pub key: Key,
    pub mods: Mods,
}

impl Press {
    /// The press `event` carries. Rune's key hooks only see presses (releases go to their
    /// own hooks), so every event the capture hook gets is one.
    pub fn from_event(event: &KeyEvent) -> Self {
        Self {
            key: event.key.clone(),
            mods: event.mods,
        }
    }

    /// What this press does in `scope`, if it's bound there.
    pub fn action(&self, scope: Scope) -> Option<Action> {
        BINDINGS
            .iter()
            .find(|binding| binding.scope == scope && self.matches(binding))
            .map(|binding| binding.action)
    }

    fn matches(&self, binding: &Binding) -> bool {
        if !self.key_matches(binding) {
            return false;
        }
        let want = binding.modifiers;
        // Modifiers must match exactly (Alt+Left is Back, Left alone moves the cursor), except
        // on punctuation, which some layouts only type with Shift or AltGr.
        let logical = matches!(binding.key, KeySpec::Char('[' | ']' | '+' | '-' | '='));
        self.mods.alt == want.alt && self.mods.cmd == want.primary && (logical || self.mods.shift == want.shift)
    }

    fn key_matches(&self, binding: &Binding) -> bool {
        match binding.key {
            KeySpec::ArrowLeft => self.key == Key::Left,
            KeySpec::ArrowRight => self.key == Key::Right,
            KeySpec::ArrowUp => self.key == Key::Up,
            KeySpec::ArrowDown => self.key == Key::Down,
            KeySpec::Enter => self.key == Key::Enter,
            KeySpec::Escape => self.key == Key::Escape,
            KeySpec::Backspace => self.key == Key::Backspace,
            KeySpec::Delete => self.key == Key::Delete,
            KeySpec::Tab => self.key == Key::Tab,
            KeySpec::PageUp => self.key == Key::PageUp,
            KeySpec::PageDown => self.key == Key::PageDown,
            KeySpec::Space => self.key == Key::Text(" ".into()),
            KeySpec::Char(c) => self.char_matches(c, binding.modifiers),
        }
    }

    fn char_matches(&self, c: char, want: ModsSpec) -> bool {
        if want.primary {
            // Primary chords arrive as `Key::Command(char)` (lowercased). The zoom-in keys are
            // the exception that proves it: `=` and `+` are the same key with and without
            // Shift on most layouts, and either spelling zooms in.
            let lower = c.to_ascii_lowercase();
            return self.is_command(lower)
                || (lower == '=' && self.is_command('+'))
                || (lower == '+' && self.is_command('='));
        }
        // A typed character, in the case the binding's Shift asks for: `W` (no shift, the
        // letter as typed) against `N` (Shift+N). Punctuation has no case, and layouts that
        // need Shift to type it are matched anyway (see `matches`).
        let expected: String = if want.shift {
            c.to_uppercase().collect()
        } else {
            c.to_lowercase().collect()
        };
        matches!(&self.key, Key::Text(t) if *t == expected)
    }

    fn is_command(&self, c: char) -> bool {
        match &self.key {
            Key::Command(k) => *k == c,
            Key::Text(t) => c == ' ' && t == " " && self.mods.cmd,
            _ => false,
        }
    }

    /// The text this press types, when it is one printable character with no chord modifier
    /// held: what the page's letter jump reads. Chords (Ctrl/Cmd, Alt) type nothing.
    pub fn typed_char(&self) -> Option<char> {
        if self.mods.cmd || self.mods.alt || self.mods.ctrl {
            return None;
        }
        match &self.key {
            Key::Text(t) => {
                let mut chars = t.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) if !c.is_control() => Some(c),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use rune::{Key, Mods};

    use super::{Action, Press, Scope};
    use crate::browse::Move;

    fn press(key: Key, mods: Mods) -> Press {
        Press { key, mods }
    }

    fn text(c: char) -> Key {
        Key::Text(c.to_string())
    }

    const NONE: Mods = Mods {
        shift: false,
        alt: false,
        ctrl: false,
        cmd: false,
        logo: false,
    };
    const ALT: Mods = Mods { alt: true, ..NONE };
    const SHIFT: Mods = Mods { shift: true, ..NONE };
    /// Ctrl off macOS, as Rune reports it: `cmd` repeated alongside `ctrl`.
    const CTRL: Mods = Mods {
        ctrl: true,
        cmd: true,
        ..NONE
    };
    /// Cmd on macOS, as Rune reports it: `cmd` with `logo`.
    const CMD: Mods = Mods {
        logo: true,
        cmd: true,
        ..NONE
    };

    #[test]
    fn modifiers_tell_bindings_apart() {
        assert_eq!(press(Key::Left, ALT).action(Scope::Shell), Some(Action::Back));
        assert_eq!(press(Key::Left, ALT).action(Scope::Browse), None);
        assert_eq!(
            press(Key::Left, NONE).action(Scope::Browse),
            Some(Action::Move(Move::Left))
        );
        assert_eq!(
            press(Key::Tab, SHIFT).action(Scope::Browse),
            Some(Action::Move(Move::PrevSection))
        );
        assert_eq!(press(text('n'), NONE).action(Scope::Player), None);
    }

    #[test]
    fn ctrl_f_is_search_where_ctrl_is_command() {
        for mods in [CTRL, CMD] {
            assert_eq!(
                press(Key::Command('f'), mods).action(Scope::Shell),
                Some(Action::OpenSearch)
            );
            assert_eq!(press(text('f'), NONE).action(Scope::Shell), None);
        }
    }

    #[test]
    fn the_item_pages_row_keys_are_the_browsers_alone() {
        assert_eq!(
            press(text('w'), NONE).action(Scope::Browse),
            Some(Action::ToggleWatched)
        );
        assert_eq!(press(Key::Up, ALT).action(Scope::Browse), Some(Action::MoveEntryUp));
        assert_eq!(press(Key::Down, ALT).action(Scope::Browse), Some(Action::MoveEntryDown));
        assert_eq!(
            press(Key::Delete, NONE).action(Scope::Browse),
            Some(Action::RemoveEntry)
        );
        // Plain Up stays the cursor's, and Alt+Up isn't Up.
        assert_eq!(press(Key::Up, NONE).action(Scope::Browse), Some(Action::Move(Move::Up)));
        // The rows' keys are the browsing pages' alone.
        assert_eq!(press(text('w'), NONE).action(Scope::Player), None);
        assert_eq!(press(Key::Delete, NONE).action(Scope::Shell), None);
        assert_eq!(press(text('w'), NONE).action(Scope::Shell), None);
    }

    #[test]
    fn q_opens_the_queue_in_the_player_alone() {
        assert_eq!(press(text('q'), NONE).action(Scope::Player), Some(Action::ToggleQueue));
        assert_eq!(press(text('q'), NONE).action(Scope::Browse), None);
        assert_eq!(press(text('q'), NONE).action(Scope::Shell), None);
    }

    #[test]
    fn shift_n_is_the_next_episode() {
        assert_eq!(press(text('N'), SHIFT).action(Scope::Player), Some(Action::NextEpisode));
        assert_eq!(press(text('n'), NONE).action(Scope::Player), None);
    }

    #[test]
    fn punctuation_ignores_the_shift_a_layout_needs() {
        assert_eq!(press(text(']'), SHIFT).action(Scope::Player), Some(Action::SpeedUp));
    }

    #[test]
    fn the_zoom_keys_are_primary_and_minus_and_equal() {
        for mods in [CTRL, CMD] {
            assert_eq!(press(Key::Command('='), mods).action(Scope::App), Some(Action::ZoomIn));
            // The same key shifted (`+`) zooms in too, whichever spelling arrives.
            let shifted = Mods { shift: true, ..mods };
            assert_eq!(
                press(Key::Command('+'), shifted).action(Scope::App),
                Some(Action::ZoomIn)
            );
            assert_eq!(
                press(Key::Command('='), shifted).action(Scope::App),
                Some(Action::ZoomIn)
            );
            assert_eq!(
                press(Key::Command('0'), mods).action(Scope::App),
                Some(Action::ResetZoom)
            );
            assert_eq!(press(Key::Command('-'), mods).action(Scope::App), Some(Action::ZoomOut));
        }
        // No modifier, no zoom: `=` and `-` are ordinary keys elsewhere.
        assert_eq!(press(text('='), NONE).action(Scope::App), None);
    }

    #[test]
    fn typed_char_excludes_chords() {
        assert_eq!(press(text('a'), NONE).typed_char(), Some('a'));
        assert_eq!(press(text('A'), SHIFT).typed_char(), Some('A'));
        assert_eq!(press(Key::Command('a'), CTRL).typed_char(), None);
        assert_eq!(press(Key::Left, NONE).typed_char(), None);
    }
}
