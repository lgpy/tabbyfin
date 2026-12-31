//!
//! This is a state/element harness, not a production seek bar or thumbnail loader. The shell
//! supplies server metadata, a logical position, and its byte budget; core owns sheet/slot
//! location and saturating RGBA byte accounting. Rune exposes those results as elements. Fetch,
//! decode, crop, cache eviction, and textures stay outside this fixture.

use std::time::Duration;

use jellyfin::models::TrickplayInfo;
use rune::{App, AppSpec, Cx, El, col, text};
use tabbyfin_core::trickplay::{locate, sheet_bytes};

/// Shell-owned metadata, position, and fetch-budget inputs.
pub struct State {
    pub info: TrickplayInfo,
    pub position: Duration,
    pub byte_budget: usize,
}

impl State {
    fn new(info: TrickplayInfo, position: Duration, byte_budget: usize) -> Self {
        Self {
            info,
            position,
            byte_budget,
        }
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    match locate(&state.info, state.position) {
        Some((sheet, slot)) => {
            let bytes = sheet_bytes(&state.info);
            page = page.child(text(bytes.to_string()).key(format!("bytes-{bytes}")));
            if bytes <= state.byte_budget {
                page = page.child(text(format!("sheet {sheet} slot {slot}")).key(format!("tile-{sheet}-{slot}")));
            } else {
                // The budget comparison belongs to the shell, as it does in the egui loader.
                page = page.child(text("over budget").key(format!("rejected-{sheet}")));
            }
        }
        None => {
            page = page.child(text("no tile").key("no-tile"));
        }
    }
    page
}

/// Builds the harness with shell-supplied metadata, logical position, and byte budget.
pub fn app(info: TrickplayInfo, position: Duration, byte_budget: usize) -> App<State> {
    AppSpec::<State>::without_init("Tabbyfin Rune trickplay harness", (320.0, 240.0), view).with_state(State::new(
        info,
        position,
        byte_budget,
    ))
}

#[cfg(test)]
mod tests {
    use jellyfin::models::TrickplayInfo;
    use rune::Env;

    use super::*;

    fn info(thumbnail_count: u32) -> TrickplayInfo {
        TrickplayInfo {
            width: 320,
            height: 180,
            tile_width: 10,
            tile_height: 10,
            thumbnail_count,
            interval: 10_000,
        }
    }

    fn runtime(info: TrickplayInfo, position: Duration, byte_budget: usize) -> rune::Runtime<State> {
        let mut rt = app(info, position, byte_budget).headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn redraw(rt: &mut rune::Runtime<State>) {
        rt.step_headless(0.0);
    }

    fn seek(rt: &mut rune::Runtime<State>, seconds: u64) {
        rt.update(|state, _| state.position = Duration::from_secs(seconds));
        redraw(rt);
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    #[track_caller]
    fn assert_no_tile(rt: &rune::Runtime<State>) {
        assert_eq!(keys(rt, "no-tile"), ["no-tile"]);
        assert!(keys(rt, "bytes-").is_empty());
        assert!(keys(rt, "tile-").is_empty());
        assert!(keys(rt, "rejected-").is_empty());
    }

    #[test]
    fn logical_positions_drive_real_sheet_and_slot_elements() {
        let mut rt = runtime(info(250), Duration::ZERO, 96 << 20);
        assert_eq!(keys(&rt, "bytes-"), ["bytes-23040000"]);
        assert_eq!(keys(&rt, "tile-"), ["tile-0-0"]);

        seek(&mut rt, 19);
        assert_eq!(keys(&rt, "tile-"), ["tile-0-1"]);
        seek(&mut rt, 1_000);
        assert_eq!(keys(&rt, "tile-"), ["tile-1-0"]);
        seek(&mut rt, 2_345);
        assert_eq!(keys(&rt, "tile-"), ["tile-2-34"]);
        seek(&mut rt, 99_999);
        assert_eq!(
            keys(&rt, "tile-"),
            ["tile-2-49"],
            "past the end clamps to the last tile"
        );
    }

    #[test]
    fn shell_budget_uses_core_bytes_and_rejects_oversized_sheets() {
        const BYTES: usize = 23_040_000;
        let mut rt = runtime(info(100), Duration::ZERO, BYTES);
        assert_eq!(keys(&rt, "bytes-"), [format!("bytes-{BYTES}")]);
        assert_eq!(keys(&rt, "tile-"), ["tile-0-0"], "the exact budget is accepted");

        rt.update(|state, _| state.byte_budget = BYTES - 1);
        redraw(&mut rt);
        assert_eq!(keys(&rt, "rejected-"), ["rejected-0"]);
        assert!(keys(&rt, "tile-").is_empty());

        rt.update(|state, _| {
            state.info = TrickplayInfo {
                width: u32::MAX,
                height: u32::MAX,
                ..info(100)
            };
            state.byte_budget = 96 << 20;
        });
        redraw(&mut rt);
        assert_eq!(keys(&rt, "bytes-"), [format!("bytes-{}", usize::MAX)]);
        assert_eq!(keys(&rt, "rejected-"), ["rejected-0"]);
        assert!(keys(&rt, "tile-").is_empty());
    }

    #[test]
    fn invalid_or_empty_metadata_has_no_fetch_candidate() {
        let mut rt = runtime(info(100), Duration::ZERO, 96 << 20);
        let invalid = [
            TrickplayInfo {
                thumbnail_count: 0,
                ..info(100)
            },
            TrickplayInfo {
                interval: 0,
                ..info(100)
            },
            TrickplayInfo {
                tile_width: 0,
                ..info(100)
            },
            TrickplayInfo {
                tile_height: 0,
                ..info(100)
            },
            TrickplayInfo {
                width: 1,
                height: 1,
                tile_width: 65_536,
                tile_height: 65_536,
                thumbnail_count: u32::MAX,
                interval: 10_000,
            },
        ];
        for info in invalid {
            rt.update(|state, _| state.info = info);
            redraw(&mut rt);
            assert_no_tile(&rt);
        }
    }
}
