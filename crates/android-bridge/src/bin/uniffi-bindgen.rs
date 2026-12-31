//! Local UniFFI bindgen for the Kotlin bindings.
//!
//! Usage (from the repo root):
//!   cargo +1.99.0 run --offline -p tabbyfin-android-bridge --bin uniffi-bindgen -- \
//!     <path-to-cdylib> <out-dir>
//!
//! Example:
//!   cargo +1.99.0 run --offline -p tabbyfin-android-bridge --bin uniffi-bindgen -- \
//!     target/debug/tabbyfin_android_bridge.dll crates/android-bridge/bindings/kotlin
//!
//! Calls `uniffi_bindgen`'s library API directly (same code path as the
//! upstream CLI) with manual argument parsing — deliberately NOT the `uniffi`
//! crate's `cli` feature, which would pull in clap and add new registry
//! packages to Cargo.lock (breaking the Flatpak package-set gate).
//! `uniffi_bindgen` is already in the lock and cargo-sources.json from the
//! bridge slice, so this adds zero new packages.
//!
//! The crate root is supplied via a custom `BindgenPathsLayer` so the bindgen
//! finds `uniffi.toml` next to `Cargo.toml` without the `cargo-metadata`
//! feature (which would shell out to `cargo metadata`).

use std::process::ExitCode;

use camino::{Utf8Path, Utf8PathBuf};
use uniffi_bindgen::bindings::{GenerateOptions, TargetLanguage, generate_with_bindgen_paths};
use uniffi_bindgen::{BindgenPaths, BindgenPathsLayer};

/// Supplies the crate root so the bindgen finds `uniffi.toml` next to
/// `Cargo.toml`. Matches any crate name: the metadata reports the lib name
/// with underscores (`tabbyfin_android_bridge`) while the package name uses
/// hyphens.
struct CrateRootLayer {
    root: Utf8PathBuf,
}

impl BindgenPathsLayer for CrateRootLayer {
    fn get_crate_root(&self, _crate_name: &str) -> Option<Utf8PathBuf> {
        Some(self.root.clone())
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: {} <path-to-cdylib> <out-dir>", args[0]);
        eprintln!();
        eprintln!("Generates Kotlin bindings for the android-bridge UniFFI surface.");
        eprintln!("Example:");
        eprintln!("  cargo +1.99.0 run --offline -p tabbyfin-android-bridge --bin uniffi-bindgen -- \\");
        eprintln!("    target/debug/tabbyfin_android_bridge.dll crates/android-bridge/bindings/kotlin");
        return ExitCode::FAILURE;
    }

    let library = Utf8Path::new(&args[1]);
    let out_dir = Utf8Path::new(&args[2]);

    if !library.exists() {
        eprintln!("error: library not found: {library}");
        eprintln!("Build it first: cargo +1.99.0 build --offline -p tabbyfin-android-bridge");
        return ExitCode::FAILURE;
    }

    let crate_root = Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    let mut paths = BindgenPaths::default();
    paths.add_layer(CrateRootLayer {
        root: crate_root.clone(),
    });

    let options = GenerateOptions {
        languages: vec![TargetLanguage::Kotlin],
        source: library.to_path_buf(),
        out_dir: out_dir.to_path_buf(),
        // ktlint is not installed on this host; `format: true` would print a
        // cosmetic warning and leave the file unchanged. `format: false`
        // produces byte-identical output without the warning.
        format: false,
        ..Default::default()
    };

    match generate_with_bindgen_paths(options, paths) {
        Ok(()) => {
            eprintln!("Kotlin bindings written to {out_dir}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: bindgen failed: {error:#}");
            ExitCode::FAILURE
        }
    }
}
