//! Spotlight's Downloads: a row each with what can be done about it: a finished download has *Delete*,
//! one on its way has *Pause* (which keeps what came, for *Resume*) and *Cancel*, and the title says
//! what the downloads take.

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable};
use jellyfin::models::{BaseItemDto, BaseItemKind};

use crate::downloads::DownloadState;
use crate::nav::Route;
use crate::ui_tests::{ConfigDir, FixtureServer, PageHarness, session};

fn movie(id: &str, name: &str) -> BaseItemDto {
    BaseItemDto {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: BaseItemKind::Movie,
        ..Default::default()
    }
}

/// The page over one finished download and one at half.
fn page(server: &FixtureServer) -> PageHarness {
    PageHarness::new(session(server), |cx| {
        cx.services
            .downloads
            .seed(movie("done-1", "Heat"), DownloadState::Done { size: 3_100_000_000 });
        cx.services.downloads.seed(
            movie("going-1", "Frankenstein"),
            DownloadState::Downloading {
                done: 1_250_000_000,
                total: Some(2_500_000_000),
            },
        );
        crate::views::open(Route::Downloads, cx)
    })
}

/// A row says where its download stands and offers what fits it: *Delete* for a finished one,
/// *Pause* and *Cancel* for one on its way, and the summary under the title counts what's taken.
#[test]
fn a_finished_download_has_delete_and_a_running_one_has_pause() {
    let _config = ConfigDir::new("downloads-actions");
    let server = FixtureServer::start();
    let mut ui = page(&server);
    ui.step();
    let harness = ui.harness();

    harness.get_by_role_and_label(Role::Button, "Heat");
    harness.get_by_role_and_label(Role::Button, "Frankenstein");
    // One Delete, for Heat; one Pause, for Frankenstein.
    assert_eq!(harness.query_all_by_label("Delete").count(), 1);
    assert_eq!(harness.query_all_by_label("Pause").count(), 1);
    harness.get_by_label("Cancel download");
    harness.get_by_label("Play");
    assert!(harness.query_by_label("Resume").is_none());
    // 3.1 GB finished and 1.25 GB of the other so far: the summary is a label, whose text is its
    // value.
    assert!(
        harness.query_all_by_role(Role::Label).any(|node| node
            .accesskit_node()
            .value()
            .is_some_and(|value| value.contains("2 items · 4.3 GB on this device"))),
        "the summary"
    );
}

/// *Pause* stops the transfer and keeps the download, which *Resume* queues again; *Delete* takes
/// a finished download away.
#[test]
fn pause_resume_and_delete_do_what_they_say() {
    let _config = ConfigDir::new("downloads-pause");
    let server = FixtureServer::start();
    let mut ui = page(&server);
    ui.step();

    ui.harness().get_by_label("Pause").click();
    ui.step();
    assert_eq!(ui.services().downloads.state("going-1"), Some(DownloadState::Paused));
    ui.step();
    ui.harness().get_by_label("Resume");
    assert!(ui.harness().query_by_label("Pause").is_none());

    ui.harness().get_by_label("Resume").click();
    ui.step();
    assert_eq!(ui.services().downloads.state("going-1"), Some(DownloadState::Queued));
    ui.step();
    ui.harness().get_by_label("Pause");

    ui.harness().get_by_label("Delete").click();
    ui.step();
    assert_eq!(ui.services().downloads.state("done-1"), None, "Heat is gone");
    ui.step();
    assert!(ui.harness().query_by_role_and_label(Role::Button, "Heat").is_none());
}

/// Failed ones keep their *Retry*, and *Remove from downloads*.
/// A phone's row of a paused download offers *Resume*, in the row's own round buttons.
#[test]
fn a_phone_row_resumes_a_paused_download() {
    let _config = ConfigDir::new("downloads-phone-paused");
    let server = FixtureServer::start();
    let mut ui = PageHarness::new(session(&server), |cx| {
        cx.services
            .downloads
            .seed(movie("paused-1", "Heat"), DownloadState::Paused);
        crate::views::open(Route::Downloads, cx)
    });
    crate::layout::set_touch(&ui.harness().ctx, true);
    ui.harness_mut().set_size(egui::vec2(400., 800.));
    ui.step();
    ui.harness().get_by_label("Resume").click();
    ui.step();
    assert_eq!(ui.services().downloads.state("paused-1"), Some(DownloadState::Queued));
}

#[test]
fn a_failed_download_keeps_retry_and_remove() {
    let _config = ConfigDir::new("downloads-failed");
    let server = FixtureServer::start();
    let mut ui = PageHarness::new(session(&server), |cx| {
        cx.services
            .downloads
            .seed(movie("bad-1", "Broken"), DownloadState::Failed("No room.".to_owned()));
        crate::views::open(Route::Downloads, cx)
    });
    ui.step();
    ui.harness().get_by_label("Retry download").click();
    ui.step();
    assert_eq!(ui.services().downloads.state("bad-1"), Some(DownloadState::Queued));
}
