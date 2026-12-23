//! The update notice: on launch, at most once a day, asks GitHub for the latest release and
//! reports it when it's newer than this build. Settings can turn the check off.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tabbyfin_core::update::is_newer;

use crate::config::Config;

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/lgpy/tabbyfin/releases/latest";
/// GitHub allows 60 unauthenticated requests an hour; once a day is plenty.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// A release newer than this build.
pub struct Update {
    pub version: String,
    /// The release page.
    pub url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Checks for a newer release if the setting allows and a day has passed since the last
/// check. Any failure is logged and reads as no update. Runs on tokio.
pub async fn check() -> Option<Update> {
    // The store updates the app on Android.
    if cfg!(target_os = "android") {
        return None;
    }
    // Dev aid: `TABBYFIN_UPDATE_URL` points the check elsewhere and checks every launch.
    let override_url = cfg!(debug_assertions)
        .then(|| std::env::var("TABBYFIN_UPDATE_URL").ok())
        .flatten();
    let config = Config::load();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    if !config.check_for_updates.unwrap_or(true) {
        return None;
    }
    let due = config
        .update_checked_at
        .is_none_or(|at| now.saturating_sub(at) >= CHECK_EVERY.as_secs());
    if !due && override_url.is_none() {
        return None;
    }

    let url = override_url.as_deref().unwrap_or(LATEST_RELEASE_URL);
    let release = match fetch(url).await {
        Ok(release) => release,
        Err(err) => {
            // Not recorded as a check, so the next launch tries again.
            tracing::info!("update check failed: {err:#}");
            return None;
        }
    };
    // Reloaded: the user may have changed settings while the request was out.
    if let Err(err) = Config::update(|config| config.update_checked_at = Some(now)) {
        tracing::warn!("failed to save config: {err:#}");
    }
    let current = env!("CARGO_PKG_VERSION");
    tracing::info!(latest = %release.tag_name, current, "checked for updates");
    (!release.draft && !release.prerelease && is_newer(&release.tag_name, current)).then(|| Update {
        version: release.tag_name.trim_start_matches('v').to_owned(),
        url: release.html_url,
    })
}

async fn fetch(url: &str) -> anyhow::Result<Release> {
    let http = reqwest::Client::builder()
        // Generous: some networks take 15 s or more to resolve api.github.com.
        .timeout(Duration::from_secs(30))
        // GitHub's API refuses requests without one.
        .user_agent(concat!("tabbyfin/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let response = http
        .get(url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?;
    Ok(response.json().await?)
}
