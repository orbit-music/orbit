use std::{collections::HashSet, sync::Arc};

/// The liked songs, with the person's changes before Spotify knows about them. The artists they
/// follow are kept the same way.
#[derive(Default)]
pub struct Likes {
    /// The URIs, the latest first. Missing until they are loaded.
    songs: Option<Arc<[String]>>,
    /// The same, to find out quickly whether a song is among them.
    known: HashSet<String>,
    /// What changed since the songs were last asked for, which an answer may not include yet.
    changes: Vec<Change>,
}

struct Change {
    uri: String,
    liked: bool,
    /// Where the song is in the list as far as Spotify knows.
    saved: Option<usize>,
    /// Spotify is being told.
    saving: bool,
}

impl Likes {
    pub fn songs(&self) -> Option<&Arc<[String]>> {
        self.songs.as_ref()
    }

    /// Not known until the songs are loaded.
    pub fn contains(&self, uri: &str) -> Option<bool> {
        self.songs.is_some().then(|| self.known.contains(uri))
    }

    /// Likes a song or takes that back. Returns whether to begin telling Spotify, which is not so
    /// while it is still being told about an earlier change to the same song.
    pub fn change(&mut self, uri: &str, liked: bool) -> bool {
        let Some(songs) = &self.songs else {
            return false;
        };
        let saved = position(songs, uri);
        if saved.is_some() == liked {
            return false;
        }
        self.place(uri, liked.then_some(0));
        if let Some(change) = self.changes.iter_mut().find(|change| change.uri == uri) {
            change.liked = liked;
            return !std::mem::replace(&mut change.saving, true);
        }
        self.changes.push(Change {
            uri: uri.to_owned(),
            liked,
            saved,
            saving: true,
        });
        true
    }

    /// Shows a like without telling Spotify.
    pub fn show(&mut self, uri: &str, liked: bool) {
        self.changes.retain(|change| change.uri != uri);
        if self.contains(uri) == Some(!liked) {
            self.place(uri, liked.then_some(0));
        }
    }

    /// Spotify knows whether the song is liked now. Returns what to tell it next, if the person
    /// changed their mind in the meantime.
    pub fn saved(&mut self, uri: &str, liked: bool) -> Option<bool> {
        let change = self.changes.iter_mut().find(|change| change.uri == uri)?;
        change.saved = liked.then_some(0);
        change.saving = change.liked != liked;
        change.saving.then_some(change.liked)
    }

    /// Goes back to what Spotify knows about the song.
    pub fn undo(&mut self, uri: &str) {
        if let Some(ix) = self.changes.iter().position(|change| change.uri == uri) {
            let change = self.changes.remove(ix);
            self.place(uri, change.saved);
        }
    }

    /// The songs are being asked for, and the answer will include every change made so far.
    pub fn begin_loading(&mut self) {
        self.changes.retain(|change| change.saving);
    }

    pub fn loaded(&mut self, songs: Vec<String>) {
        for change in &mut self.changes {
            if change.saving {
                change.saved = position(&songs, &change.uri);
            }
        }
        self.known = songs.iter().cloned().collect();
        self.songs = Some(songs.into());
        let changes = self.changes.iter();
        let changes: Vec<_> = changes
            .map(|change| (change.uri.clone(), change.liked))
            .collect();
        for (uri, liked) in changes {
            if self.contains(&uri) != Some(liked) {
                self.place(&uri, liked.then_some(0));
            }
        }
    }

    /// Moves a song here in the list, or takes it out.
    fn place(&mut self, uri: &str, ix: Option<usize>) {
        let Some(songs) = &self.songs else { return };
        let mut songs: Vec<_> = songs.iter().filter(|song| *song != uri).cloned().collect();
        if let Some(ix) = ix {
            songs.insert(ix.min(songs.len()), uri.to_owned());
            self.known.insert(uri.to_owned());
        } else {
            self.known.remove(uri);
        }
        self.songs = Some(songs.into());
    }
}

fn position(songs: &[String], uri: &str) -> Option<usize> {
    songs.iter().position(|song| song == uri)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn likes(songs: &[&str]) -> Likes {
        let mut likes = Likes::default();
        likes.loaded(owned(songs));
        likes
    }

    fn owned(songs: &[&str]) -> Vec<String> {
        songs.iter().map(|&song| song.to_owned()).collect()
    }

    #[test]
    fn nothing_changes_before_the_songs_are_known() {
        let mut likes = Likes::default();
        assert_eq!(likes.contains("a"), None);
        assert!(!likes.change("a", true));
        assert!(likes.songs().is_none());
    }

    #[test]
    fn the_latest_like_comes_first() {
        let mut likes = likes(&["a", "b"]);
        assert!(likes.change("c", true));
        assert_eq!(**likes.songs().unwrap(), owned(&["c", "a", "b"]));
        assert_eq!(likes.saved("c", true), None);
        assert_eq!(likes.contains("c"), Some(true));
        // It is one already.
        assert!(!likes.change("c", true));
    }

    #[test]
    fn what_spotify_refuses_is_undone() {
        let mut likes = likes(&["a", "b", "c"]);
        assert!(likes.change("b", false));
        assert_eq!(likes.contains("b"), Some(false));
        likes.undo("b");
        assert_eq!(**likes.songs().unwrap(), owned(&["a", "b", "c"]));
        assert!(likes.change("d", true));
        likes.undo("d");
        assert_eq!(likes.contains("d"), Some(false));
    }

    #[test]
    fn quick_changes_are_saved_one_after_the_other() {
        let mut likes = likes(&["a"]);
        assert!(likes.change("a", false));
        assert!(!likes.change("a", true));
        // The first one arrived, and the second is still to be told and then refused.
        assert_eq!(likes.saved("a", false), Some(true));
        likes.undo("a");
        assert_eq!(likes.contains("a"), Some(false));

        assert!(likes.change("a", true));
        assert!(!likes.change("a", false));
        assert!(!likes.change("a", true));
        // Back to what was told already.
        assert_eq!(likes.saved("a", true), None);
        assert!(likes.change("a", false));
    }

    #[test]
    fn an_older_answer_does_not_undo_a_change() {
        let mut likes = likes(&["a", "b"]);
        likes.begin_loading();
        likes.change("a", false);
        likes.saved("a", false);
        likes.change("c", true);
        likes.loaded(owned(&["a", "b"]));
        assert_eq!(**likes.songs().unwrap(), owned(&["c", "b"]));
        likes.undo("c");
        assert_eq!(likes.contains("c"), Some(false));

        // The next answer has the last word.
        likes.begin_loading();
        likes.loaded(owned(&["a", "b"]));
        assert_eq!(likes.contains("a"), Some(true));
    }
}
