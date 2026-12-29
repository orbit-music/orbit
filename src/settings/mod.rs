//! What people can change about the app: the [`Settings`], which live in a file, and the popup
//! for changing them.

mod about;
mod cropper;
mod popup;
mod profile;
mod store;

pub use popup::{Section, open};
pub use store::{Settings, StartPage, change, get, init, observe, observe_in_view};

gpui_kit::actions!(settings, [OpenSettings]);
