//! Changing playlists, on Spotify or only here. Most changes show at once, and are undone if Spotify refuses.

use std::sync::Arc;

use gpui_kit::{App, Context, EventEmitter, Image};

use super::{
    Library, Open, Shelf,
    notice::{refuse, say, say_with_undo},
    store::{signed_out, with_cover},
};
use crate::{
    local::{self, Kept, Picture},
    spotify::{self, Collection, Error, Kind},
};

/// The person deleted the playlist with this URI.
pub struct Deleted(pub Arc<str>);

impl EventEmitter<Deleted> for Library {}

/// A playlist that was in the library, and what it takes to bring it back.
struct Removed {
    playlist: Collection,
    ix: usize,
    /// Spotify was not told.
    stays_here: bool,
    copy: Option<local::Copy>,
}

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
        let settle = move |this: &mut Self, made, cx: &mut Context<Self>| match made {
            Ok(playlist) => {
                this.put_back(Collection::clone(&playlist), 1);
                match cover {
                    Some(cover) => this.change_cover(&playlist, Some(cover), cx),
                    None if is_empty => {}
                    None => this.make_cover(&playlist, cx),
                }
                if is_empty {
                    cx.emit(Open(playlist));
                } else {
                    let this = cx.entity();
                    let text = t!("Added to “{name}”", name = playlist.name);
                    say_with_undo(text, cx, move |cx| {
                        this.update(cx, |this, cx| drop(this.drop_playlist(&playlist, cx)));
                    });
                }
            }
            Err(error) => refuse(t!("Couldn't create the playlist"), &error, cx),
        };
        if local::keeps_library(cx) {
            let made = local::change(cx, |local| local.make(name, songs));
            settle(self, made, cx);
            cx.notify();
        } else {
            self.change(
                move |source| source.create_playlist(name, songs),
                settle,
                cx,
            );
        }
    }

    pub fn add_to_playlist(
        &mut self,
        playlist: &Collection,
        songs: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let (playlist, uri) = (playlist.clone(), playlist.uri.clone());
        let is_made = local::get(cx).is_made(&uri);
        if is_made || local::keeps_library(cx) {
            let known = playlist.clone();
            self.change(
                async move |source| {
                    if is_made {
                        Ok(Vec::new())
                    } else {
                        source.songs_in(known).await
                    }
                },
                move |this, on_spotify, cx| {
                    let kept = local::get(cx).keep_songs(&uri);
                    let added = on_spotify.and_then(|on_spotify| {
                        local::change(cx, |local| {
                            let mut now = local.version(&uri).of(on_spotify);
                            let added = local.add(&uri, &mut now, songs);
                            (now, added)
                        })
                    });
                    this.show_added(&playlist, added, Some(kept), cx);
                },
                cx,
            );
            return;
        }
        let told = songs.clone();
        self.change(
            move |source| source.add_to_playlist(uri, songs),
            move |this, changed, cx| {
                let added = changed.map(|changed| {
                    this.told(cx, |local| local.told_songs(&playlist.uri, &told));
                    let version = local::get(cx).version(&playlist.uri);
                    (version.of(changed.songs), changed.added)
                });
                this.show_added(&playlist, added, None, cx);
            },
            cx,
        );
    }

    /// Shows the songs of a playlist, and says how many of them are new. If they are only here, it
    /// can go back to what was `kept`.
    fn show_added(
        &mut self,
        playlist: &Collection,
        added: Result<(Vec<String>, usize), Error>,
        kept: Option<Kept>,
        cx: &mut Context<Self>,
    ) {
        let (songs, added) = match added {
            Ok(added) => added,
            Err(error) => return refuse(t!("Couldn't add to the playlist"), &error, cx),
        };
        let name = &playlist.name;
        let text = match added {
            0 => t!("Already in “{name}”", name),
            1 => t!("Added to “{name}”", name),
            count => t!("Added {count} songs to “{name}”", count, name),
        };
        // They are at the end.
        let (before, new) = songs.split_at(songs.len().saturating_sub(added));
        let (before, new) = (Arc::from(before), new.to_vec());
        self.show_songs(playlist, songs.into(), cx);
        if new.is_empty() {
            return say(text, cx);
        }
        let (this, playlist) = (cx.entity(), playlist.clone());
        say_with_undo(text, cx, move |cx| {
            this.update(cx, |this, cx| match kept {
                Some(kept) => this.go_back_to(&playlist, before, kept, cx),
                None => {
                    let uri = playlist.uri.clone();
                    let take = move |source: spotify::Library| source.take_from_playlist(uri, new);
                    this.change_songs(&playlist, before, take, cx);
                }
            });
        });
    }

    /// Undoes a change to the songs of a playlist that Spotify was not told about.
    fn go_back_to(
        &mut self,
        playlist: &Collection,
        songs: Arc<[String]>,
        kept: Kept,
        cx: &mut Context<Self>,
    ) {
        let restore = |local: &mut local::Local| local.restore_songs(&playlist.uri, kept);
        match local::change(cx, restore) {
            Ok(()) => self.show_songs(playlist, songs, cx),
            Err(error) => refuse(t!("Couldn't undo that"), &error, cx),
        }
    }

    /// Shows these songs in a playlist while Spotify is told, and then what is there.
    fn change_songs<F: Future<Output = Result<Vec<String>, Error>> + 'static>(
        &mut self,
        playlist: &Collection,
        songs: Arc<[String]>,
        tell: impl FnOnce(spotify::Library) -> F + 'static,
        cx: &mut Context<Self>,
    ) {
        let before = self.changed_songs(playlist).cloned();
        self.show_songs(playlist, songs.clone(), cx);
        let playlist = playlist.clone();
        self.change(
            tell,
            move |this, changed, cx| {
                // Another change made meanwhile has its own answer on the way.
                let shown = this.changed_songs(&playlist);
                let is_latest = shown.is_none_or(|shown| Arc::ptr_eq(shown, &songs));
                let songs = match changed {
                    Ok(now) => {
                        let version = local::get(cx).version(&playlist.uri);
                        Some(version.of(now).into())
                    }
                    Err(error) => {
                        refuse(t!("Couldn't undo that"), &error, cx);
                        before
                    }
                };
                if let Some(songs) = songs.filter(|_| is_latest) {
                    this.show_songs(&playlist, songs, cx);
                }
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
        let local = local::get(cx);
        let only_here = local.is_made(&playlist.uri) || local.was_added(&playlist.uri, &song);
        let text = t!("Removed from “{name}”", name = playlist.name);
        let (this, known, before_that) = (cx.entity(), playlist.clone(), songs.clone());
        if only_here || local::keeps_library(cx) {
            let kept = local.keep_songs(&playlist.uri);
            let count = left.len();
            let remove = |local: &mut local::Local| {
                local.remove(&playlist.uri, &song, before, count);
            };
            match local::change(cx, remove) {
                Ok(()) => {
                    self.show_songs(playlist, left, cx);
                    say_with_undo(text, cx, move |cx| {
                        this.update(cx, |this, cx| {
                            this.go_back_to(&known, before_that, kept, cx);
                        });
                    });
                }
                Err(error) => refuse(t!("Couldn't remove the song"), &error, cx),
            }
            return;
        }
        self.show_songs(playlist, left.clone(), cx);
        let removed = song.clone();
        say_with_undo(text, cx, move |cx| {
            let behind = ix.checked_sub(1).map(|last| {
                let other = &before_that[last];
                let same = before_that[..last].iter().filter(|song| *song == other);
                (other.clone(), same.count())
            });
            this.update(cx, |this, cx| {
                let uri = known.uri.clone();
                let put =
                    move |source: spotify::Library| source.put_in_playlist(uri, removed, behind);
                this.change_songs(&known, before_that, put, cx);
            });
        });
        let (playlist, uri, songs) = (playlist.clone(), playlist.uri.clone(), songs.clone());
        self.change(
            move |source| source.remove_from_playlist(uri, song, before),
            move |this, removed, cx| {
                // Another change made meanwhile has its own answer on the way.
                let shown = this.changed_songs(&playlist);
                let is_latest = shown.is_none_or(|shown| Arc::ptr_eq(shown, &left));
                let songs = match removed {
                    Ok(left) => local::get(cx).version(&playlist.uri).of(left).into(),
                    Err(error) => {
                        refuse(t!("Couldn't remove the song"), &error, cx);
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
        if self.stays_here(playlist, cx) {
            let shown = name.as_str().into();
            match local::change(cx, |local| local.rename(&playlist.uri, name)) {
                Ok(()) => self.show_name(playlist, shown, cx),
                Err(error) => refuse(t!("Couldn't rename the playlist"), &error, cx),
            }
            return;
        }
        self.show_name(playlist, name.as_str().into(), cx);
        let (playlist, uri) = (playlist.clone(), playlist.uri.clone());
        self.change(
            move |source| source.rename_playlist(uri, name),
            move |this, renamed, cx| match renamed {
                Ok(()) => this.told(cx, |local| local.told_name(&playlist.uri)),
                Err(error) => {
                    this.show_name(&playlist, playlist.name.clone(), cx);
                    refuse(t!("Couldn't rename the playlist"), &error, cx);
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
        if self.stays_here(playlist, cx) {
            let saved = match cover {
                Some(cover) => local::save_image(&cover.bytes).map(Picture::Chosen),
                None => Ok(Picture::None),
            };
            let changed = saved.and_then(|cover| {
                local::change(cx, |local| local.set_cover(&playlist.uri, cover.clone()))?;
                Ok(match cover {
                    Picture::Chosen(address) => vec![address.into()],
                    Picture::None => vec![],
                })
            });
            self.show_cover(playlist, changed, cx);
            return;
        }
        let (playlist, uri) = (playlist.clone(), playlist.uri.clone());
        self.change(
            async move |source| match cover {
                Some(cover) => {
                    let url = source.set_playlist_cover(uri, cover.bytes.clone()).await?;
                    Ok(vec![url])
                }
                None => source.remove_playlist_cover(uri).await.map(|()| vec![]),
            },
            move |this, changed, cx| {
                if changed.is_ok() {
                    this.told(cx, |local| local.told_cover(&playlist.uri));
                }
                this.show_cover(&playlist, changed, cx);
            },
            cx,
        );
    }

    fn show_cover(
        &mut self,
        playlist: &Collection,
        changed: Result<Vec<Arc<str>>, Error>,
        cx: &mut Context<Self>,
    ) {
        let cover = match changed {
            Ok(cover) => cover,
            Err(error) => return refuse(t!("Couldn't change the cover"), &error, cx),
        };
        self.made_covers.remove(&playlist.uri);
        if let Some(shown) = self.playlist_mut(playlist) {
            shown.cover.clone_from(&cover);
            shown.thumbnail = cover;
        }
        // Unless it has one now.
        self.make_cover(playlist, cx);
        cx.notify();
    }

    /// Whether changes to this playlist are not for Spotify.
    pub fn stays_here(&self, playlist: &Collection, cx: &App) -> bool {
        local::keeps_library(cx) || local::get(cx).is_made(&playlist.uri)
    }

    /// Puts a playlist in the library.
    pub fn save_playlist(&mut self, playlist: &Collection, cx: &mut Context<Self>) {
        if local::keeps_library(cx) {
            match local::change(cx, |local| local.save(playlist)) {
                Ok(()) => {
                    self.put_back(playlist.clone(), 1);
                    say_saved(playlist.clone(), cx);
                }
                Err(error) => refuse(t!("Couldn't save the playlist"), &error, cx),
            }
            cx.notify();
            return;
        }
        let (playlist, uri) = (playlist.clone(), playlist.uri.clone());
        self.put_back(playlist.clone(), 1);
        cx.notify();
        self.change(
            move |source| source.set_playlist_saved(uri, true),
            move |this, saved, cx| match saved {
                Ok(()) => {
                    this.told(cx, |local| {
                        local.forget(&playlist.uri);
                    });
                    say_saved(playlist, cx);
                }
                Err(error) => {
                    this.take_out(&playlist);
                    refuse(t!("Couldn't save the playlist"), &error, cx);
                }
            },
            cx,
        );
    }

    /// Takes a playlist out of the library, which deletes it if it is the person's own.
    pub fn remove_playlist(&mut self, playlist: &Collection, cx: &mut Context<Self>) {
        let Some(removed) = self.drop_playlist(playlist, cx) else {
            return;
        };
        let name = &playlist.name;
        let text = if playlist.rights.details {
            t!("Deleted “{name}”", name)
        } else {
            t!("Removed “{name}”", name)
        };
        let this = cx.entity();
        say_with_undo(text, cx, move |cx| {
            this.update(cx, |this, cx| this.bring_back(removed, cx));
        });
    }

    /// Removes a playlist without a message, unless that does not work.
    fn drop_playlist(&mut self, playlist: &Collection, cx: &mut Context<Self>) -> Option<Removed> {
        let stays_here = local::keeps_library(cx) || local::get(cx).is_only_here(&playlist.uri);
        let copy = local::copy(&playlist.uri, cx);
        if stays_here && let Err(error) = local::change(cx, |local| local.take_out(&playlist.uri)) {
            refuse(t!("Couldn't remove the playlist"), &error, cx);
            return None;
        }
        let (ix, playlist) = self.take_out(playlist)?;
        if playlist.rights.details {
            cx.emit(Deleted(playlist.uri.clone()));
        }
        cx.notify();
        let removed = Removed {
            playlist: playlist.clone(),
            ix,
            stays_here,
            copy,
        };
        if !stays_here {
            let uri = playlist.uri.clone();
            self.change(
                move |source| source.set_playlist_saved(uri, false),
                move |this, removed, cx| {
                    if let Err(error) = removed {
                        this.put_back(playlist, ix);
                        refuse(t!("Couldn't remove the playlist"), &error, cx);
                    }
                },
                cx,
            );
        }
        Some(removed)
    }

    fn bring_back(&mut self, removed: Removed, cx: &mut Context<Self>) {
        let Removed {
            mut playlist,
            ix,
            stays_here,
            copy,
        } = removed;
        if stays_here {
            let was_made = self.made_covers.contains(&playlist.uri);
            let brought = match copy {
                Some(copy) => local::bring_back(copy, cx).map(|made| {
                    // The picture has another address now.
                    if !was_made {
                        playlist.cover = made.cover;
                        playlist.thumbnail = made.thumbnail;
                    }
                }),
                None => local::change(cx, |local| local.save(&playlist)),
            };
            if let Err(error) = brought {
                return refuse(t!("Couldn't undo that"), &error, cx);
            }
            self.put_back(playlist, ix);
            cx.notify();
            return;
        }
        self.put_back(playlist.clone(), ix);
        cx.notify();
        let uri = playlist.uri.clone();
        self.change(
            move |source| source.set_playlist_saved(uri, true),
            move |this, saved, cx| {
                if let Err(error) = saved {
                    this.take_out(&playlist);
                    refuse(t!("Couldn't undo that"), &error, cx);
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
        self.with_uri_mut(&playlist.uri)
    }

    pub(super) fn with_uri_mut(&mut self, uri: &str) -> Option<&mut Collection> {
        let Shelf::Ready(playlists) = &mut self.playlists else {
            return None;
        };
        playlists.iter_mut().find(|shown| *shown.uri == *uri)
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
        let version = local::get(cx).version(&playlist.uri);
        self.change(
            move |source| with_cover(source, playlist, version),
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

fn say_saved(playlist: Collection, cx: &mut Context<Library>) {
    let this = cx.entity();
    say_with_undo(t!("Saved to your library"), cx, move |cx| {
        this.update(cx, |this, cx| drop(this.drop_playlist(&playlist, cx)));
    });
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
