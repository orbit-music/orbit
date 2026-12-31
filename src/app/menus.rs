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
    cx.set_menus([
        Menu::new(NAME).items([
            MenuItem::action("Settings…", settings::OpenSettings),
            MenuItem::separator(),
            MenuItem::action(format!("Hide {NAME}"), Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action(format!("Quit {NAME}"), Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Playlist…", library::NewPlaylist),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        Menu::new("Playback").items([
            MenuItem::action("Play/Pause", player::TogglePlay),
            MenuItem::action("Next", player::NextTrack),
            MenuItem::action("Previous", player::PreviousTrack),
            MenuItem::separator(),
            MenuItem::action("Mute/Unmute", player::ToggleMute),
        ]),
        Menu::new("View").items([
            MenuItem::action("Search", search::OpenSearch),
            MenuItem::action("Show/Hide Lyrics", lyrics::ToggleLyrics),
            MenuItem::action("Show/Hide Queue", player::ToggleQueue),
            MenuItem::action("Show/Hide Sidebar Labels", sidebar::ToggleSidebar),
        ]),
        Menu::new("Window").items([MenuItem::action("Minimize", Minimize)]),
    ]);
}
