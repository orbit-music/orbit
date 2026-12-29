use std::sync::Arc;

use gpui_kit::{
    App, Div, Pixels,
    component::{Icon, h_flex},
    linear_color_stop, linear_gradient,
    prelude::*,
    rgb, white,
};

use super::glyph;
use crate::{
    spotify::{Collection, Kind},
    ui::{Cover, cover},
};

/// The cover of a collection from `urls`, which are its large or its small pictures.
///
/// The liked songs have no pictures, but a cover of their own.
pub fn artwork(
    collection: &Collection,
    urls: &[Arc<str>],
    size: Pixels,
    radius: Pixels,
    cx: &App,
) -> Div {
    let glyph = glyph(collection);
    if collection.kind != Kind::LikedSongs {
        let art = Cover {
            urls,
            glyph,
            size,
            radius,
        };
        return cover(art, cx);
    }
    // The same in every theme, like any other cover.
    h_flex()
        .flex_none()
        .justify_center()
        .size(size)
        .rounded(radius)
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(0x4a34e0), 0.),
            linear_color_stop(rgb(0x58c4f2), 1.),
        ))
        .child(Icon::new(glyph).size(size * 0.45).text_color(white()))
}
