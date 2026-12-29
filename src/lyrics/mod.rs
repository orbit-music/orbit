//! The lyrics screen: the words of the current song, following the music.

mod backdrop;
mod motion;
mod orbit;
mod screen;
mod sweep;
mod timing;
mod verses;

pub use screen::LyricsScreen;

gpui_kit::actions!(lyrics, [ToggleLyrics, CloseLyrics]);
