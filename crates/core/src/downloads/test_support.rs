//! Test support shared by the downloads modules' tests: the process-wide downloads-directory
//! override, serialized across every test that points it at a temp dir.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// Serializes tests that point the process-wide downloads-directory override at a temp dir.
/// `TABBYFIN_DOWNLOADS_DIR` wins over `TABBYFIN_CONFIG_DIR` in `config::downloads_dir`, so
/// these stay clear of the config tests' own override of the same process.
pub(crate) struct DownloadsDir {
    _serial: MutexGuard<'static, ()>,
    dir: PathBuf,
}

static DOWNLOADS_DIR: Mutex<()> = Mutex::new(());

impl DownloadsDir {
    pub(crate) fn new(name: &str) -> Self {
        let serial = DOWNLOADS_DIR.lock().unwrap_or_else(|err| err.into_inner());
        let dir = std::env::temp_dir().join(format!("tabbyfin-core-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temporary downloads directory");
        // SAFETY: every test that reads the downloads directory holds this guard for as long
        // as the variable is set, and no background thread reads it in between.
        unsafe { std::env::set_var("TABBYFIN_DOWNLOADS_DIR", &dir) };
        Self { _serial: serial, dir }
    }
}

impl Drop for DownloadsDir {
    fn drop(&mut self) {
        // SAFETY: see `new`; the guard is still held here.
        unsafe { std::env::remove_var("TABBYFIN_DOWNLOADS_DIR") };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
