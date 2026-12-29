use gpui_kit::{Div, FontWeight, SharedString, div, prelude::*};

/// A page's title.
pub fn heading(title: impl Into<SharedString>) -> Div {
    div()
        .text_2xl()
        .font_weight(FontWeight::BOLD)
        .child(title.into())
}
