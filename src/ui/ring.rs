//! A ring that turns while something is on its way.

use gpui_kit::{App, ElementId, Hsla, component::progress::ProgressCircle, prelude::*};

/// How much of the ring there is if it may not move.
const RESTING: f32 = 30.;

/// Without a size, as a button gives it that of its icon.
pub fn loading_ring(id: impl Into<ElementId>, color: Hsla, cx: &App) -> ProgressCircle {
    let is_still = cx.reduce_motion();
    ProgressCircle::new(id)
        .accessibility_label(t!("Loading"))
        .color(color)
        .value(if is_still { RESTING } else { 0. })
        .loading(!is_still)
}

/// Fills up with the share that is done, from 0 to 1. It turns at both ends, as there is no telling
/// how long the beginning and the end take.
pub fn progress_ring(
    id: impl Into<ElementId>,
    share: f32,
    color: Hsla,
    cx: &App,
) -> ProgressCircle {
    let is_known = share > 0. && share < 1.;
    loading_ring(id, color, cx).when(is_known, |ring| ring.value(share * 100.).loading(false))
}
