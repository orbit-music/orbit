use std::sync::Arc;

use gpui_kit::{
    App, Div, Img, ObjectFit, Pixels, SharedUri,
    component::{ActiveTheme, Icon, h_flex, v_flex},
    div, img,
    prelude::*,
    relative,
};

use super::Glyph;

/// Cover art to download.
pub struct Cover<'a> {
    /// One picture, or four that make a grid.
    pub urls: &'a [Arc<str>],
    /// Shown if there is no art.
    pub glyph: Glyph,
    pub size: Pixels,
    pub radius: Pixels,
}

/// Cover art on a tile, which stays plain while the art is on its way.
pub fn cover(cover: Cover, cx: &App) -> Div {
    let theme = cx.theme();
    let tile = h_flex()
        .flex_none()
        .justify_center()
        .size(cover.size)
        .rounded(cover.radius)
        .overflow_hidden()
        .bg(theme.secondary);
    let picture = |url: &Arc<str>| {
        img(SharedUri::from(url.to_string()))
            .size_full()
            .object_fit(ObjectFit::Cover)
    };
    let radius = cover.radius;
    match cover.urls {
        [] => tile.child(
            Icon::new(cover.glyph)
                .size(cover.size * 0.4)
                .text_color(theme.muted_foreground),
        ),
        // Each rounds the corner it is in, because the tile only cuts off straight edges.
        [top_left, top_right, bottom_left, bottom_right] => tile.child(
            v_flex()
                .size_full()
                .child(
                    h_flex()
                        .w_full()
                        .h(relative(0.5))
                        .child(half(picture(top_left).rounded_tl(radius)))
                        .child(half(picture(top_right).rounded_tr(radius))),
                )
                .child(
                    h_flex()
                        .w_full()
                        .h(relative(0.5))
                        .child(half(picture(bottom_left).rounded_bl(radius)))
                        .child(half(picture(bottom_right).rounded_br(radius))),
                ),
        ),
        [url, ..] => tile.child(picture(url).rounded(radius)),
    }
}

/// Half of a row in the grid.
fn half(picture: Img) -> Div {
    div().w(relative(0.5)).h_full().child(picture)
}
