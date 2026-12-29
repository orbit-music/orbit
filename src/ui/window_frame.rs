use gpui_kit::{
    App, Div, Pixels,
    component::{ActiveTheme, TitleBar, v_flex},
    prelude::*,
    px,
};

pub const TITLE_BAR_HEIGHT: Pixels = px(40.);

/// An empty window, with room at the top for the window controls.
pub fn window_frame(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .size_full()
        .bg(theme.background)
        .text_color(theme.foreground)
        .child(
            TitleBar::new()
                .h(TITLE_BAR_HEIGHT)
                .border_0()
                .bg(theme.background),
        )
}
