//! The video surface: the player's frames drawn in the window. (Being ported onto Rune's
//! NativeSurface import; see git history for the egui version's GPU texture paths.)

use rune::{Cx, El, SurfaceFit, el};

use crate::app::State;

/// A black box the size the video will take: the seam the real surface replaces.
pub fn black_box(s: &State, cx: &mut Cx<State>) -> El {
    let _ = s;
    let _ = cx;
    el().key("video").w_full().h_full().fill(rune::Color::BLACK)
}

/// How a video surface letterboxes its picture.
pub const FIT: SurfaceFit = SurfaceFit::Fit;
