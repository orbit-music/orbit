//! The artists that the person follows. Changes show at once, and are undone if Spotify refuses.

use std::collections::HashMap;

use gpui_kit::{Context, Task};

use super::{
    Library, Shelf,
    likes::Likes,
    notice::{refuse, say_with_undo},
    store::signed_out,
};
use crate::{
    local,
    spotify::{Collection, Error},
};

#[derive(Default)]
pub(super) struct Follows {
    /// Their URIs. They come and go like liked songs do.
    uris: Likes,
    /// What to show for each.
    artists: HashMap<String, Collection>,
    /// Telling Spotify, by artist.
    saving: HashMap<String, Task<()>>,
    /// Getting the pictures of those that were followed by their name, by artist.
    looking_up: HashMap<String, Task<()>>,
}

impl Follows {
    pub(super) fn begin_loading(&mut self) {
        self.uris.begin_loading();
    }

    fn loaded(&mut self, artists: Vec<Collection>) {
        let uris = artists.iter().map(|artist| artist.uri.to_string());
        self.uris.loaded(uris.collect());
        // Some may have been followed since they were asked for, and stay.
        let artists = artists.into_iter();
        self.artists
            .extend(artists.map(|artist| (artist.uri.to_string(), artist)));
    }

    /// The latest first.
    fn shown(&self) -> Vec<Collection> {
        let uris = self.uris.songs().into_iter().flat_map(|uris| uris.iter());
        uris.filter_map(|uri| self.artists.get(uri))
            .cloned()
            .collect()
    }
}

impl Library {
    /// Whether the person follows the artist with this URI, once that is known.
    pub fn is_following(&self, uri: &str) -> Option<bool> {
        self.follows.uris.contains(uri)
    }

    /// Spotify answered which artists the person follows, or was not asked.
    pub(super) fn show_loaded_artists(
        &mut self,
        loaded: Result<Vec<Collection>, Error>,
        asked: bool,
        cx: &mut Context<Self>,
    ) {
        if asked && let Ok(artists) = &loaded {
            self.told(cx, |local| local.told_follows(artists));
        }
        self.artists.settle(loaded.map(|artists| {
            self.follows.loaded(local::get(cx).artists(artists));
            self.follows.shown()
        }));
        cx.notify();
    }

    /// Follows an artist or no longer does, which puts it in the library or takes it out. It always
    /// says so, as a heart alone could also be about the songs.
    pub fn set_following(&mut self, artist: &Collection, followed: bool, cx: &mut Context<Self>) {
        let before = self.is_following(&artist.uri);
        self.change_follow(artist, followed, cx);
        let now = self.is_following(&artist.uri);
        if now == before || now != Some(followed) {
            return;
        }
        let text = if followed {
            t!("Following “{name}”", name = artist.name)
        } else {
            t!("Unfollowed “{name}”", name = artist.name)
        };
        let (this, known) = (cx.entity(), artist.clone());
        say_with_undo(text, cx, move |cx| {
            this.update(cx, |this, cx| this.change_follow(&known, !followed, cx));
        });
    }

    fn change_follow(&mut self, artist: &Collection, followed: bool, cx: &mut Context<Self>) {
        if self.is_following(&artist.uri) != Some(!followed) {
            return;
        }
        let uri = &*artist.uri;
        if followed {
            let known = self.follows.artists.entry(uri.to_owned());
            known.or_insert_with(|| artist.clone());
        }
        if local::keeps_library(cx) {
            if let Err(error) = local::change(cx, |local| local.follow(artist, followed)) {
                return refuse(t!("Couldn't save that"), &error, cx);
            }
            self.follows.uris.show(uri, followed);
        } else if self.follows.uris.change(uri, followed) {
            self.save_follow(uri.to_owned(), followed, cx);
        }
        self.start_effect(uri, followed, cx);
        if followed {
            self.complete(uri.to_owned(), cx);
        }
        self.show_follows(cx);
    }

    fn save_follow(&mut self, uri: String, followed: bool, cx: &mut Context<Self>) {
        let source = self.source.clone();
        let artist = uri.clone();
        let task = cx.spawn(async move |this, cx| {
            let saved = match source {
                Some(source) => source.set_following(artist.clone(), followed).await,
                None => Err(signed_out()),
            };
            let _ = this.update(cx, |this, cx| match saved {
                Ok(()) => {
                    this.told(cx, |local| local.forget_follow(&artist));
                    match this.follows.uris.saved(&artist, followed) {
                        Some(followed) => this.save_follow(artist, followed, cx),
                        None => drop(this.follows.saving.remove(&artist)),
                    }
                }
                Err(error) => {
                    this.follows.saving.remove(&artist);
                    this.follows.uris.undo(&artist);
                    this.stop_effect(&artist);
                    let text = if followed {
                        t!("Couldn't follow the artist")
                    } else {
                        t!("Couldn't unfollow the artist")
                    };
                    refuse(text, &error, cx);
                    this.show_follows(cx);
                }
            });
        });
        self.follows.saving.insert(uri, task);
    }

    /// Gets the picture of an artist of whom only the name was known.
    fn complete(&mut self, uri: String, cx: &mut Context<Self>) {
        let bare = self.follows.artists.get(&uri);
        let Some(known) = bare.filter(|artist| artist.cover.is_empty()).cloned() else {
            return;
        };
        let found = self.look_up(known, cx);
        let artist = uri.clone();
        let task = cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(found) => {
                        this.told(cx, |local| local.describe_follow(&found));
                        this.follows.artists.insert(artist.clone(), found);
                        this.show_follows(cx);
                    }
                    Err(error) => log::warn!("Could not look up an artist: {error}"),
                }
                this.follows.looking_up.remove(&artist);
            });
        });
        self.follows.looking_up.insert(uri, task);
    }

    fn show_follows(&mut self, cx: &mut Context<Self>) {
        if let Shelf::Ready(artists) = &mut self.artists {
            *artists = self.follows.shown();
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spotify::Credit;

    fn artist(id: &str) -> Collection {
        let credit = Credit {
            name: id.into(),
            uri: Some(format!("spotify:artist:{id}").into()),
        };
        credit.collection().unwrap()
    }

    #[test]
    fn who_was_followed_meanwhile_stays_when_the_answer_comes() {
        let mut follows = Follows::default();
        follows.loaded(vec![artist("a"), artist("b")]);
        follows.begin_loading();
        let new = artist("c");
        follows.artists.insert(new.uri.to_string(), new.clone());
        assert!(follows.uris.change(&new.uri, true));
        assert!(follows.uris.change(&artist("a").uri, false));
        follows.loaded(vec![artist("a"), artist("b")]);
        assert_eq!(follows.shown(), [artist("c"), artist("b")]);
        // Spotify refuses both.
        follows.uris.undo(&artist("a").uri);
        follows.uris.undo(&new.uri);
        assert_eq!(follows.shown(), [artist("a"), artist("b")]);
    }
}
