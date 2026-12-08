//! Dev aids in debug builds, for driving the app without touching the desktop's mouse or
//! keyboard (dev/README.md).
//!
//! - `TABBYFIN_KEYS="down right enter wait escape"` presses keys after startup, on any screen
//!   (sign-in too). `wait` pauses for a second; `down*40` presses a key 40 times, 30 ms apart
//!   (a held key, roughly). Keys are named `ctrl-f`, `shift-tab`, `alt-left`, `pageup`, `]`,
//!   `a`. They're sent through Rune's Tx::send_key from the app's poll hook, so they take the
//!   same path as real keys (the key capture in app.rs), and printable ones type their text
//!   into a focused field. One press per poll pass at most, so a script held back while the
//!   window wasn't drawn plays out one key per frame rather than all at once.
//! - `TABBYFIN_ROUTE` opens a page on top of Home at startup ([`Start`]).

use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods, Tx};

use crate::nav::Route;

/// Time for the window to open and the session to restore before the first key.
const FIRST_KEY_AFTER: Duration = Duration::from_secs(3);
const WAIT: Duration = Duration::from_secs(1);
/// Between the presses of `key*N`.
const REPEAT_EVERY: Duration = Duration::from_millis(30);
/// After each key (or its last repeat), for its effect to show.
const BETWEEN_KEYS: Duration = Duration::from_millis(250);

/// The `TABBYFIN_KEYS` script, played against the clock.
#[cfg(debug_assertions)]
pub struct KeyScript {
    start: Instant,
    /// Each press and when it's due after `start`, in order.
    presses: Vec<(Duration, ScriptKey)>,
    next: usize,
}

#[cfg(debug_assertions)]
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptKey {
    key: Key,
    mods: Mods,
    /// Logged on the first press: the key as written, and how many times.
    log: Option<String>,
}

#[cfg(debug_assertions)]
impl KeyScript {
    /// The script from `TABBYFIN_KEYS`, timed from now.
    pub fn from_env() -> Option<Self> {
        let script = std::env::var("TABBYFIN_KEYS").ok()?;
        Some(Self {
            start: Instant::now(),
            presses: schedule(&script),
            next: 0,
        })
    }

    /// The next press that's due, taken out of the script. At most one per poll pass.
    pub fn take_due(&mut self) -> Option<ScriptKey> {
        let (at, press) = self.presses.get(self.next)?;
        if *at > self.start.elapsed() {
            return None;
        }
        if let Some(log) = &press.log {
            tracing::info!("debug key: {log}");
        }
        self.next += 1;
        Some(press.clone())
    }

    /// When the next press is due, for the app to wake up then.
    pub fn next_due(&self) -> Option<Instant> {
        self.presses.get(self.next).map(|(at, _)| self.start + *at)
    }
}

#[cfg(debug_assertions)]
impl ScriptKey {
    /// Presses the key through Rune's send_key, as a person at the keyboard would (the
    /// capture hook and any focused field see it as a real press).
    pub fn send(&self, tx: &mut Tx) {
        tx.send_key(KeyEvent {
            key: self.key.clone(),
            mods: self.mods,
        });
    }
}

/// Every press of `script` with its time from the start.
#[cfg(debug_assertions)]
fn schedule(script: &str) -> Vec<(Duration, ScriptKey)> {
    let mut at = FIRST_KEY_AFTER;
    let mut presses = Vec::new();
    for word in script.split_whitespace() {
        if word == "wait" {
            at += WAIT;
            continue;
        }
        let (spec, times) = match word.split_once('*') {
            Some((spec, times)) => (spec, times.parse().unwrap_or(1)),
            None => (word, 1),
        };
        let Some((key, mods)) = parse_key(spec) else {
            tracing::warn!("bad debug key {spec:?}");
            at += BETWEEN_KEYS;
            continue;
        };
        for i in 0..times {
            if i > 0 {
                at += REPEAT_EVERY;
            }
            let log = (i == 0).then(|| format!("{spec} x{times}"));
            presses.push((
                at,
                ScriptKey {
                    key: key.clone(),
                    mods,
                    log,
                },
            ));
        }
        at += BETWEEN_KEYS;
    }
    presses
}

/// A key from its name: modifiers joined with `-` (`ctrl`, `alt`, `shift`, `cmd`, and
/// `secondary` for Cmd on macOS and Ctrl elsewhere), then the key. Modifiers come out as the
/// platform reports them (primary repeated as `cmd`), so bindings match as they do for real
/// keys.
#[cfg(debug_assertions)]
fn parse_key(spec: &str) -> Option<(Key, Mods)> {
    let mac = cfg!(target_os = "macos");
    let mut mods = Mods::default();
    let mut rest = spec;
    // `ctrl--` is Ctrl and the minus key.
    while let Some((modifier, tail)) = rest.split_once('-')
        && !tail.is_empty()
    {
        match modifier {
            "ctrl" | "control" => {
                mods.ctrl = true;
                mods.cmd |= !mac;
            }
            "alt" | "option" => mods.alt = true,
            "shift" => mods.shift = true,
            "cmd" | "super" | "win" => {
                mods.logo = true;
                mods.cmd |= mac;
            }
            "secondary" => {
                mods.cmd = true;
                mods.logo = mac;
                mods.ctrl |= !mac;
            }
            _ => return None,
        }
        rest = tail;
    }
    let key = match rest {
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Text(" ".into()),
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        name if name.len() > 1 && name.starts_with('f') && name[1..].bytes().all(|b| b.is_ascii_digit()) => {
            let n: u8 = name[1..].parse().ok()?;
            if (1..=24).contains(&n) {
                Key::Function(n)
            } else {
                return None;
            }
        }
        name if name.chars().count() == 1 => {
            let c = name.chars().next().expect("one char");
            if mods.cmd {
                // A primary chord arrives as Command(char), as a real one does.
                Key::Command(c.to_ascii_lowercase())
            } else {
                let typed = if mods.shift {
                    c.to_uppercase().collect::<String>()
                } else {
                    c.to_string()
                };
                Key::Text(typed)
            }
        }
        _ => return None,
    };
    Some((key, mods))
}

/// What `TABBYFIN_ROUTE` asks for at startup.
#[cfg(debug_assertions)]
#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    /// `search:<term>`: types `term` into the search box.
    Search(String),
    /// `settings`, `item:<id>`, `person:<id>`, or `library:<id>[:movies|tvshows]`, opened on
    /// top of Home.
    Open(Route),
    /// `play:<id>[:<audio index>[:<subtitle index or -1>[:<media source id>]]]`: opens the
    /// item and plays it from its resume point. Empty fields keep the defaults.
    Play {
        id: String,
        audio: Option<i32>,
        subtitle: Option<i32>,
        source: Option<String>,
    },
}

#[cfg(debug_assertions)]
impl Start {
    pub fn from_env() -> Option<Self> {
        Self::parse(&std::env::var("TABBYFIN_ROUTE").ok()?)
    }

    fn parse(value: &str) -> Option<Self> {
        use jellyfin::models::CollectionType;

        if let Some(term) = value.strip_prefix("search:") {
            return Some(Start::Search(term.to_owned()));
        }
        let mut parts = value.split(':');
        match (parts.next()?, parts.next()) {
            ("settings", _) => Some(Start::Open(Route::Settings)),
            ("downloads", _) => Some(Start::Open(Route::Downloads)),
            ("item", Some(id)) => Some(Start::Open(Route::Item {
                id: id.into(),
                name: "Item".into(),
            })),
            ("play", Some(id)) => {
                let rest: Vec<&str> = parts.collect();
                let index = |i: usize| rest.get(i).and_then(|part| part.parse().ok());
                Some(Start::Play {
                    id: id.into(),
                    audio: index(0),
                    subtitle: index(1),
                    source: rest.get(2).filter(|s| !s.is_empty()).map(|s| s.to_string()),
                })
            }
            ("library", Some(id)) => Some(Start::Open(Route::Library {
                id: id.into(),
                name: "Library".into(),
                collection_type: match parts.next() {
                    Some("movies") => Some(CollectionType::Movies),
                    Some("tvshows") => Some(CollectionType::TvShows),
                    _ => None,
                },
                newest_first: false,
            })),
            ("person", Some(id)) => Some(Start::Open(Route::Person {
                id: id.into(),
                name: "Person".into(),
                from: None,
            })),
            _ => None,
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use std::time::{Duration, Instant};

    use rune::{Key, Mods};

    use super::{KeyScript, Start, parse_key, schedule};
    use crate::nav::Route;

    #[test]
    fn keys_parse_as_main_named_them() {
        assert_eq!(parse_key("down"), Some((Key::Down, Mods::default())));
        let (key, mods) = parse_key("shift-tab").unwrap();
        assert_eq!(key, Key::Tab);
        assert!(mods.shift);
        let (key, mods) = parse_key("alt-left").unwrap();
        assert_eq!(key, Key::Left);
        assert!(mods.alt);
        assert_eq!(parse_key("pagedown").map(|(k, _)| k), Some(Key::PageDown));
        assert_eq!(parse_key("]"), Some((Key::Text("]".into()), Mods::default())));
        assert_eq!(parse_key("a"), Some((Key::Text("a".into()), Mods::default())));
        let (key, mods) = parse_key("shift-n").unwrap();
        assert_eq!(key, Key::Text("N".into()));
        assert!(mods.shift);
        assert_eq!(
            parse_key("space"),
            Some((Key::Text(" ".into()), Mods::default()))
        );
        assert_eq!(parse_key("f5").map(|(k, _)| k), Some(Key::Function(5)));
        assert_eq!(parse_key("nonsense"), None);
        assert_eq!(parse_key("hyper-a"), None);
    }

    #[test]
    fn ctrl_types_nothing_and_is_command_outside_macos() {
        let (key, mods) = parse_key("ctrl-f").unwrap();
        assert_eq!(key, Key::Command('f'));
        assert!(mods.ctrl);
        assert_eq!(mods.cmd, !cfg!(target_os = "macos"));
        let (key, mods) = parse_key("ctrl--").unwrap();
        assert_eq!(key, Key::Command('-'));
        assert!(mods.ctrl);
    }

    #[test]
    fn the_script_keeps_mains_timing() {
        let at: Vec<Duration> = schedule("right wait enter*3 bogus escape")
            .into_iter()
            .map(|(at, _)| at)
            .collect();
        let ms = Duration::from_millis;
        assert_eq!(
            at,
            [
                ms(3000),
                // 250 ms after `right`, then the second's wait.
                ms(4250),
                ms(4280),
                ms(4310),
                // A bad key still takes its turn.
                ms(4810),
            ]
        );
    }

    #[test]
    fn a_press_is_taken_once_and_only_when_it_is_due() {
        let mut script = KeyScript {
            start: Instant::now(),
            presses: schedule("down"),
            next: 0,
        };
        // The first key waits for the window to open (`FIRST_KEY_AFTER`).
        assert!(script.take_due().is_none());
        script.start -= Duration::from_secs(4);
        let press = script.take_due().expect("due after the first delay");
        assert_eq!(press.key, Key::Down);
        assert!(script.take_due().is_none());
    }

    #[test]
    fn routes_parse() {
        assert_eq!(Start::parse("search:test"), Some(Start::Search("test".into())));
        assert_eq!(Start::parse("settings"), Some(Start::Open(Route::Settings)));
        assert_eq!(Start::parse("downloads"), Some(Start::Open(Route::Downloads)));
        assert_eq!(
            Start::parse("play:abc::-1"),
            Some(Start::Play {
                id: "abc".into(),
                audio: None,
                subtitle: Some(-1),
                source: None,
            })
        );
        assert_eq!(
            Start::parse("play:abc:1:2:src"),
            Some(Start::Play {
                id: "abc".into(),
                audio: Some(1),
                subtitle: Some(2),
                source: Some("src".into()),
            })
        );
        assert!(matches!(
            Start::parse("library:lib:movies"),
            Some(Start::Open(Route::Library {
                collection_type: Some(jellyfin::models::CollectionType::Movies),
                ..
            }))
        ));
        assert_eq!(
            Start::parse("person:abc"),
            Some(Start::Open(Route::Person {
                id: "abc".into(),
                name: "Person".into(),
                from: None,
            }))
        );
        assert_eq!(Start::parse("item"), None);
        assert_eq!(Start::parse("nowhere"), None);
    }
}