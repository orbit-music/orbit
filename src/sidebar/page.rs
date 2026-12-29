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
    ListenTogether,
    /// A playlist, album or artist. Only playlists have a row.
    Collection(Collection),
}

impl Page {
    pub const MAIN: [Page; 4] = [Page::Home, Page::Search, Page::Library, Page::Settings];
    /// Off until the pages in `MORE` exist.
    pub const SHOW_MORE: bool = false;
    pub const MORE: [Page; 3] = [Page::MyWeek, Page::History, Page::ListenTogether];

    pub fn title(&self) -> SharedString {
        match self {
            Page::Home => "Home",
            Page::Search => "Search",
            Page::Library => "Library",
            Page::Settings => "Settings",
            Page::MyWeek => "My Week",
            Page::History => "History",
            Page::ListenTogether => "Listen Together",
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
            Page::ListenTogether => Glyph::Users,
            Page::Collection(collection) => library::glyph(collection),
        }
    }
}
