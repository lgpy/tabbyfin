//!
//! These are independent state/element fixtures, not a production Downloads page or offline
//! player. Shells supply watch-position inputs and pending reports; core owns the offline watch
//! threshold/resume clearing and latest-report ordering. Serialization is checked in memory only:
//! no account file, download, network request, or device playback is touched.

use jellyfin::Ticks;
use rune::{AppSpec, Cx, El, col, text};
use tabbyfin_core::downloads::{PendingReport, latest_reports, offline_watch_state};

/// Shell-owned position/runtime/finished inputs for the offline watch-state fixture.
pub struct ProgressState {
    pub position: Ticks,
    pub total: Option<Ticks>,
    pub finished: bool,
}

impl Default for ProgressState {
    fn default() -> Self {
        Self {
            position: Ticks::ZERO,
            total: None,
            finished: false,
        }
    }
}

fn progress_view(state: &ProgressState, _: &mut Cx<ProgressState>) -> El {
    let progress = offline_watch_state(state.position, state.total, state.finished);
    col()
        .child(
            text(if progress.played { "played" } else { "unplayed" }).key(if progress.played {
                "watch-played"
            } else {
                "watch-unplayed"
            }),
        )
        .child(text(progress.position.0.to_string()).key(format!("resume-{}", progress.position.0)))
}

/// The independent offline watch-state app specification.
pub fn progress_spec() -> AppSpec<ProgressState> {
    AppSpec::new(
        "Tabbyfin Rune offline progress harness",
        (320.0, 240.0),
        ProgressState::default,
        progress_view,
    )
}

/// Shell-owned persisted reports for the latest-report fixture.
#[derive(Default)]
pub struct ReportsState {
    pub reports: Vec<PendingReport>,
}

fn reports_view(state: &ReportsState, _: &mut Cx<ReportsState>) -> El {
    let mut page = col();
    for report in latest_reports(&state.reports) {
        let item = report.item_id.as_str();
        let position = report.position_ticks.0;
        page = page.child(text(item).key(format!("report-{item}-{position}")));
        page = page.child(
            text(report.media_source_id.as_str()).key(format!("source-{item}-{position}-{}", report.media_source_id)),
        );
        page = page
            .child(text(report.played_at.as_str()).key(format!("played-at-{item}-{position}-{}", report.played_at)));
    }
    page
}

/// The independent pending-report app specification.
pub fn reports_spec() -> AppSpec<ReportsState> {
    AppSpec::new(
        "Tabbyfin Rune pending reports harness",
        (320.0, 240.0),
        ReportsState::default,
        reports_view,
    )
}

#[cfg(test)]
mod tests {
    use jellyfin::Ticks;
    use rune::Env;

    use super::*;

    const PLAYED_AT: &str = "2026-10-14T19:00:00.000000Z";

    fn report(item_id: &str, position: i64) -> PendingReport {
        PendingReport {
            item_id: item_id.into(),
            media_source_id: "source".into(),
            position_ticks: Ticks(position),
            played_at: PLAYED_AT.into(),
        }
    }

    fn runtime<S: 'static>(spec: AppSpec<S>, state: S) -> rune::Runtime<S> {
        let mut rt = spec
            .with_state(state)
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn redraw<S: 'static>(rt: &mut rune::Runtime<S>) {
        rt.step_headless(0.0);
    }

    fn keys<S: 'static>(rt: &rune::Runtime<S>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    #[test]
    fn offline_progress_marks_the_last_tenth_and_clears_resume() {
        let mut rt = runtime(
            progress_spec(),
            ProgressState {
                position: Ticks(899),
                total: Some(Ticks(1000)),
                finished: false,
            },
        );
        assert_eq!(keys(&rt, "watch-"), ["watch-unplayed"]);
        assert_eq!(keys(&rt, "resume-"), ["resume-899"]);

        rt.update(|state, _| state.position = Ticks(900));
        redraw(&mut rt);
        assert_eq!(keys(&rt, "watch-"), ["watch-played"]);
        assert_eq!(keys(&rt, "resume-"), ["resume-0"]);

        rt.update(|state, _| state.position = Ticks(1200));
        redraw(&mut rt);
        assert_eq!(keys(&rt, "watch-"), ["watch-played"]);
        assert_eq!(keys(&rt, "resume-"), ["resume-0"]);

        rt.update(|state, _| {
            state.position = Ticks(12);
            state.total = None;
        });
        redraw(&mut rt);
        assert_eq!(
            keys(&rt, "watch-"),
            ["watch-unplayed"],
            "an unknown runtime does not mark played"
        );
        assert_eq!(keys(&rt, "resume-"), ["resume-12"]);

        rt.update(|state, _| state.finished = true);
        redraw(&mut rt);
        assert_eq!(
            keys(&rt, "watch-"),
            ["watch-played"],
            "finishing counts without a runtime"
        );
        assert_eq!(keys(&rt, "resume-"), ["resume-0"]);
    }

    #[test]
    fn report_elements_keep_only_each_items_last_report_in_last_order() {
        let mut rt = runtime(
            reports_spec(),
            ReportsState {
                reports: vec![
                    report("a", 1),
                    report("b", 2),
                    report("a", 3),
                    report("c", 4),
                    report("b", 5),
                ],
            },
        );
        assert_eq!(keys(&rt, "report-"), ["report-a-3", "report-c-4", "report-b-5"]);

        rt.update(|state, _| state.reports.push(report("a", 0)));
        redraw(&mut rt);
        assert_eq!(
            keys(&rt, "report-"),
            ["report-c-4", "report-b-5", "report-a-0"],
            "a newer duplicate moves that item to its latest position"
        );

        rt.update(|state, _| state.reports.clear());
        redraw(&mut rt);
        assert!(keys(&rt, "report-").is_empty());
        assert!(keys(&rt, "source-").is_empty());
        assert!(keys(&rt, "played-at-").is_empty());
    }

    #[test]
    fn pending_report_elements_preserve_the_persisted_json_shape() {
        let report = report("item", 123);
        let encoded = serde_json::to_string(&report).expect("serialize a report");
        assert_eq!(
            encoded,
            r#"{"item_id":"item","media_source_id":"source","position_ticks":123,"played_at":"2026-10-14T19:00:00.000000Z"}"#
        );
        let decoded: PendingReport = serde_json::from_str(&encoded).expect("deserialize a report");
        assert_eq!(decoded, report);

        let rt = runtime(reports_spec(), ReportsState { reports: vec![decoded] });
        assert_eq!(keys(&rt, "report-"), ["report-item-123"]);
        assert_eq!(keys(&rt, "source-"), ["source-item-123-source"]);
        assert_eq!(keys(&rt, "played-at-"), [format!("played-at-item-123-{PLAYED_AT}")]);
    }
}
