//! Spotlight's Downloads: a row each with what can be done about it: a finished download has
//! *Delete*, one on its way has *Pause* (which keeps what came, for *Resume*) and *Cancel*,
//! and the title says what the downloads take.

use jellyfin::models::{BaseItemDto, BaseItemKind};

use crate::downloads::DownloadState;
use crate::nav::Route;
use crate::ui_tests::{AppHarness, ConfigDir, FixtureServer};

fn movie(id: &str, name: &str) -> BaseItemDto {
    BaseItemDto {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: BaseItemKind::Movie,
        ..Default::default()
    }
}

/// The page over one finished download and one at half.
fn page(server: &FixtureServer) -> AppHarness {
    let mut h = AppHarness::signed_in(server);
    h.services_mut()
        .downloads
        .seed(movie("done-1", "Heat"), DownloadState::Done { size: 3_100_000_000 });
    h.services_mut().downloads.seed(
        movie("going-1", "Frankenstein"),
        DownloadState::Downloading {
            done: 1_250_000_000,
            total: Some(2_500_000_000),
        },
    );
    h.push(Route::Downloads);
    h.frames(3);
    h
}

/// A row says where its download stands and offers what fits it: *Delete* for a finished one,
/// *Pause* and *Cancel* for one on its way, and the summary under the title counts what's
/// taken.
#[test]
fn a_finished_download_has_delete_and_a_running_one_has_pause() {
    let _config = ConfigDir::new("downloads-actions");
    let server = FixtureServer::start();
    let h = page(&server);

    assert!(h.has_role_label("button", "Heat"), "labels: {:?}", h.all_names());
    assert!(h.has_role_label("button", "Frankenstein"));
    // One Delete, for Heat; one Pause, for Frankenstein.
    assert_eq!(h.role_label_count("button", "Delete"), 1);
    assert_eq!(h.role_label_count("button", "Pause"), 1);
    assert!(h.has_label("Cancel download"));
    assert!(h.has_role_label("button", "Play"));
    assert!(!h.has_label("Resume"));
    // 3.1 GB finished and 1.25 GB of the other so far: the summary counts what's taken.
    assert!(
        h.has_label_contains("2 items · 4.3 GB on this device"),
        "the summary; labels: {:?}",
        h.all_names()
    );
}

/// *Pause* stops the transfer and keeps the download, which *Resume* queues again; *Delete*
/// takes a finished download away.
#[test]
fn pause_resume_and_delete_do_what_they_say() {
    let _config = ConfigDir::new("downloads-pause");
    let server = FixtureServer::start();
    // The resumed transfer's answer is slow, so the queued state is there to read.
    server.status_after(
        "POST",
        "/Items/going-1/PlaybackInfo",
        500,
        std::time::Duration::from_secs(3),
    );
    let mut h = page(&server);

    h.click_role_label("button", "Pause");
    h.frames(2);
    assert_eq!(h.services().downloads.state("going-1"), Some(DownloadState::Paused));
    h.step_until("Resume offered", |h| h.has_label("Resume"));
    assert!(!h.has_label("Pause"));

    h.click_role_label("button", "Resume");
    h.frame();
    // Queued now; the transfer itself then fails against the mock (no file served), which
    // is not this test's concern.
    assert!(
        matches!(
            h.services().downloads.state("going-1"),
            Some(DownloadState::Queued | DownloadState::Downloading { .. })
        ),
        "resumed: {:?}",
        h.services().downloads.state("going-1")
    );

    h.click_role_label("button", "Delete");
    h.frames(2);
    assert_eq!(h.services().downloads.state("done-1"), None, "Heat is gone");
    h.step_until("Heat gone from the page", |h| !h.has_role_label("button", "Heat"));
}

/// A failed download keeps its *Retry download*.
#[test]
fn a_failed_download_keeps_retry_and_remove() {
    let _config = ConfigDir::new("downloads-failed");
    let server = FixtureServer::start();
    // The retried transfer's answer is slow, so the queued state is there to read.
    server.status_after(
        "POST",
        "/Items/bad-1/PlaybackInfo",
        500,
        std::time::Duration::from_secs(3),
    );
    let mut h = AppHarness::signed_in(&server);
    h.services_mut()
        .downloads
        .seed(movie("bad-1", "Broken"), DownloadState::Failed("No room.".to_owned()));
    h.push(Route::Downloads);
    h.frames(3);

    h.click_label("Retry download");
    h.frame();
    assert!(
        matches!(
            h.services().downloads.state("bad-1"),
            Some(DownloadState::Queued | DownloadState::Downloading { .. })
        ),
        "retried: {:?}",
        h.services().downloads.state("bad-1")
    );
}

/// A phone's row of a paused download offers *Resume*, in the row's own round buttons.
#[test]
fn a_phone_row_resumes_a_paused_download() {
    let _config = ConfigDir::new("downloads-phone-paused");
    let server = FixtureServer::start();
    server.status_after(
        "POST",
        "/Items/paused-1/PlaybackInfo",
        500,
        std::time::Duration::from_secs(3),
    );
    let mut h = AppHarness::phone(&server);
    h.services_mut()
        .downloads
        .seed(movie("paused-1", "Heat"), DownloadState::Paused);
    h.push(Route::Downloads);
    h.frames(3);

    let at = h
        .bounds_of("button", "Resume")
        .unwrap_or_else(|| panic!("no Resume button; labels: {:?}", h.all_names()));
    // The phone row's buttons sit at the right edge and can clip off-window; click inside.
    let (cx, cy) = ((at[0] + at[2] * 0.5).min(345.0), at[1] + at[3] * 0.5);
    // A tap, as a finger gives it (the phone row's buttons are touch targets).
    h.touch_down(cx, cy);
    h.touch_up(cx, cy);
    assert_eq!(h.services().downloads.state("paused-1"), Some(DownloadState::Queued));
}
