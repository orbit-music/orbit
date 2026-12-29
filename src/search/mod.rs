//! Finding music on all of Spotify.

mod page;

pub use page::SearchPage;

gpui_kit::actions!(search, [OpenSearch]);
