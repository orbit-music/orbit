//! A ring that turns while something is on its way.

use gpui_kit::{App, ElementId, Hsla, component::progress::ProgressCircle};

/// How much of the ring there is if it may not move.
const RESTING: f32 = 30.;

/// Without a size, as a button gives it that of its icon.
pub fn loading_ring(id: impl Into<ElementId>, color: Hsla, cx: &App) -> ProgressCircle {
    let is_still = cx.reduce_motion();
    ProgressCircle::new(id)
        .accessibility_label("Loading")
        .color(color)
        .value(if is_still { RESTING } else { 0. })
        .loading(!is_still)
}
