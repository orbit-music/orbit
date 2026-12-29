use gpui_kit::{Context, Pixels, component::ElementExt};

/// Keeps the view's `width` at the width `element` is laid out with, and renders again when it
/// changes.
pub fn track_width<E: ElementExt, T: 'static>(
    element: E,
    width: fn(&mut T) -> &mut Pixels,
    cx: &Context<T>,
) -> E {
    let view = cx.weak_entity();
    element.on_prepaint(move |bounds, window, cx| {
        let changed = view.update(cx, |view, _| {
            let width = width(view);
            std::mem::replace(width, bounds.size.width) != bounds.size.width
        });
        if changed.unwrap_or(false) {
            window.on_next_frame(move |_, cx| {
                let _ = view.update(cx, |_, cx| cx.notify());
            });
        }
    })
}
