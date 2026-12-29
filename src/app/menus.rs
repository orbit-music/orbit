//! The menu bar, which also lists every keyboard shortcut.

use gpui_kit::{App, Menu, MenuItem, actions};

use crate::{player, search, settings, sidebar};

/// The short name, as in the Dock.
const NAME: &str = "Orbit";

actions!(app, [Quit]);

/// Call after the keymap is set up: menu items copy their shortcuts from it.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus([
        Menu::new(NAME).items([
            MenuItem::action("Settings…", settings::OpenSettings),
            MenuItem::separator(),
            MenuItem::action(format!("Quit {}", NAME), Quit),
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
            MenuItem::action("Show/Hide Sidebar Labels", sidebar::ToggleSidebar),
        ]),
    ]);
}
