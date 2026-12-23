//! Freshness gate for the checked-in Kotlin bindings.
//!
//! Regenerates the Kotlin bindings from the cdylib (via the `uniffi_bindgen`
//! library API — same code path the `uniffi-bindgen` CLI bin uses) into a
//! temp directory, then byte-compares every generated file against the
//! checked-in copies under `bindings/kotlin/`.
//!
//! `cargo test` builds only the rlib (for linking test binaries), never the
//! cdylib — so when the cdylib is absent (clean checkout, CI), this test
//! builds it first via a nested `cargo build --offline -p tabbyfin-android-bridge`
//! invoked through `env!("CARGO")`. The nested build reuses the outer build's
//! target directory and dependency artifacts, so it only compiles the cdylib
//! target itself. Cargo releases the target-dir lock before running test
//! binaries, so the nested invocation does not deadlock.
//!
//! This is the checksum-gate failure mode the UniFFI spike warned about
//! (spikes/uniffi/REPORT.md, Check 6 pipeline incident): UniFFI embeds API
//! checksums covering metadata AND doc comments, so any Rust-side change —
//! even a doc-comment edit — changes the expected checksums and the generated
//! bindings must be regenerated. A stale checked-in copy crashes at runtime
//! with "UniFFI API checksum mismatch". This test fails at build time instead.
//!
//! To regenerate after an intentional Rust metadata change:
//!   cargo +1.99.0 run --offline -p tabbyfin-android-bridge --bin uniffi-bindgen -- \
//!     target/debug/tabbyfin_android_bridge.dll crates/android-bridge/bindings/kotlin

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use uniffi_bindgen::bindings::{GenerateOptions, TargetLanguage, generate_with_bindgen_paths};
use uniffi_bindgen::{BindgenPaths, BindgenPathsLayer};

/// Supplies the crate root so the bindgen finds `uniffi.toml` next to
/// `Cargo.toml` — replacing the `cargo-metadata` layer (disabled to keep the
/// test from shelling out to `cargo metadata` mid-run). Matches any crate
/// name: the metadata reports the lib name with underscores
/// (`tabbyfin_android_bridge`) while the package name uses hyphens.
struct CrateRootLayer {
    root: Utf8PathBuf,
}

impl BindgenPathsLayer for CrateRootLayer {
    fn get_crate_root(&self, _crate_name: &str) -> Option<Utf8PathBuf> {
        Some(self.root.clone())
    }
}

/// Recursively collects `{relative_path: absolute_path}` for every file under
/// `root`, sorted for deterministic comparison.
fn collect_files(root: &Path) -> BTreeMap<PathBuf, PathBuf> {
    let mut files = BTreeMap::new();
    collect_into(root, root, &mut files);
    files
}

fn collect_into(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read_dir {dir:?}: {e}")) {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.is_dir() {
            collect_into(root, &path, files);
        } else {
            let rel = path.strip_prefix(root).expect("under root").to_path_buf();
            files.insert(rel, path);
        }
    }
}

/// Returns the path to the cdylib, building it first via a nested
/// `cargo build` when absent (clean checkout / CI: `cargo test` never
/// produces the cdylib, only the rlib).
fn ensure_cdylib(profile_dir: &Path) -> PathBuf {
    let cdylib = profile_dir.join(format!(
        "{}tabbyfin_android_bridge{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    if cdylib.exists() {
        return cdylib;
    }

    // Detect the profile from the target directory name so the nested build
    // matches (dev → `debug/`, release → `release/`).
    let profile_name = profile_dir
        .file_name()
        .and_then(|n| n.to_str())
        .expect("profile dir has a name");
    let profile_arg = match profile_name {
        "debug" => vec![],
        "release" => vec!["--release"],
        other => panic!("unexpected profile directory: {other}"),
    };

    // Nested cargo build. Inherits the outer build's target directory and
    // CARGO_* environment; --offline guarantees no network access. Cargo
    // releases the target-dir lock before running test binaries, so this
    // does not deadlock with the outer `cargo test`.
    let cargo = env!("CARGO");
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate is at <workspace>/crates/<name>");
    eprintln!(
        "cdylib missing at {}; building it via nested cargo build…",
        cdylib.display()
    );
    let status = std::process::Command::new(cargo)
        .arg("build")
        .arg("--offline")
        .arg("-p")
        .arg("tabbyfin-android-bridge")
        .args(&profile_arg)
        .current_dir(workspace_root)
        .status()
        .expect("failed to spawn nested cargo build");
    assert!(status.success(), "nested cargo build failed: {status}");
    assert!(
        cdylib.exists(),
        "cdylib still not found at {} after nested build",
        cdylib.display()
    );
    cdylib
}

#[test]
fn checked_in_kotlin_bindings_are_current() {
    let crate_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let crate_root_utf8 = Utf8Path::from_path(&crate_root).expect("crate root is valid UTF-8");

    // Test binaries live in `<target>/<profile>/deps/`, so the cdylib is one
    // directory up. Built on demand when absent (see `ensure_cdylib`).
    let test_exe = std::env::current_exe().expect("test executable path");
    let profile_dir = test_exe
        .parent()
        .and_then(Path::parent)
        .expect("test exe is in <target>/<profile>/deps/");
    let cdylib = ensure_cdylib(profile_dir);
    let cdylib_utf8 = Utf8Path::from_path(&cdylib).expect("cdylib path is valid UTF-8");

    // Generate into a fresh temp directory.
    let out_dir = std::env::temp_dir().join(format!("tabbyfin-bindgen-freshness-{}", std::process::id()));
    if out_dir.exists() {
        std::fs::remove_dir_all(&out_dir).expect("clear stale temp dir");
    }
    std::fs::create_dir_all(&out_dir).expect("create temp dir");
    let out_dir_utf8 = Utf8Path::from_path(&out_dir).expect("temp dir is valid UTF-8");

    let mut paths = BindgenPaths::default();
    paths.add_layer(CrateRootLayer {
        root: crate_root_utf8.to_path_buf(),
    });

    let options = GenerateOptions {
        languages: vec![TargetLanguage::Kotlin],
        source: cdylib_utf8.to_path_buf(),
        out_dir: out_dir_utf8.to_path_buf(),
        // No ktlint on this host; the checked-in files were generated with
        // the same `format: true` CLI default, which falls back to unformatted
        // output when ktlint is absent — so `format: false` reproduces them
        // byte-for-byte.
        format: false,
        ..Default::default()
    };

    generate_with_bindgen_paths(options, paths).expect("bindgen regeneration failed");

    // Byte-compare every checked-in file against the regenerated output, and
    // assert no file was added or removed.
    let checked_in_root = crate_root.join("bindings").join("kotlin");
    let checked_in = collect_files(&checked_in_root);
    let regenerated = collect_files(&out_dir);

    assert!(
        !checked_in.is_empty(),
        "no checked-in bindings found under {}",
        checked_in_root.display()
    );

    let checked_in_names: Vec<_> = checked_in.keys().collect();
    let regenerated_names: Vec<_> = regenerated.keys().collect();
    assert_eq!(
        checked_in_names, regenerated_names,
        "generated file set differs from checked-in file set"
    );

    for (rel, checked_in_path) in &checked_in {
        let regenerated_path = &regenerated[rel];
        let expected = std::fs::read(checked_in_path).expect("read checked-in file");
        let actual = std::fs::read(regenerated_path).expect("read regenerated file");
        assert!(
            expected == actual,
            "{} is stale ({} checked-in bytes vs {} regenerated). Regenerate with:\n  cargo +1.99.0 run --offline -p tabbyfin-android-bridge --bin uniffi-bindgen -- target/debug/tabbyfin_android_bridge.dll crates/android-bridge/bindings/kotlin",
            rel.display(),
            expected.len(),
            actual.len(),
        );
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}
