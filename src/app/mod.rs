//! Startup: assets, menus and the window.

mod assets;
mod dock_icon;
mod images;
mod keymap;
mod memory;
mod menus;
mod windows;
mod workspace;

use std::sync::Arc;

use gpui_kit::QuitMode;

use self::{assets::Assets, images::ImageClient};

use crate::{settings, theme};

pub fn run() {
    gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            gpui_kit::init(cx);
            cx.set_http_client(Arc::new(ImageClient));
            settings::init(cx);
            theme::init(cx);
            keymap::init(cx);
            menus::init(cx);

            windows::init(cx);
            dock_icon::show();
            cx.activate(true);
        });
}
