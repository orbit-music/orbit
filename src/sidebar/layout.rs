//! The sidebar's geometry.
//!
//! Everything lines up on one square: an 18px icon with 9px around it. A collapsed row is exactly
//! that square, and an expanded one is the same square with a title beside it. Collapsing only
//! narrows the sidebar over its content, so no icon moves in either direction.

use gpui_kit::{Pixels, px};

use super::Page;
use crate::spotify::Collection;

/// Space between the sidebar's edges and its rows.
pub const GUTTER: Pixels = px(8.);
/// The square an icon is centered in: a row's height, and all of a collapsed row.
pub const CELL: Pixels = px(36.);
pub const ICON_SIZE: Pixels = px(18.);
pub const LOGO_SIZE: Pixels = px(28.);
/// Cover art in a row.
pub const COVER_SIZE: Pixels = px(22.);
/// Space around an icon in its cell. Headings start here too, in line with the icons.
pub const ICON_INSET: Pixels = px(9.);
/// Room for a row's title once expanded, for a sidebar 240px wide.
pub const TITLE_WIDTH: Pixels = px(188.);

pub const ROW_GAP: Pixels = px(2.);
pub const HEADING_HEIGHT: Pixels = px(44.);

/// The sidebar's width when `expansion` goes from 0 (icons only) to 1 (with titles).
pub fn width(expansion: f32) -> Pixels {
    GUTTER * 2. + CELL + TITLE_WIDTH * expansion
}

/// How visible the titles are. They fade within the wider part of the travel, so they are gone
/// before the edge cuts into them.
pub fn title_opacity(expansion: f32) -> f32 {
    ((expansion - 0.4) / 0.6).clamp(0., 1.)
}

/// The distance from the top of the list to `page`'s row. Albums and artists have none, so they
/// belong to the library's.
pub fn row_top(page: &Page, playlists: &[Collection]) -> Pixels {
    let main = Page::MAIN.len();
    let (more, more_heading) = if Page::SHOW_MORE {
        (Page::MORE.len(), 1.)
    } else {
        (0, 0.)
    };
    let position = |pages: &[Page]| pages.iter().position(|other| other == page);
    let playlist = match page {
        Page::Collection(collection) => playlists.iter().position(|other| other == collection),
        _ => None,
    };
    let (rows, headings) = if let Some(ix) = playlist {
        (main + more + ix, more_heading + 1.)
    } else if let Some(ix) = position(&Page::MORE) {
        (main + ix, 1.)
    } else if let Some(ix) = position(&Page::MAIN) {
        (ix, 0.)
    } else {
        return row_top(&Page::Library, playlists);
    };
    (CELL + ROW_GAP) * rows as f32 + HEADING_HEIGHT * headings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spotify::Kind;

    fn collection(uri: &str) -> Collection {
        Collection {
            kind: Kind::Playlist,
            uri: uri.into(),
            name: "Name".into(),
            detail: "".into(),
            cover: Vec::new(),
            thumbnail: Vec::new(),
        }
    }

    #[test]
    fn a_collapsed_row_is_a_square_around_a_centered_icon() {
        assert_eq!(width(0.) - GUTTER * 2., CELL);
        assert_eq!(ICON_INSET * 2. + ICON_SIZE, CELL);
    }

    #[test]
    fn titles_are_hidden_when_collapsed_and_solid_when_expanded() {
        assert_eq!(title_opacity(0.), 0.);
        assert_eq!(title_opacity(1.), 1.);
    }

    #[test]
    fn rows_stack_below_the_headings_before_them() {
        let row = CELL + ROW_GAP;
        let playlists = [collection("a"), collection("b")];
        let top = |page| row_top(&page, &playlists);
        assert_eq!(top(Page::Home), px(0.));
        assert_eq!(top(Page::Search), row);
        let second = Page::Collection(collection("b"));
        assert_eq!(top(second), row * 5. + HEADING_HEIGHT);
        let album = Page::Collection(collection("album"));
        assert_eq!(top(album), top(Page::Library));
    }
}
