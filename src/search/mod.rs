//! Finding music on all of Spotify.

mod page;
mod recent;

pub use page::SearchPage;
pub use recent::forget_recent;

gpui_kit::actions!(search, [OpenSearch]);
