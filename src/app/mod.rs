//! Startup: assets, menus and the window.

mod assets;
mod dock_icon;
mod images;
mod keymap;
mod memory;
mod menus;
mod put_away;
mod windows;
mod workspace;

use std::sync::Arc;

use gpui_kit::QuitMode;

pub use keymap::WORKSPACE;
pub use memory::Memory;
pub use menus::{Quit, set_menus};

use self::{assets::Assets, images::ImageClient};

use crate::{language, settings, theme};

/// Tells the system which windows and icon belong together. Also in `assets/linux`.
const ID: &str = "com.krixiup.orbit-music";

pub fn run() {
    let app = gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed);
    app.on_reopen(windows::show);
    app.run(|cx| {
        cx.set_app_identity(ID, crate::NAME);
        gpui_kit::init(cx);
        cx.set_http_client(Arc::new(ImageClient));
        settings::init(cx);
        language::init(cx);
        theme::init(cx);
        keymap::init(cx);
        menus::init(cx);

        windows::init(cx);
        dock_icon::show();
        cx.activate(true);
    });
}
