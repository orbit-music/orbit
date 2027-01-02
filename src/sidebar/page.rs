use gpui_kit::SharedString;

use crate::{library, spotify::Collection, ui::Glyph};

/// A place the sidebar can take you.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    Search,
    Library,
    Settings,
    MyWeek,
    History,
    /// A playlist, album or artist. Only playlists have a row.
    Collection(Collection),
}

impl Page {
    pub const MAIN: [Page; 4] = [Page::Home, Page::Search, Page::Library, Page::Settings];
    pub const MORE: [Page; 2] = [Page::MyWeek, Page::History];

    pub fn title(&self) -> SharedString {
        match self {
            Page::Home => t!("Home"),
            Page::Search => t!("Search"),
            Page::Library => t!("Library"),
            Page::Settings => t!("Settings"),
            Page::MyWeek => t!("My Week"),
            Page::History => t!("History"),
            Page::Collection(collection) => return (&collection.name).into(),
        }
        .into()
    }

    pub fn glyph(&self) -> Glyph {
        match self {
            Page::Home => Glyph::House,
            Page::Search => Glyph::Search,
            Page::Library => Glyph::Library,
            Page::Settings => Glyph::Settings,
            Page::MyWeek => Glyph::Sparkles,
            Page::History => Glyph::History,
            Page::Collection(collection) => library::glyph(collection),
        }
    }
}
