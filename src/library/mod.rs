//! What the person saved on Spotify, and the pages that show it.

mod artwork;
mod card;
mod collection_page;
mod library_page;
mod song_row;
mod store;

use crate::{
    spotify::{Collection, Kind},
    ui::Glyph,
};

pub use artwork::artwork;
pub use card::{CARD_PADDING, card, card_skeleton, columns};
pub use collection_page::{Back, CollectionPage};
pub use library_page::{LibraryPage, Open, Tab, message, try_again};
pub use song_row::{
    song_album, song_cover, song_length, song_names, song_row, song_skeleton, two_columns,
};
pub use store::{Library, Shelf};

/// Stands in for missing cover art.
pub fn glyph(collection: &Collection) -> Glyph {
    match collection.kind {
        Kind::LikedSongs => Glyph::HeartFilled,
        Kind::Playlist => Glyph::ListMusic,
        Kind::Album => Glyph::AudioLines,
        Kind::Artist => Glyph::User,
    }
}
