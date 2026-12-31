//! Headless Rune integration for shared picture-in-picture aspect policy.
//!
//! This is an aspect-geometry harness, not a production player or an OS PiP window. Core chooses
//! the source/mode ratio; Rune lays out a real element with that ratio and the tests inspect it.

use std::cell::Cell;

use jellyfin::models::MediaSourceInfo;
use rune::{App, AppSpec, Cx, El, col, el};
use tabbyfin_core::pip::window_aspect;
use tabbyfin_core::playback::Aspect;

/// Shell-owned source/mode inputs and the latest ratio observed by the view.
pub struct State {
    pub source: MediaSourceInfo,
    pub mode: Aspect,
    seen: Cell<Option<f32>>,
}

impl State {
    pub fn new(source: MediaSourceInfo, mode: Aspect) -> Self {
        Self {
            source,
            mode,
            seen: Cell::new(None),
        }
    }

    pub fn observation(&self) -> Option<f32> {
        self.seen.get()
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let ratio = window_aspect(&state.source, state.mode);
    state.seen.set(ratio);
    let picture = match ratio {
        Some(ratio) => el().key("picture").w(240.0).aspect_ratio(ratio),
        None => el().key("no-picture").size(240.0, 40.0),
    };
    col().child(picture)
}

/// Builds the harness with a shell-supplied source and initial aspect mode.
pub fn app(source: MediaSourceInfo, mode: Aspect) -> App<State> {
    AppSpec::<State>::without_init("Tabbyfin Rune PiP aspect harness", (240.0, 240.0), view)
        .with_state(State::new(source, mode))
}

#[cfg(test)]
mod tests {
    use jellyfin::models::MediaSourceInfo;
    use rune::Env;
    use serde_json::{Value, json};

    use super::*;

    fn source(stream: Value) -> MediaSourceInfo {
        serde_json::from_value(json!({
            "Id": "s",
            "MediaStreams": [stream],
        }))
        .unwrap()
    }

    fn runtime(source: MediaSourceInfo, mode: Aspect) -> rune::Runtime<State> {
        let mut rt = app(source, mode).headless_runtime((240.0, 240.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn rect(rt: &rune::Runtime<State>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|element| !element.exiting && element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing live element {key}"))
            .rect
    }

    #[track_caller]
    fn assert_picture(rt: &rune::Runtime<State>, ratio: f32) {
        assert_eq!(rt.state.observation(), Some(ratio));
        let rect = rect(rt, "picture");
        assert!((rect[2] - 240.0).abs() < 0.01, "width: {rect:?}");
        assert!(
            (rect[2] / rect[3] - ratio).abs() < 0.001,
            "ratio {} != {ratio}: {rect:?}",
            rect[2] / rect[3]
        );
        assert!(rt.find("no-picture").is_none());
    }

    #[track_caller]
    fn assert_no_picture(rt: &rune::Runtime<State>) {
        assert_eq!(rt.state.observation(), None);
        assert_eq!(rect(rt, "no-picture")[3], 40.0);
        assert!(rt.find("picture").is_none());
    }

    #[test]
    fn display_ratio_and_forced_modes_drive_real_element_geometry() {
        let source = source(json!({
            "Index": 0,
            "Type": "Video",
            "Width": 720,
            "Height": 480,
            "AspectRatio": "16:9",
        }));
        let mut rt = runtime(source, Aspect::Fit);
        assert_picture(&rt, 16.0 / 9.0);
        assert!((rect(&rt, "picture")[3] - 135.0).abs() < 0.01);

        rt.update(|state, _| state.mode = Aspect::Standard);
        rt.frame(1.0 / 60.0);
        assert_picture(&rt, 4.0 / 3.0);
        assert!((rect(&rt, "picture")[3] - 180.0).abs() < 0.01);

        rt.update(|state, _| state.mode = Aspect::Widescreen);
        rt.frame(1.0 / 60.0);
        assert_picture(&rt, 16.0 / 9.0);
    }

    #[test]
    fn coded_fallback_clamps_for_fit_fill_and_stretch() {
        let source = source(json!({
            "Index": 0,
            "Type": "Video",
            "Width": 1920,
            "Height": 800,
            "AspectRatio": "unknown",
        }));
        let mut rt = runtime(source, Aspect::Fit);
        for mode in [Aspect::Fit, Aspect::Fill, Aspect::Stretch] {
            rt.update(|state, _| state.mode = mode);
            rt.frame(1.0 / 60.0);
            assert_picture(&rt, 2.39);
        }
    }

    #[test]
    fn no_video_has_no_picture_in_any_mode() {
        let source: MediaSourceInfo = serde_json::from_value(json!({
            "Id": "s",
            "MediaStreams": [],
        }))
        .unwrap();
        let mut rt = runtime(source, Aspect::Fit);
        for mode in Aspect::ALL {
            rt.update(|state, _| state.mode = mode);
            rt.frame(1.0 / 60.0);
            assert_no_picture(&rt);
        }
    }
}
