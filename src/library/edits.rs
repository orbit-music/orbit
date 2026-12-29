//! Changing playlists. Most changes show at once, and are undone if Spotify refuses.

use std::sync::Arc;

use gpui_kit::{Context, EventEmitter, Image, SharedString};

use super::{Library, Open, Shelf, store::signed_out};
use crate::spotify::{self, Collection, Error, Kind};

/// Something the person should hear about, wherever they are in the app.
pub struct Notice(pub SharedString);

/// The person deleted the playlist with this URI.
pub struct Deleted(pub Arc<str>);

impl EventEmitter<Notice> for Library {}
impl EventEmitter<Deleted> for Library {}

impl Library {
    /// The playlists that the person can add songs to.
    pub fn open_playlists(&self) -> impl Iterator<Item = &Collection> {
        let playlists = self.playlists().collections().iter();
        playlists.filter(|playlist| playlist.rights.songs)
    }

    /// The songs of a playlist that was changed here since it was last loaded.
    pub fn changed_songs(&self, playlist: &Collection) -> Option<&Arc<[String]>> {
        self.changed.get(&playlist.uri)
    }

    /// Whether this playlist is in the library.
    pub fn has_playlist(&self, playlist: &Collection) -> bool {
        self.playlists().collections().contains(playlist)
    }

    /// Whether the cover of this playlist was chosen by someone, not made from its songs.
    pub fn has_own_cover(&self, playlist: &Collection) -> bool {
        !playlist.cover.is_empty() && !self.made_covers.contains(&playlist.uri)
    }

    /// Makes a playlist. If it is empty, it opens.
    pub fn create_playlist(
        &mut self,
        name: String,
        songs: Vec<String>,
        cover: Option<Arc<Image>>,
        cx: &mut Context<Self>,
    ) {
        let is_empty = songs.is_empty();
        self.change(
            move |source| source.create_playlist(name, songs),
            move |this, made, cx| match made {
                Ok(playlist) => {
                    this.put_back(playlist.clone(), 1);
                    match cover {
                        Some(cover) => this.change_cover(&playlist, Some(cover), cx),
                        None if is_empty => {}
                        None => this.make_cover(&playlist, cx),
                    }
                    if is_empty {
                        cx.emit(Open(playlist));
                    } else {
                        say(format!("Added to “{}”", playlist.name), cx);
                    }
                }
                Err(error) => refuse("Couldn't create the playlist", &error, cx),
            },
            cx,
        );
    }

    pub fn add_to_playlist(
        &mut self,
        playlist: &Collection,
        songs: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let (playlist, uri) = (playlist.clone(), playlist.uri.clone());
        self.change(
            move |source| source.add_to_playlist(uri, songs),
            move |this, changed, cx| match changed {
                Ok(changed) => {
                    let name = &playlist.name;
                    let text = match changed.added {
                        0 => format!("Already in “{name}”"),
                        1 => format!("Added to “{name}”"),
                        count => format!("Added {count} songs to “{name}”"),
                    };
                    this.show_songs(&playlist, changed.songs.into(), cx);
                    say(text, cx);
                }
                Err(error) => refuse("Couldn't add to the playlist", &error, cx),
            },
            cx,
        );
    }

    /// Removes the song at `ix` of the `songs` in this playlist.
    pub fn remove_from_playlist(
        &mut self,
        playlist: &Collection,
        songs: &Arc<[String]>,
        ix: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(song) = songs.get(ix).cloned() else {
            return;
        };
        let before = songs[..ix].iter().filter(|other| **other == song).count();
        let mut left = songs.to_vec();
        left.remove(ix);
        let left: Arc<[String]> = left.into();
        self.show_songs(playlist, left.clone(), cx);
        let (playlist, uri, songs) = (playlist.clone(), playlist.uri.clone(), songs.clone());
        self.change(
            move |source| source.remove_from_playlist(uri, song, before),
            move |this, removed, cx| {
                // Another change made meanwhile has its own answer on the way.
                let shown = this.changed_songs(&playlist);
                let is_latest = shown.is_none_or(|shown| Arc::ptr_eq(shown, &left));
                let songs = match removed {
                    Ok(left) => left.into(),
                    Err(error) => {
                        refuse("Couldn't remove the song", &error, cx);
                        songs
                    }
                };
                if is_latest {
                    this.show_songs(&playlist, songs, cx);
                }
            },
            cx,
        );
    }

    pub fn rename_playlist(&mut self, playlist: &Collection, name: String, cx: &mut Context<Self>) {
        if *playlist.name == *name {
            return;
        }
        self.show_name(playlist, name.as_str().into(), cx);
        let (playlist, uri) = (playlist.clone(), playlist.uri.clone());
        self.change(
            move |source| source.rename_playlist(uri, name),
            move |this, renamed, cx| {
                if let Err(error) = renamed {
                    this.show_name(&playlist, playlist.name.clone(), cx);
                    refuse("Couldn't rename the playlist", &error, cx);
                }
            },
            cx,
        );
    }

    /// Gives a playlist this cover, or takes its own away. It shows once Spotify has it.
    pub fn change_cover(
        &mut self,
        playlist: &Collection,
        cover: Option<Arc<Image>>,
        cx: &mut Context<Self>,
    ) {
        let (playlist, uri) = (playlist.clone(), playlist.uri.clone());
        self.change(
            async move |source| match cover {
                Some(cover) => {
                    let url = source.set_playlist_cover(uri, cover.bytes.clone()).await?;
                    Ok(vec![url])
                }
                None => source.remove_playlist_cover(uri).await.map(|()| vec![]),
            },
            move |this, changed, cx| match changed {
                Ok(cover) => {
                    this.made_covers.remove(&playlist.uri);
                    if let Some(shown) = this.playlist_mut(&playlist) {
                        shown.cover.clone_from(&cover);
                        shown.thumbnail = cover;
                    }
                    // Unless it has one now.
                    this.make_cover(&playlist, cx);
                }
                Err(error) => refuse("Couldn't change the cover", &error, cx),
            },
            cx,
        );
    }

    /// Puts a playlist in the library.
    pub fn save_playlist(&mut self, playlist: &Collection, cx: &mut Context<Self>) {
        let (playlist, uri) = (playlist.clone(), playlist.uri.clone());
        self.put_back(playlist.clone(), 1);
        cx.notify();
        self.change(
            move |source| source.set_playlist_saved(uri, true),
            move |this, saved, cx| match saved {
                Ok(()) => say("Saved to your library", cx),
                Err(error) => {
                    this.take_out(&playlist);
                    refuse("Couldn't save the playlist", &error, cx);
                }
            },
            cx,
        );
    }

    /// Takes a playlist out of the library, which deletes it if it is the person's own.
    pub fn remove_playlist(&mut self, playlist: &Collection, cx: &mut Context<Self>) {
        let Some((ix, playlist)) = self.take_out(playlist) else {
            return;
        };
        if playlist.rights.details {
            cx.emit(Deleted(playlist.uri.clone()));
        }
        cx.notify();
        let uri = playlist.uri.clone();
        self.change(
            move |source| source.set_playlist_saved(uri, false),
            move |this, removed, cx| {
                if let Err(error) = removed {
                    this.put_back(playlist, ix);
                    refuse("Couldn't remove the playlist", &error, cx);
                }
            },
            cx,
        );
    }

    /// Tells Spotify, and then what became of it.
    fn change<T: 'static, F: Future<Output = Result<T, Error>> + 'static>(
        &self,
        tell: impl FnOnce(spotify::Library) -> F + 'static,
        settle: impl FnOnce(&mut Self, Result<T, Error>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let source = self.source.clone();
        cx.spawn(async move |this, cx| {
            let told = match source {
                Some(source) => tell(source).await,
                None => Err(signed_out()),
            };
            let _ = this.update(cx, |this, cx| {
                // Whoever signed out meanwhile took their playlists along.
                if this.is_connected() {
                    settle(this, told, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn playlist_mut(&mut self, playlist: &Collection) -> Option<&mut Collection> {
        let Shelf::Ready(playlists) = &mut self.playlists else {
            return None;
        };
        playlists.iter_mut().find(|shown| *shown == playlist)
    }

    fn show_name(&mut self, playlist: &Collection, name: Arc<str>, cx: &mut Context<Self>) {
        if let Some(shown) = self.playlist_mut(playlist) {
            shown.name = name;
        }
        cx.notify();
    }

    fn show_songs(&mut self, playlist: &Collection, songs: Arc<[String]>, cx: &mut Context<Self>) {
        if let Some(shown) = self.playlist_mut(playlist) {
            shown.detail = spotify::song_count(songs.len());
        }
        self.changed.insert(playlist.uri.clone(), songs);
        self.make_cover(playlist, cx);
        cx.notify();
    }

    /// Makes a cover for a playlist unless it has one of its own.
    fn make_cover(&mut self, playlist: &Collection, cx: &mut Context<Self>) {
        let made = self.made_covers.contains(&playlist.uri);
        let Some(shown) = self.playlist_mut(playlist) else {
            return;
        };
        if !shown.cover.is_empty() && !made {
            return;
        }
        let playlist = shown.clone();
        self.change(
            move |source| source.with_cover(playlist),
            |this, made, cx| match made {
                Ok(playlist) => this.set_cover(playlist, cx),
                Err(error) => log::warn!("Could not make a cover: {error}"),
            },
            cx,
        );
    }

    /// Where the playlist was, and all that was known about it.
    fn take_out(&mut self, playlist: &Collection) -> Option<(usize, Collection)> {
        let Shelf::Ready(playlists) = &mut self.playlists else {
            return None;
        };
        let ix = playlists.iter().position(|shown| shown == playlist)?;
        Some((ix, playlists.remove(ix)))
    }

    /// The liked songs always come first.
    fn put_back(&mut self, playlist: Collection, ix: usize) {
        if let Shelf::Ready(playlists) = &mut self.playlists
            && !playlists.contains(&playlist)
        {
            let first = playlists.first().map(|first| first.kind);
            let least = usize::from(first == Some(Kind::LikedSongs));
            playlists.insert(ix.clamp(least, playlists.len().max(least)), playlist);
        }
    }
}

pub fn say(text: impl Into<SharedString>, cx: &mut Context<Library>) {
    cx.emit(Notice(text.into()));
}

fn refuse(text: &'static str, error: &Error, cx: &mut Context<Library>) {
    log::error!("{text}: {error}");
    say(format!("{text}. Try again."), cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(uri: &str, kind: Kind) -> Collection {
        Collection {
            kind,
            uri: uri.into(),
            name: uri.into(),
            detail: "".into(),
            artists: Vec::new(),
            cover: Vec::new(),
            thumbnail: Vec::new(),
            rights: Default::default(),
        }
    }

    fn names(library: &Library) -> String {
        let playlists = library.playlists().collections().iter();
        playlists.map(|playlist| &*playlist.name).collect()
    }

    #[test]
    fn a_playlist_returns_to_its_place_after_the_liked_songs() {
        let mut library = Library::new();
        library.playlists = Shelf::Ready(vec![
            one("L", Kind::LikedSongs),
            one("a", Kind::Playlist),
            one("b", Kind::Playlist),
        ]);
        let (ix, taken) = library.take_out(&one("b", Kind::Playlist)).unwrap();
        assert_eq!(names(&library), "La");
        library.put_back(taken.clone(), ix);
        library.put_back(taken, ix);
        assert_eq!(names(&library), "Lab");
        library.put_back(one("c", Kind::Playlist), 0);
        assert_eq!(names(&library), "Lcab");
        assert!(library.take_out(&one("d", Kind::Playlist)).is_none());
    }
}
