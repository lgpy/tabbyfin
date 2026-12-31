//! Terminal playback-end policy shared by UI shells. The shell keeps cast ownership, events,
//! group requests, and wire errors; this module chooses the legal effects without carrying them out.

use crate::syncplay::failure_holds_group_up;

/// A session end that cannot continue local playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    /// A clean stop, including a user stop settled from another outcome.
    Stopped,
    /// A lost stream that will not reconnect, or a playback error.
    Failed,
}

/// The shell effects of a terminal end. `Ended` and `GroupFailed` both emit the normal
/// PlaybackEnded event; `GroupFailed` additionally leaves the group over its loaded entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalDisposition {
    /// A cast/TV owns the player, so its page stays up without a local PlaybackEnded event.
    KeepPlayer,
    /// Emit the normal PlaybackEnded event and no group failure.
    Ended,
    /// Emit PlaybackEnded, then leave the group over this loaded entry.
    GroupFailed(String),
}

/// Chooses terminal effects without carrying them out. Stopped ignores group state and evaluates
/// `cast_owns_player` exactly once. Failed never evaluates that closure: it returns GroupFailed
/// only when `group_item` is the entry `group_loaded` says is loaded here, using the same rule as
/// the shell's group-failure path; a missing or already superseded entry is a normal Ended.
pub fn terminal_disposition(
    kind: TerminalKind,
    group_item: Option<&str>,
    group_loaded: Option<&str>,
    cast_owns_player: impl FnOnce() -> bool,
) -> TerminalDisposition {
    match kind {
        TerminalKind::Stopped => {
            if cast_owns_player() {
                TerminalDisposition::KeepPlayer
            } else {
                TerminalDisposition::Ended
            }
        }
        TerminalKind::Failed => match group_item {
            Some(group_item) if failure_holds_group_up(group_loaded, group_item) => {
                TerminalDisposition::GroupFailed(group_item.to_owned())
            }
            _ => TerminalDisposition::Ended,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::{TerminalDisposition, TerminalKind, terminal_disposition};

    #[test]
    fn stopped_checks_cast_exactly_once_and_ignores_group_failure() {
        let calls = Cell::new(0);
        let cast = || {
            calls.set(calls.get() + 1);
            false
        };
        let ended = terminal_disposition(TerminalKind::Stopped, Some("a"), Some("a"), cast);
        assert_eq!(ended, TerminalDisposition::Ended);
        assert_eq!(calls.get(), 1);

        let keep = terminal_disposition(TerminalKind::Stopped, None, None, || {
            calls.set(calls.get() + 1);
            true
        });
        assert_eq!(keep, TerminalDisposition::KeepPlayer);
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn failed_skips_cast_and_only_the_loaded_entry_leaves_the_group() {
        let calls = Cell::new(0);
        let cast = || {
            calls.set(calls.get() + 1);
            true
        };
        for (group_item, group_loaded, expected) in [
            (None, None, TerminalDisposition::Ended),
            (Some("a"), None, TerminalDisposition::Ended),
            (Some("a"), Some("b"), TerminalDisposition::Ended),
            (Some("a"), Some("a"), TerminalDisposition::GroupFailed("a".to_owned())),
        ] {
            assert_eq!(
                terminal_disposition(TerminalKind::Failed, group_item, group_loaded, cast),
                expected
            );
        }
        assert_eq!(calls.get(), 0, "failed ends never ask about cast ownership");
    }
}
