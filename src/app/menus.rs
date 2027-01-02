//! The menu bar, which also lists every keyboard shortcut.

use gpui_kit::{App, Menu, MenuItem, actions};

use super::windows;
use crate::{library, lyrics, player, search, settings, sidebar};

/// The short name, as in the Dock.
const NAME: &str = "Orbit";

actions!(
    app,
    [Quit, Hide, HideOthers, ShowAll, Minimize, CloseWindow]
);

/// Call after the keymap is set up: menu items copy their shortcuts from it.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| {
        let window = cx.active_window().or(cx.windows().first().copied());
        // The window is still busy with the shortcut that asked for this.
        cx.defer(move |cx| {
            if let Some(window) = window {
                let _ = window.update(cx, |_, window, _| window.minimize_window());
            }
        });
    });
    cx.on_action(|_: &CloseWindow, cx| windows::close(cx));
    set_menus(cx);
}

/// Call again after the language changed.
pub fn set_menus(cx: &mut App) {
    cx.set_menus([
        Menu::new(NAME).items([
            MenuItem::action(t!("Settings…"), settings::OpenSettings),
            MenuItem::separator(),
            MenuItem::action(t!("Hide {name}", name = NAME), Hide),
            MenuItem::action(t!("Hide Others"), HideOthers),
            MenuItem::action(t!("Show All"), ShowAll),
            MenuItem::separator(),
            MenuItem::action(t!("Quit {name}", name = NAME), Quit),
        ]),
        Menu::new(t!("File")).items([
            MenuItem::action(t!("New Playlist…"), library::NewPlaylist),
            MenuItem::separator(),
            MenuItem::action(t!("Close Window"), CloseWindow),
        ]),
        Menu::new(t!("Playback")).items([
            MenuItem::action(t!("Play/Pause"), player::TogglePlay),
            MenuItem::action(t!("Next"), player::NextTrack),
            MenuItem::action(t!("Previous"), player::PreviousTrack),
            MenuItem::separator(),
            MenuItem::action(t!("Mute/Unmute"), player::ToggleMute),
        ]),
        Menu::new(t!("View")).items([
            MenuItem::action(t!("Search"), search::OpenSearch),
            MenuItem::action(t!("Show/Hide Lyrics"), lyrics::ToggleLyrics),
            MenuItem::action(t!("Show/Hide Queue"), player::ToggleQueue),
            MenuItem::action(t!("Show/Hide Sidebar Labels"), sidebar::ToggleSidebar),
        ]),
        Menu::new(t!("Window")).items([MenuItem::action(t!("Minimize"), Minimize)]),
    ]);
}
