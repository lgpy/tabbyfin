//! Headless Rune harness for the core download store's on-disk shape.
//!
//! This is a persistence harness, not a production Downloads page or offline player. The shell
//! supplies the fixture inputs — a temp root folder, an account key, an item id, and the
//! persisted values — and the fixture keys W/R drive the real core functions: `safe_name` for
//! the account/item folder names (the same sanitization `account_dir`/`item_dir` apply under
//! `config::downloads_dir()`), and `write_json`/`read_json` for the round-trips. The view
//! projects the resulting relative paths and decoded values into real Rune elements. W/R are
//! fixture inputs, not proposed production bindings.
//!
//! UNRUN boundaries, explicit:
//! - no real download or transfer, no `.part` resume loop, and no media file is ever created;
//! - no real Jellyfin server: every `BaseItemDto`/`MediaSourceInfo` is a local fixture;
//! - `account_dir`/`item_dir` are exercised read-only for their path layout: their base folder
//!   comes from the process-global `TABBYFIN_DOWNLOADS_DIR`/`TABBYFIN_CONFIG_DIR`, which this
//!   harness never sets, so every write goes to an explicit temp path instead;
//! - no windowed Rune run, GPU, or physical input: the headless runtime only; no Linux, macOS,
//!   or Android;
//! - these are fixture inputs, not production bindings.

use std::path::{Path, PathBuf};

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::downloads::{
    INDEX_FILE, ITEM_FILE, Index, LocalItem, PENDING_FILE, PendingReport, SavedState, read_json, safe_name, write_json,
};

/// Shell-supplied fixture inputs and the store results projected from them.
#[derive(Default)]
pub struct State {
    /// The temp root the shell picked for this run; every write stays under it.
    pub root: PathBuf,
    /// The fixture account key (`<server id>/<user id>`) and item id.
    pub account: String,
    pub item_id: String,
    /// The fixture persisted values, built by the tests.
    pub local_item: Option<LocalItem>,
    pub index: Option<Index>,
    pub saved_state: Option<SavedState>,
    /// Results of the last W/R fixture key, projected into elements by the view.
    written: Vec<String>,
    decoded: Vec<String>,
}

/// The persisted tag of a `SavedState`, as its `state` key serializes it.
fn state_tag(state: &SavedState) -> &'static str {
    match state {
        SavedState::Queued => "queued",
        SavedState::Paused => "paused",
        SavedState::Failed { .. } => "failed",
    }
}

impl State {
    /// The account folder `account_dir` would use, under the shell's temp root instead of the
    /// process-global downloads directory.
    fn account_folder(&self) -> PathBuf {
        self.root.join(safe_name(&self.account))
    }

    fn item_folder(&self) -> PathBuf {
        self.account_folder().join(safe_name(&self.item_id))
    }

    /// The path relative to the shell's root, with `/` separators on every platform.
    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .expect("a path under the shell's root")
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// W: writes each fixture value through the real `write_json`, under the shell's temp root
    /// with the same folder layout `account_dir`/`item_dir` produce.
    fn write(&mut self) -> bool {
        let mut written = Vec::new();
        if let Some(item) = &self.local_item {
            let path = self.item_folder().join(ITEM_FILE);
            if write_json(&path, item).is_ok() {
                written.push(self.relative(&path));
            }
        }
        if let Some(index) = &self.index {
            let path = self.account_folder().join(INDEX_FILE);
            if write_json(&path, index).is_ok() {
                written.push(self.relative(&path));
            }
        }
        if let Some(state) = &self.saved_state {
            // No production file persists a `SavedState` on its own — it rides inside
            // `index.json` entries — so this fixture path only exercises the standalone
            // round-trip.
            let path = self.account_folder().join("state.json");
            if write_json(&path, state).is_ok() {
                written.push(self.relative(&path));
            }
        }
        let ok = !written.is_empty();
        self.written = written;
        ok
    }

    /// R: reads the files back through the real `read_json` and projects what each decode
    /// found; a file that is not there projects as missing (`read_json` answers `None` for it).
    fn read(&mut self) -> bool {
        let mut decoded = Vec::new();
        match read_json::<LocalItem>(&self.item_folder().join(ITEM_FILE)) {
            Some(item) => {
                decoded.push(format!("file-{}", item.file));
                decoded.push(format!("size-{}", item.size));
                decoded.push(format!(
                    "series-{}",
                    if item.series.is_some() { "present" } else { "absent" }
                ));
                decoded.push(format!(
                    "verified-{}",
                    if item.verified_size.is_some() {
                        "present"
                    } else {
                        "absent"
                    }
                ));
                decoded.push(format!("subtitles-{}", item.subtitles.len()));
            }
            None => decoded.push("item-missing".to_owned()),
        }
        match read_json::<Index>(&self.account_folder().join(INDEX_FILE)) {
            Some(index) => {
                decoded.push(format!("entries-{}", index.entries.len()));
                for (position, entry) in index.entries.iter().enumerate() {
                    decoded.push(format!("entry-{position}-{}", state_tag(&entry.state)));
                    if let Some(source) = &entry.media_source_id {
                        decoded.push(format!("entry-{position}-source-{source}"));
                    }
                }
            }
            None => decoded.push("index-missing".to_owned()),
        }
        match read_json::<SavedState>(&self.account_folder().join("state.json")) {
            Some(state) => decoded.push(format!("saved-{}", state_tag(&state))),
            None => decoded.push("saved-missing".to_owned()),
        }
        // `pending.json`, which this harness never writes: the missing-file answer.
        if read_json::<Vec<PendingReport>>(&self.account_folder().join(PENDING_FILE)).is_none() {
            decoded.push("pending-missing".to_owned());
        }
        self.decoded = decoded;
        true
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for path in &state.written {
        page = page.child(text(path.as_str()).key(format!("written-{path}")));
    }
    for value in &state.decoded {
        page = page.child(text(value.as_str()).key(format!("decoded-{value}")));
    }
    page
}

/// W/R only map fixture input to the shared store interfaces.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Text(key) if key == "w" => state.write(),
        Key::Text(key) if key == "r" => state.read(),
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune download store harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use jellyfin::models::{BaseItemDto, MediaSourceInfo};
    use rune::{Env, Mods};
    use serde_json::json;
    use tabbyfin_core::downloads::{
        INDEX_FILE, ITEM_FILE, Index, IndexEntry, LocalItem, LocalSubtitle, SavedState, account_dir, item_dir,
        read_json, safe_name,
    };

    use super::*;

    const ACCOUNT: &str = "server/user";
    const ITEM_ID: &str = "item-1";

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    /// A unique per-test temp root, removed on drop. No process-global directory override is
    /// touched: every path goes to the core helpers explicitly.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "tabbyfin-rune-download-store-{}-{name}-{sequence}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a temporary root");
            Self(path)
        }

        fn join(&self, relative: &str) -> PathBuf {
            self.0.join(relative)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn item_dto(id: &str, name: &str) -> BaseItemDto {
        serde_json::from_value(json!({ "Id": id, "Name": name })).expect("a fixture item")
    }

    fn source(id: &str) -> MediaSourceInfo {
        serde_json::from_value(json!({ "Id": id, "Container": "mkv", "Size": 99_000 })).expect("a fixture source")
    }

    fn local_item() -> LocalItem {
        LocalItem {
            item: item_dto(ITEM_ID, "Arrival"),
            series: None,
            source: source("source-1"),
            subtitles: vec![LocalSubtitle {
                index: 3,
                file: "sub-3.srt".to_owned(),
            }],
            segments: Vec::new(),
            primary_image: None,
            backdrop_image: None,
            file: "media.mkv".to_owned(),
            size: 12_345,
            verified_size: None,
        }
    }

    fn index() -> Index {
        Index {
            entries: vec![
                IndexEntry {
                    item: item_dto("item-1", "Arrival"),
                    state: SavedState::Queued,
                    media_source_id: None,
                },
                IndexEntry {
                    item: item_dto("item-2", "Dune"),
                    state: SavedState::Paused,
                    media_source_id: Some("source-2".to_owned()),
                },
            ],
        }
    }

    fn runtime(state: State) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(state)
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn press(rt: &mut rune::Runtime<State>, key: &str) {
        rt.key(KeyEvent {
            key: Key::Text(key.to_owned()),
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    /// The keys at one indentation level of a pretty-printed JSON object, in file order.
    fn keys_at_indent(text: &str, indent: usize) -> Vec<String> {
        let prefix = format!("{}\"", " ".repeat(indent));
        text.lines()
            .filter_map(|line| {
                let rest = line.strip_prefix(&prefix)?;
                let end = rest.find('"')?;
                Some(rest[..end].to_owned())
            })
            .collect()
    }

    #[test]
    fn w_then_r_round_trip_the_local_item_with_its_exact_on_disk_shape() {
        let temp = TempDir::new("local-item");
        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            item_id: ITEM_ID.to_owned(),
            local_item: Some(local_item()),
            ..State::default()
        });

        press(&mut rt, "w");
        let relative = format!("{}/{}/{ITEM_FILE}", safe_name(ACCOUNT), safe_name(ITEM_ID));
        assert_eq!(keys(&rt, "written-"), [format!("written-{relative}")]);

        // The real helpers lay the same folders out under their own base. That base comes from
        // the process-global downloads/config directory, which this harness never overrides, so
        // the layout is checked on the path tail only, read-only.
        assert_eq!(safe_name(ACCOUNT), "server_user");
        assert_eq!(safe_name("../../etc"), "______etc");
        assert_eq!(safe_name(""), "unknown");
        assert!(account_dir(ACCOUNT).ends_with(safe_name(ACCOUNT)));
        let mut tail = PathBuf::from(safe_name(ACCOUNT));
        tail.push(safe_name(ITEM_ID));
        assert!(item_dir(ACCOUNT, ITEM_ID).ends_with(tail));

        // The exact on-disk shape: field names and order as serialized, the `default` fields
        // present, and `verified_size` skipped while it is None.
        let path = temp.join(&relative);
        let text = std::fs::read_to_string(&path).expect("the written item.json");
        assert_eq!(
            keys_at_indent(&text, 2),
            [
                "item",
                "series",
                "source",
                "subtitles",
                "segments",
                "primary_image",
                "backdrop_image",
                "file",
                "size",
            ],
            "the serialized field order; verified_size is skipped while None"
        );
        assert!(!text.contains("verified_size"));
        assert!(text.contains("\"series\": null"));
        assert!(text.contains("\"primary_image\": null"));
        assert!(text.contains("\"backdrop_image\": null"));
        assert!(text.contains("\"segments\": []"));
        assert!(text.contains("\"index\": 3"));
        assert!(text.contains("\"file\": \"sub-3.srt\""));
        assert!(text.contains("\"file\": \"media.mkv\""));
        assert!(text.contains("\"size\": 12345"));
        assert!(text.contains("\"Container\": \"mkv\""));
        assert!(text.contains("\"Size\": 99000"));

        // `write_json` renames its temp file over the target: nothing but `item.json` is left.
        let names: Vec<_> = std::fs::read_dir(path.parent().expect("the item folder"))
            .expect("the item folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from(ITEM_FILE)]);

        press(&mut rt, "r");
        assert_eq!(
            keys(&rt, "decoded-"),
            [
                "decoded-file-media.mkv",
                "decoded-size-12345",
                "decoded-series-absent",
                "decoded-verified-absent",
                "decoded-subtitles-1",
                "decoded-index-missing",
                "decoded-saved-missing",
                "decoded-pending-missing",
            ]
        );

        // Semantic round-trip on top of the exact shape.
        let read_back: LocalItem = read_json(&path).expect("the item.json decodes");
        assert_eq!(
            serde_json::to_value(&read_back).expect("the read-back value"),
            serde_json::to_value(local_item()).expect("the fixture value")
        );
    }

    #[test]
    fn a_legacy_item_json_decodes_with_the_absent_fields_defaults() {
        let temp = TempDir::new("legacy-item");
        // A fixture of an `item.json` from before `series`/`verified_size` existed, written by
        // hand exactly as an old version left it — not through `write_json`.
        let folder = temp.join(&format!("{}/{}", safe_name(ACCOUNT), safe_name(ITEM_ID)));
        std::fs::create_dir_all(&folder).expect("the item folder");
        let path = folder.join(ITEM_FILE);
        std::fs::write(
            &path,
            format!(
                "{{\n  \"item\": {{\"Id\": \"{ITEM_ID}\"}},\n  \"source\": {{\"Id\": \"source-1\"}},\n  \"file\": \"media.mkv\",\n  \"size\": 12345\n}}"
            ),
        )
        .expect("the legacy fixture");

        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            item_id: ITEM_ID.to_owned(),
            ..State::default()
        });
        press(&mut rt, "r");
        assert_eq!(
            keys(&rt, "decoded-"),
            [
                "decoded-file-media.mkv",
                "decoded-size-12345",
                "decoded-series-absent",
                "decoded-verified-absent",
                "decoded-subtitles-0",
                "decoded-index-missing",
                "decoded-saved-missing",
                "decoded-pending-missing",
            ]
        );

        let decoded: LocalItem = read_json(&path).expect("the legacy item.json decodes");
        assert!(decoded.series.is_none());
        assert!(decoded.verified_size.is_none());
        assert!(decoded.subtitles.is_empty());
        assert!(decoded.segments.is_empty());
        assert!(decoded.primary_image.is_none());
        assert!(decoded.backdrop_image.is_none());
        assert_eq!(decoded.file, "media.mkv");
        assert_eq!(decoded.size, 12_345);
        assert_eq!(decoded.item.id, ITEM_ID);

        // Re-serializing the decoded value writes the defaulted fields back out — `series` as
        // null — and still skips `verified_size` while it is None.
        rt.update(move |state, _| state.local_item = Some(decoded));
        press(&mut rt, "w");
        let text = std::fs::read_to_string(&path).expect("the re-written item.json");
        assert_eq!(
            keys_at_indent(&text, 2),
            [
                "item",
                "series",
                "source",
                "subtitles",
                "segments",
                "primary_image",
                "backdrop_image",
                "file",
                "size",
            ],
            "the defaulted fields are written back out; verified_size is still skipped"
        );
        assert!(text.contains("\"series\": null"));
        assert!(!text.contains("verified_size"));

        rt.update(|state, _| {
            if let Some(item) = &mut state.local_item {
                item.verified_size = Some(12_345);
            }
        });
        press(&mut rt, "w");
        let text = std::fs::read_to_string(&path).expect("the item.json with a verified size");
        assert_eq!(
            keys_at_indent(&text, 2),
            [
                "item",
                "series",
                "source",
                "subtitles",
                "segments",
                "primary_image",
                "backdrop_image",
                "file",
                "size",
                "verified_size",
            ],
            "verified_size serializes after size once it is set"
        );
        assert!(text.contains("\"verified_size\": 12345"));

        press(&mut rt, "r");
        assert!(keys(&rt, "decoded-").contains(&"decoded-verified-present".to_owned()));
    }

    #[test]
    fn w_then_r_round_trip_an_index_with_two_entries_and_a_saved_state() {
        let temp = TempDir::new("index");
        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            item_id: ITEM_ID.to_owned(),
            index: Some(index()),
            saved_state: Some(SavedState::Failed {
                message: "disk full".to_owned(),
            }),
            ..State::default()
        });

        press(&mut rt, "w");
        assert_eq!(
            keys(&rt, "written-"),
            [
                format!("written-{}/{INDEX_FILE}", safe_name(ACCOUNT)),
                format!("written-{}/state.json", safe_name(ACCOUNT)),
            ]
        );

        // The exact `index.json` shape: one `entries` array, and each entry serializes `item`,
        // `state`, and `media_source_id` only when it is set.
        let index_path = temp.join(&format!("{}/{INDEX_FILE}", safe_name(ACCOUNT)));
        let text = std::fs::read_to_string(&index_path).expect("the written index.json");
        assert_eq!(keys_at_indent(&text, 2), ["entries"]);
        assert_eq!(
            keys_at_indent(&text, 6),
            ["item", "state", "item", "state", "media_source_id"],
            "the first entry skips media_source_id while it is None"
        );
        assert!(text.contains("\"state\": \"queued\""));
        assert!(text.contains("\"state\": \"paused\""));
        assert!(text.contains("\"media_source_id\": \"source-2\""));

        // The standalone `SavedState` fixture file, exact text: the tag key first, then the
        // variant's fields.
        let state_path = temp.join(&format!("{}/state.json", safe_name(ACCOUNT)));
        let text = std::fs::read_to_string(&state_path).expect("the written state.json");
        assert_eq!(text, "{\n  \"state\": \"failed\",\n  \"message\": \"disk full\"\n}");

        press(&mut rt, "r");
        assert_eq!(
            keys(&rt, "decoded-"),
            [
                "decoded-item-missing",
                "decoded-entries-2",
                "decoded-entry-0-queued",
                "decoded-entry-1-paused",
                "decoded-entry-1-source-source-2",
                "decoded-saved-failed",
                "decoded-pending-missing",
            ]
        );

        let read_back: Index = read_json(&index_path).expect("the index.json decodes");
        assert_eq!(
            serde_json::to_value(&read_back).expect("the read-back index"),
            serde_json::to_value(index()).expect("the fixture index")
        );
        let read_state: SavedState = read_json(&state_path).expect("the state.json decodes");
        assert_eq!(
            serde_json::to_value(&read_state).expect("the read-back state"),
            serde_json::to_value(&SavedState::Failed {
                message: "disk full".to_owned()
            })
            .expect("the fixture state")
        );
    }

    #[test]
    fn a_legacy_index_entry_decodes_with_the_default_state_and_no_source() {
        let temp = TempDir::new("legacy-index");
        let folder = temp.join(&safe_name(ACCOUNT));
        std::fs::create_dir_all(&folder).expect("the account folder");
        let path = folder.join(INDEX_FILE);
        // An `index.json` from before entries carried a state or a picked version.
        std::fs::write(
            &path,
            "{\n  \"entries\": [\n    {\n      \"item\": {\n        \"Id\": \"item-9\"\n      }\n    }\n  ]\n}",
        )
        .expect("the legacy fixture");

        let mut rt = runtime(State {
            root: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            item_id: ITEM_ID.to_owned(),
            ..State::default()
        });
        press(&mut rt, "r");
        assert_eq!(
            keys(&rt, "decoded-"),
            [
                "decoded-item-missing",
                "decoded-entries-1",
                "decoded-entry-0-queued",
                "decoded-saved-missing",
                "decoded-pending-missing",
            ],
            "the absent state defaults to queued and no source is projected"
        );

        let decoded: Index = read_json(&path).expect("the legacy index.json decodes");
        assert_eq!(decoded.entries.len(), 1);
        assert!(matches!(&decoded.entries[0].state, SavedState::Queued));
        assert!(decoded.entries[0].media_source_id.is_none());
        assert_eq!(decoded.entries[0].item.id, "item-9");
    }
}
