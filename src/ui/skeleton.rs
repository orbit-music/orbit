//! Shapes that hold the place of what is still loading, and how the real thing takes over.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt, App, Div, ElementId, IntoElement, Pixels, Styled, bounce,
    component::ActiveTheme, div, ease_in_out, px,
};

const PULSE: Duration = Duration::from_millis(1800);
const FADE: Duration = Duration::from_millis(250);

/// A plain shape, still without a size.
pub fn bone(cx: &App) -> Div {
    div().flex_none().bg(cx.theme().secondary)
}

/// Where a line of text will be.
pub fn text_bone(width: Pixels, cx: &App) -> Div {
    bone(cx).h(px(8.)).w(width).max_w_full().rounded_full()
}

/// Lets shapes breathe, all in step, so it is clear that something is on its way.
pub fn pulse<E: IntoElement + Styled + 'static>(
    id: impl Into<ElementId>,
    shapes: E,
) -> impl IntoElement {
    let breath = Animation::new(PULSE)
        .repeat_synced()
        .with_easing(bounce(ease_in_out));
    shapes.with_animation(id, breath, |shapes, breath| {
        shapes.opacity(1. - 0.5 * breath)
    })
}

/// Eases in what has loaded. It needs another ID than the shapes it replaces.
pub fn fade_in<E: IntoElement + Styled + 'static>(
    id: impl Into<ElementId>,
    loaded: E,
) -> impl IntoElement {
    loaded.with_animation(id, Animation::new(FADE), |loaded, shown| {
        loaded.opacity(shown)
    })
}
