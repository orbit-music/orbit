use std::sync::Arc;

use gpui_kit::{
    App, Div, FontWeight, Image, ObjectFit, Pixels,
    component::{ActiveTheme, h_flex},
    img,
    prelude::*,
};

/// A person's picture in a circle, or their initial if they have none.
pub fn avatar(name: &str, picture: Option<&Arc<Image>>, size: Pixels, cx: &App) -> Div {
    let frame = avatar_frame(size, cx);
    match picture {
        Some(picture) => frame.child(
            img(picture.clone())
                .size_full()
                .rounded_full()
                .object_fit(ObjectFit::Cover),
        ),
        None => frame
            .text_size(size * 0.4)
            .font_weight(FontWeight::SEMIBOLD)
            .children(name.chars().next().map(|c| c.to_uppercase().to_string())),
    }
}

/// The empty circle, to put something else in.
pub fn avatar_frame(size: Pixels, cx: &App) -> Div {
    h_flex()
        .flex_none()
        .justify_center()
        .size(size)
        .rounded_full()
        .overflow_hidden()
        .bg(cx.theme().secondary)
}
