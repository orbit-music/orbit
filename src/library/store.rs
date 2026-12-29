use std::sync::Arc;

use gpui_kit::{Context, Task, prelude::*};

use crate::spotify::{self, Collection, Error, Found, Kind, Song};

/// The person's library, loaded when they sign in.
///
/// It stays while a lost connection is restored, and is then refreshed.
pub struct Library {
    /// Present while someone is signed in.
    source: Option<spotify::Library>,
    /// Someone is about to be signed in.
    connecting: bool,
    /// Begins with the liked songs.
    playlists: Shelf,
    albums: Shelf,
    artists: Shelf,
    /// Once loaded, so that opening them is instant.
    liked_songs: Option<Arc<[String]>>,
    /// Loading what is above. Replacing one cancels it.
    tasks: [Task<()>; 3],
}

pub enum Shelf {
    Loading,
    Failed,
    Ready(Vec<Collection>),
}

impl Shelf {
    pub fn collections(&self) -> &[Collection] {
        match self {
            Shelf::Ready(collections) => collections,
            _ => &[],
        }
    }

    /// Old contents are better than none.
    fn settle(&mut self, loaded: Result<Vec<Collection>, Error>) {
        match loaded {
            Ok(collections) => *self = Shelf::Ready(collections),
            Err(error) => {
                log::error!("Could not load part of the library: {error}");
                if !matches!(self, Shelf::Ready(_)) {
                    *self = Shelf::Failed;
                }
            }
        }
    }

    fn begin(&mut self) {
        if matches!(self, Shelf::Failed) {
            *self = Shelf::Loading;
        }
    }
}

impl Library {
    pub fn new() -> Self {
        Self {
            source: None,
            connecting: false,
            playlists: Shelf::Loading,
            albums: Shelf::Loading,
            artists: Shelf::Loading,
            liked_songs: None,
            tasks: std::array::from_fn(|_| Task::ready(())),
        }
    }

    /// Loads everything from `source`.
    pub fn connect(&mut self, source: spotify::Library, cx: &mut Context<Self>) {
        self.source = Some(source);
        self.load(cx);
    }

    /// Forgets everything, for when the person signs out.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        *self = Self::new();
        cx.notify();
    }

    pub fn is_connected(&self) -> bool {
        self.source.is_some()
    }

    /// Says whether a library is on its way.
    pub fn set_connecting(&mut self, connecting: bool, cx: &mut Context<Self>) {
        if self.connecting != connecting {
            self.connecting = connecting;
            cx.notify();
        }
    }

    pub fn is_connecting(&self) -> bool {
        self.connecting
    }

    /// Whether the contents of this shelf are on their way.
    pub fn is_loading(&self, shelf: &Shelf) -> bool {
        matches!(shelf, Shelf::Loading) && (self.connecting || self.is_connected())
    }

    pub fn playlists(&self) -> &Shelf {
        &self.playlists
    }

    /// The URIs of the liked songs, the latest first, once they are loaded.
    pub fn liked_songs(&self) -> Option<&Arc<[String]>> {
        self.liked_songs.as_ref()
    }

    pub fn albums(&self) -> &Shelf {
        &self.albums
    }

    pub fn artists(&self) -> &Shelf {
        &self.artists
    }

    /// Loads everything, again if need be.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        for shelf in [&mut self.playlists, &mut self.albums, &mut self.artists] {
            shelf.begin();
        }
        cx.notify();

        let playlists = source.clone().playlists();
        let artwork = source.clone();
        let saved = source.clone().saved();
        let artists = source.artists();
        self.tasks = [
            cx.spawn(async move |this, cx| {
                let mut loaded = playlists.await;
                let bare = loaded.iter().flatten().filter(|playlist| is_bare(playlist));
                let bare: Vec<_> = bare.cloned().collect();
                let _ = this.update(cx, |this, cx| {
                    if let Ok(playlists) = &mut loaded {
                        keep_covers(playlists, this.playlists.collections());
                    }
                    let liked = this.liked_collection();
                    this.playlists.settle(
                        loaded.map(|playlists| liked.into_iter().chain(playlists).collect()),
                    );
                    cx.notify();
                });
                // One after the other, because each takes a few requests.
                for playlist in bare {
                    match artwork.clone().with_cover(playlist).await {
                        Ok(playlist) => {
                            let _ = this.update(cx, |this, cx| this.set_cover(playlist, cx));
                        }
                        Err(error) => log::warn!("Could not make a cover: {error}"),
                    }
                }
            }),
            cx.spawn(async move |this, cx| {
                let loaded = saved.await;
                let _ = this.update(cx, |this, cx| {
                    this.albums.settle(loaded.map(|saved| {
                        this.liked_songs = Some(saved.songs.into());
                        saved.albums
                    }));
                    // The number of liked songs is known now.
                    let liked = this.liked_collection();
                    if let Shelf::Ready(playlists) = &mut this.playlists
                        && let (Some(first), Some(liked)) = (playlists.first_mut(), liked)
                    {
                        *first = liked;
                    }
                    cx.notify();
                });
            }),
            cx.spawn(async move |this, cx| {
                let loaded = artists.await;
                let _ = this.update(cx, |this, cx| {
                    this.artists.settle(loaded);
                    cx.notify();
                });
            }),
        ];
    }

    fn set_cover(&mut self, playlist: Collection, cx: &mut Context<Self>) {
        if let Shelf::Ready(playlists) = &mut self.playlists
            && let Some(shown) = playlists.iter_mut().find(|shown| **shown == playlist)
        {
            *shown = playlist;
            cx.notify();
        }
    }

    fn liked_collection(&self) -> Option<Collection> {
        let count = self.liked_songs.as_ref().map(|songs| songs.len());
        Some(self.source.as_ref()?.liked_songs(count))
    }

    /// The URIs of the songs in `collection`.
    pub fn songs_in(
        &self,
        collection: &Collection,
        cx: &mut Context<Self>,
    ) -> Task<Result<Arc<[String]>, Error>> {
        if collection.kind == Kind::LikedSongs
            && let Some(songs) = &self.liked_songs
        {
            return Task::ready(Ok(songs.clone()));
        }
        let source = self.source.clone();
        let collection = collection.clone();
        cx.background_spawn(async move {
            let source = source.ok_or_else(signed_out)?;
            Ok(source.songs_in(collection).await?.into())
        })
    }

    /// What to show for these songs, or nothing for those that are gone.
    pub fn songs(
        &self,
        uris: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Vec<Option<Song>>, Error>> {
        let source = self.source.clone();
        cx.background_spawn(async move { source.ok_or_else(signed_out)?.songs(uris).await })
    }

    /// Searches all of Spotify, not only what was saved.
    pub fn search(&self, text: String, cx: &mut Context<Self>) -> Task<Result<Found, Error>> {
        let source = self.source.clone();
        cx.background_spawn(async move { source.ok_or_else(signed_out)?.search(text).await })
    }
}

/// Whether this is a playlist that needs a cover made for it.
fn is_bare(collection: &Collection) -> bool {
    collection.kind == Kind::Playlist && collection.cover.is_empty()
}

/// Shows the covers made last time until there are new ones.
fn keep_covers(playlists: &mut [Collection], old: &[Collection]) {
    for playlist in playlists.iter_mut().filter(|playlist| is_bare(playlist)) {
        if let Some(old) = old.iter().find(|old| *old == playlist) {
            playlist.cover.clone_from(&old.cover);
            playlist.thumbnail.clone_from(&old.thumbnail);
        }
    }
}

fn signed_out() -> Error {
    Error::Unavailable("nobody is signed in".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_on_its_way_is_loading() {
        let mut library = Library::new();
        assert!(!library.is_loading(library.playlists()));
        library.connecting = true;
        assert!(library.is_loading(library.playlists()));
        // What was there before a lost connection stays in view.
        library.playlists = Shelf::Ready(Vec::new());
        assert!(!library.is_loading(library.playlists()));
        library.albums = Shelf::Failed;
        assert!(!library.is_loading(library.albums()));
    }
}
