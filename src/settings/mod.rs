//! What people can change about the app: the [`Settings`], which live in a file, and the popup
//! for changing them.

mod about;
mod controls;
mod equalizer;
mod group;
mod picture_dialog;
mod popup;
mod privacy;
mod profile;
mod save_log;
mod schema;
mod storage;
mod store;
mod theme_editor;
mod themes;
mod updates;

pub use group::row;
pub use popup::{Section, brand, open};
pub use privacy::keep_past;
pub use store::{
    MatchSong, Settings, StartPage, SwipeAction, change, get, init, observe, observe_in_view,
    preview,
};
pub use themes::app_themes;

gpui_kit::actions!(settings, [OpenSettings]);
