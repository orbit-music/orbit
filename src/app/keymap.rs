//! Every keyboard shortcut in the app.

use gpui_kit::{App, KeyBinding, Keystroke, component::kbd::Kbd};

use super::menus::{CloseWindow, Hide, HideOthers, Minimize, Quit};
use crate::{
    library::NewPlaylist,
    lyrics::{CloseLyrics, ToggleLyrics},
    player::{NextTrack, PreviousTrack, ToggleMute, TogglePlay, ToggleQueue},
    search::OpenSearch,
    settings::OpenSettings,
    sidebar::ToggleSidebar,
};

/// The key context the workspace's shortcuts are active in.
pub const WORKSPACE: &str = "Workspace";

/// A shortcut with the platform's main modifier: Command on macOS, Control elsewhere.
macro_rules! primary {
    ($keys:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $keys)
        } else {
            concat!("ctrl-", $keys)
        }
    };
}

pub fn init(cx: &mut App) {
    cx.bind_keys(bindings());
}

/// How to write the shortcut for the lyrics.
pub fn lyrics() -> String {
    let keys = Keystroke::parse(primary!("l")).expect("the shortcut is valid");
    Kbd::format(&keys)
}

fn bindings() -> Vec<KeyBinding> {
    let mut bindings = vec![
        KeyBinding::new(primary!("q"), Quit, None),
        KeyBinding::new(primary!(","), OpenSettings, Some(WORKSPACE)),
        KeyBinding::new(primary!("f"), OpenSearch, Some(WORKSPACE)),
        KeyBinding::new("space", TogglePlay, Some(WORKSPACE)),
        KeyBinding::new(primary!("right"), NextTrack, Some(WORKSPACE)),
        KeyBinding::new(primary!("left"), PreviousTrack, Some(WORKSPACE)),
        KeyBinding::new(primary!("shift-m"), ToggleMute, Some(WORKSPACE)),
        KeyBinding::new(primary!("b"), ToggleSidebar, Some(WORKSPACE)),
        KeyBinding::new(primary!("l"), ToggleLyrics, Some(WORKSPACE)),
        // For "up next".
        KeyBinding::new(primary!("u"), ToggleQueue, Some(WORKSPACE)),
        KeyBinding::new(primary!("n"), NewPlaylist, Some(WORKSPACE)),
        KeyBinding::new("escape", CloseLyrics, Some(WORKSPACE)),
    ];
    // Every app has these on macOS, but has to bring them itself.
    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("alt-cmd-h", HideOthers, None),
            KeyBinding::new("cmd-m", Minimize, None),
            KeyBinding::new("cmd-w", CloseWindow, None),
        ]);
    }
    bindings
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_shortcut_is_valid() {
        // GPUI panics on a shortcut it cannot parse.
        super::bindings();
        assert!(super::lyrics().ends_with('L'));
    }
}
