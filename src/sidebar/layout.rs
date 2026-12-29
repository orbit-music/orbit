//! The sidebar's geometry.
//!
//! Two lines run through everything: the logo, icons, covers and the person's picture are centered in
//! one column, and all titles start right after it. Headings start where the backgrounds of the rows
//! do, and the buttons on the other side end where the backgrounds do.
//!
//! A collapsed row is only the column. Collapsing narrows the sidebar over its content, so nothing in
//! the column moves sideways. Only the room for the headings closes up, as they are gone by then.

use gpui_kit::{Pixels, px};

use super::Page;
use crate::spotify::Collection;

/// Space between the sidebar's edges and its rows. Headings start right after it.
pub const GUTTER: Pixels = px(16.);
/// The width of the column that icons are centered in, which is all of a collapsed row.
pub const CELL: Pixels = px(48.);
/// The height of a playlist's row, which is a square once collapsed.
pub const PLAYLIST_HEIGHT: Pixels = CELL;
/// The height of a page's row. As tall as a cover, or its background would look larger than the
/// playlists.
pub const PAGE_HEIGHT: Pixels = COVER_SIZE;
pub const ICON_SIZE: Pixels = px(18.);
pub const LOGO_SIZE: Pixels = px(28.);
/// The size of the titles.
pub const TITLE_TEXT: Pixels = px(15.);
/// Cover art in a row, and the picture of the person.
pub const COVER_SIZE: Pixels = px(40.);
pub const COVER_RADIUS: Pixels = px(8.);
/// Space between the column and the titles.
pub const TITLE_GAP: Pixels = px(8.);
/// The buttons at the right.
pub const BUTTON_SIZE: Pixels = px(32.);
/// How much wider an expanded row is, for a sidebar 240px wide.
const GROWTH: Pixels = px(160.);
/// The room for a title in an expanded row, with as much space after it as before it.
pub const TITLE_WIDTH: Pixels = px(144.);

pub const ROW_GAP: Pixels = px(2.);
pub const HEADER_HEIGHT: Pixels = px(44.);
const HEADING_HEIGHT: Pixels = px(44.);
/// What is left of a heading when collapsed, to keep the groups of icons apart.
const GROUP_GAP: Pixels = px(16.);

/// The sidebar's width when `expansion` goes from 0 (icons only) to 1 (with titles).
pub fn width(expansion: f32) -> Pixels {
    GUTTER * 2. + CELL + GROWTH * expansion
}

/// The space beside a row `height` tall, which makes it a square once collapsed.
pub fn side(height: Pixels, expansion: f32) -> Pixels {
    (CELL - height) / 2. * (1. - expansion)
}

/// The height of `page`'s row.
pub fn row_height(page: &Page, playlists: &[Collection]) -> Pixels {
    match page {
        Page::Collection(collection) if playlists.contains(collection) => PLAYLIST_HEIGHT,
        _ => PAGE_HEIGHT,
    }
}

/// The height of a heading, which closes up to a small gap.
pub fn heading_height(expansion: f32) -> Pixels {
    GROUP_GAP + (HEADING_HEIGHT - GROUP_GAP) * expansion
}

/// The space after a button at the end of a row, which moves into the middle.
pub fn button_inset(expansion: f32) -> Pixels {
    (CELL - BUTTON_SIZE) / 2. * (1. - expansion)
}

/// How visible the titles are. They fade within the wider part of the travel, so they are gone
/// before the edge cuts into them.
pub fn title_opacity(expansion: f32) -> f32 {
    ((expansion - 0.4) / 0.6).clamp(0., 1.)
}

/// What is above `page`'s row: the height of the other rows, and the number of headings. Albums and
/// artists have no row, so they belong to the library's.
pub fn above_row(page: &Page, playlists: &[Collection]) -> (Pixels, f32) {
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
        let pages = (PAGE_HEIGHT + ROW_GAP) * (main + more) as f32;
        let above = pages + (PLAYLIST_HEIGHT + ROW_GAP) * ix as f32;
        return (above, more_heading + 1.);
    } else if let Some(ix) = position(&Page::MORE) {
        (main + ix, 1.)
    } else if let Some(ix) = position(&Page::MAIN) {
        (ix, 0.)
    } else {
        return above_row(&Page::Library, playlists);
    };
    ((PAGE_HEIGHT + ROW_GAP) * rows as f32, headings)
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
            artists: Vec::new(),
            cover: Vec::new(),
            thumbnail: Vec::new(),
            rights: Default::default(),
        }
    }

    #[test]
    fn a_collapsed_row_is_only_the_column_of_icons() {
        assert_eq!(width(0.) - GUTTER * 2., CELL);
        assert_eq!(button_inset(0.) * 2. + BUTTON_SIZE, CELL);
        for height in [PAGE_HEIGHT, PLAYLIST_HEIGHT] {
            assert_eq!(CELL - side(height, 0.) * 2., height);
        }
    }

    #[test]
    fn titles_and_buttons_end_with_the_row_when_expanded() {
        assert_eq!(width(1.), px(240.));
        assert_eq!(button_inset(1.), px(0.));
        let end = CELL + TITLE_GAP + TITLE_WIDTH + TITLE_GAP;
        assert_eq!(end, width(1.) - GUTTER * 2.);
    }

    #[test]
    fn titles_are_hidden_when_collapsed_and_solid_when_expanded() {
        assert_eq!(title_opacity(0.), 0.);
        assert_eq!(title_opacity(1.), 1.);
    }

    #[test]
    fn rows_stack_below_the_headings_before_them() {
        let row = PAGE_HEIGHT + ROW_GAP;
        let playlists = [collection("a"), collection("b")];
        let above = |page| above_row(&page, &playlists);
        assert_eq!(above(Page::Home), (px(0.), 0.));
        assert_eq!(above(Page::Search), (row, 0.));
        let second = Page::Collection(collection("b"));
        let first = row * 4.;
        assert_eq!(above(second), (first + PLAYLIST_HEIGHT + ROW_GAP, 1.));
        let album = Page::Collection(collection("album"));
        assert_eq!(above(album), above(Page::Library));
    }
}
