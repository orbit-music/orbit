//! What the person saved on Spotify, and the pages that show it.

mod artwork;
mod card;
mod collection_page;
mod edits;
mod follows;
mod library_page;
mod like_button;
mod like_effect;
mod likes;
mod links;
mod menus;
mod more_button;
mod notice;
mod playlist_dialog;
mod playlist_picker;
mod send;
mod song_row;
mod store;
mod swipe;

use gpui_kit::{App, Entity, Window};

use self::playlist_dialog::Subject;
use crate::{
    spotify::{Collection, Kind},
    ui::Glyph,
};

pub use artwork::artwork;
pub use card::{CARD_PADDING, card, card_skeleton, columns};
pub use collection_page::{Back, CollectionPage};
pub use edits::Deleted;
pub use library_page::{LibraryPage, OUT_OF_REACH, Open, Tab, message, sign_in_first, try_again};
pub use like_button::{heart, like_label, song_like, with_effect};
pub use links::{artist_links, credit_link};
pub use menus::{
    Batch, CollectionMenu, Place, SongMenu, ask_to_clear_queue, playlist_items, unqueue,
};
pub use more_button::{row_end, song_length};
pub use notice::{Notice, say, say_tip, say_with_undo};
pub use song_row::{
    SONG_ROW, head_start, names_skeleton, song_album, song_cover, song_names, song_row,
    song_skeleton, two_columns,
};
pub use store::{Library, Shelf};

gpui_kit::actions!(library, [NewPlaylist]);

/// Asks for its name and makes an empty playlist.
pub fn new_playlist(library: &Entity<Library>, window: &mut Window, cx: &mut App) {
    if library.read(cx).is_connected() {
        let subject = Subject::New(Batch::Songs(Vec::new()));
        playlist_dialog::open(subject, library.clone(), window, cx);
    }
}

/// Stands in for missing cover art.
pub fn glyph(collection: &Collection) -> Glyph {
    match collection.kind {
        Kind::LikedSongs => Glyph::HeartFilled,
        Kind::Playlist => Glyph::ListMusic,
        Kind::Album => Glyph::AudioLines,
        Kind::Artist => Glyph::User,
    }
}
