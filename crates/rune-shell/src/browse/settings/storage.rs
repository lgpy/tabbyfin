//! Storage: the image cache and the logs folder, where they are and what can be done with them.

use std::path::Path;

use rune::{El, Tx};
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::toast::Toast;
use tabbyfin_i18n::tr;

use super::model::*;
use super::rows;
use super::{Requests, SettingsPage, Work, with_page_requests};
use crate::screens::State;
use crate::theme::Look;
use crate::ui::{Button, Ready, place_key};

/// What a storage button started, until its outcome is a toast.
pub(super) enum Job {
    /// Cleared the image cache's folder.
    Cleared(std::io::Result<()>),
    /// Opened the logs folder in the desktop's file manager.
    Opened(std::io::Result<()>),
}

impl SettingsPage {
    pub(super) fn clear_image_cache(&mut self, requests: &Requests) {
        let dir = tabbyfin_core::config::cache_dir().join("images");
        self.job = Some(requests.spawn(async move {
            let removed = tokio::task::spawn_blocking(move || match std::fs::remove_dir_all(&dir) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
                _ => Ok(()),
            })
            .await;
            Job::Cleared(match removed {
                Ok(result) => result,
                Err(err) => Err(std::io::Error::other(err)),
            })
        }));
    }

    pub(super) fn open_logs(&mut self, requests: &Requests) {
        let dir = tabbyfin_core::config::log_dir();
        self.job = Some(requests.spawn(async move {
            let opened = tokio::task::spawn_blocking(move || open_folder(&dir)).await;
            Job::Opened(match opened {
                Ok(result) => result,
                Err(err) => Err(std::io::Error::other(err)),
            })
        }));
    }

    /// Takes the outcome of a storage job and says how it went.
    pub(super) fn poll_job(&mut self, work: &mut Work) -> bool {
        let Some(job) = self.job.as_mut().and_then(Task::poll) else {
            return false;
        };
        self.job = None;
        match job {
            Job::Cleared(Ok(())) => work.services.toast(Toast::success(tr!("settings-image-cache-cleared"))),
            Job::Cleared(Err(err)) => {
                tracing::warn!("clearing the image cache failed: {err}");
                work.services.toast(Toast::error(tr!("settings-image-cache-failed")));
            }
            Job::Opened(Ok(())) => {}
            Job::Opened(Err(err)) => {
                let dir = tabbyfin_core::config::log_dir();
                tracing::warn!("couldn't open {}: {err}", dir.display());
                let path = dir.display().to_string();
                work.services
                    .toast(Toast::error(tr!("settings-logs-folder-failed", path = path)));
            }
        }
        true
    }

    pub(super) fn storage_rows(&self, look: Look, search: &Search, section: usize, index: &mut usize) -> Vec<El> {
        let mut out = Vec::new();
        let busy = self.job.is_some();
        let ready = if busy { Ready::Disabled } else { Ready::Usable };

        let cache = image_cache_row();
        if search.shows(&cache) {
            let at = rows::place(section, index);
            let folder = tabbyfin_core::config::cache_dir().join("images");
            let button = Button::quiet(place_key(at), tr!("settings-clear"))
                .height(34.)
                .ready(ready)
                .build(look)
                .on_press(clear_cache);
            out.push(rows::folder(look, &cache, &folder.display().to_string(), button));
        }

        let logs = logs_row();
        if search.shows(&logs) {
            let at = rows::place(section, index);
            let button = Button::quiet(place_key(at), tr!("settings-open-folder"))
                .height(34.)
                .ready(ready)
                .build(look)
                .on_press(open_logs);
            out.push(rows::folder(
                look,
                &logs,
                &tabbyfin_core::config::log_dir().display().to_string(),
                button,
            ));
        }
        out
    }
}

fn clear_cache(state: &mut State, _: &mut Tx) {
    if let Some(browser) = state.browser() {
        browser.clear_images();
    }
    with_page_requests(state, |page, requests, _| page.clear_image_cache(requests));
}

fn open_logs(state: &mut State, _: &mut Tx) {
    with_page_requests(state, |page, requests, _| page.open_logs(requests));
}

/// Opens a folder in the desktop's file manager, waiting for the launcher which exits once the
/// file manager has the folder, so a missing one is reported.
fn open_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    {
        let _ = path;
        Ok(())
    }
    #[cfg(not(test))]
    {
        #[cfg(target_os = "windows")]
        let program = "explorer";
        #[cfg(target_os = "macos")]
        let program = "open";
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let program = "xdg-open";
        let mut child = std::process::Command::new(program).arg(path).spawn()?;
        child.wait().map(|_| ())
    }
}
