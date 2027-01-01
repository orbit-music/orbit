//! Telling Spotify about the changes that were only here.

use std::sync::Arc;

use gpui_kit::{Context, Task};

use super::{Deleted, Library, store::signed_out};
use crate::{
    local::{self, Change, Edit, Picture},
    spotify::{self, Error},
};

/// Something bigger is wrong when this many in a row do not work.
const MOST_FAILURES: usize = 3;

impl Library {
    /// Sends every change to playlists, likes and artists that is only here. What does not work stays.
    pub fn send_local(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let source = self.source.clone();
        cx.spawn(async move |this, cx| {
            let mut failed: Vec<Change> = Vec::new();
            let mut in_a_row = 0;
            while in_a_row < MOST_FAILURES {
                // Asked for each time, since the person can go on changing things.
                let next = this.read_with(cx, |_, cx| {
                    let mut changes = local::get(cx).changes().into_iter();
                    changes.find(|change| !failed.contains(change))
                });
                let Ok(Some(change)) = next else { break };
                let sent = match source.clone() {
                    Some(source) => send(source, change.clone()).await,
                    None => Err(signed_out()),
                };
                let kept = this.update(cx, |this, cx| {
                    let made = sent?;
                    local::change(cx, |local| local.sent(&change, made.as_deref()))?;
                    if let (Change::Make { uri, .. }, Some(made)) = (&change, made) {
                        this.now_on_spotify(uri, made, cx);
                    }
                    cx.notify();
                    Ok::<_, Error>(())
                });
                match kept {
                    Ok(Ok(())) => in_a_row = 0,
                    Ok(Err(error)) => {
                        log::error!("Could not send a change to Spotify: {error}");
                        in_a_row += 1;
                        failed.push(change);
                    }
                    Err(_) => break,
                }
            }
        })
    }

    /// A playlist from here has another URI there.
    fn now_on_spotify(&mut self, uri: &str, made: Arc<str>, cx: &mut Context<Self>) {
        let old: Arc<str> = uri.into();
        if self.made_covers.remove(&old) {
            self.made_covers.insert(made.clone());
        }
        self.changed.remove(&old);
        if let Some(shown) = self.with_uri_mut(uri) {
            shown.uri = made;
        }
        // Its page is about a playlist that no longer exists.
        cx.emit(Deleted(old));
    }
}

/// Tells Spotify about one change. Returns the URI of the playlist if that made one.
async fn send(source: spotify::Library, change: Change) -> Result<Option<Arc<str>>, Error> {
    match change {
        Change::Like { uri, liked } => source.set_liked(uri, liked).await?,
        Change::Follow { artist, followed } => {
            source
                .set_following(artist.uri().to_owned(), followed)
                .await?;
        }
        Change::Make { name, songs, .. } => {
            return Ok(Some(source.create_playlist(name, songs).await?.uri));
        }
        Change::Keep { uri, kept } => source.set_playlist_saved(uri.into(), kept).await?,
        Change::Rename { uri, name } => source.rename_playlist(uri.into(), name).await?,
        Change::Cover { uri, cover } => match cover {
            Picture::Chosen(address) => {
                let image = local::read_image(&address)?;
                source.set_playlist_cover(uri.into(), image).await?;
            }
            Picture::None => source.remove_playlist_cover(uri.into()).await?,
        },
        Change::Songs { uri, edit } => match edit {
            Edit::Add(songs) => drop(source.add_to_playlist(uri.into(), songs).await?),
            Edit::Remove(song, before) => {
                let removed = source.remove_from_playlist(uri.into(), song, before);
                drop(removed.await?);
            }
        },
    }
    Ok(None)
}
