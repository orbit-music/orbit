//! What the person changed without telling Spotify. It stays in a file on this computer, and the
//! app shows it on top of what Spotify has.

use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    sync::LazyLock,
};

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    config, settings,
    spotify::{Collection, Error, Kind, Rights, song_count},
};

const FILE: &str = "on-this-computer.json";
const IMAGES: &str = "images";
/// What the addresses of images in there begin with.
const IMAGE_ADDRESS: &str = "orbit://images/";

/// The changes of one account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    /// The latest first.
    likes: Vec<Like>,
    /// Artists who are followed or not, the latest first.
    follows: Vec<Follow>,
    /// Playlists that Spotify knows nothing of, the latest first.
    made: Vec<Made>,
    /// Other people's playlists in the library, the latest first.
    saved: Vec<Saved>,
    /// Spotify's playlists that are no longer in the library.
    removed: Vec<String>,
    /// Changes to Spotify's playlists, by URI.
    edited: BTreeMap<String, Edited>,
    pub name: Option<String>,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Like {
    uri: String,
    liked: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Follow {
    artist: Saved,
    followed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Made {
    uri: String,
    name: String,
    /// Its address.
    cover: Option<String>,
    songs: Vec<String>,
}

/// A playlist or an artist, with what there is to show about them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    uri: String,
    name: String,
    detail: String,
    cover: Vec<String>,
    thumbnail: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Edited {
    name: Option<String>,
    cover: Option<Picture>,
    /// In the order they were made.
    songs: Vec<Edit>,
    /// How many songs there were after the last of them.
    count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edit {
    Add(Vec<String>),
    /// Takes out a song that comes after this many of the same.
    Remove(String, usize),
}

/// A picture instead of the one on Spotify.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picture {
    /// Its address.
    Chosen(String),
    None,
}

/// Something that Spotify does not know about.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Like {
        uri: String,
        liked: bool,
    },
    Follow {
        artist: Saved,
        followed: bool,
    },
    Make {
        /// The one it has here.
        uri: String,
        name: String,
        songs: Vec<String>,
    },
    /// Puts a playlist in the library, or takes it out.
    Keep {
        uri: String,
        kept: bool,
    },
    Rename {
        uri: String,
        name: String,
    },
    Cover {
        uri: String,
        cover: Picture,
    },
    Songs {
        uri: String,
        edit: Edit,
    },
}

/// How the songs of a playlist differ from what Spotify has.
#[derive(Clone)]
pub enum Version {
    /// Spotify does not have the playlist.
    Made(Vec<String>),
    Edited(Vec<Edit>),
}

impl Version {
    pub fn is_made(&self) -> bool {
        matches!(self, Version::Made(_))
    }

    /// The songs as the person left them, from those that Spotify has.
    pub fn of(self, mut songs: Vec<String>) -> Vec<String> {
        let edits = match self {
            Version::Made(songs) => return songs,
            Version::Edited(edits) => edits,
        };
        for edit in edits {
            match edit {
                Edit::Add(added) => {
                    let there: HashSet<_> = songs.iter().cloned().collect();
                    songs.extend(added.into_iter().filter(|song| !there.contains(song)));
                }
                Edit::Remove(song, before) => take_out(&mut songs, &song, before),
            }
        }
        songs
    }
}

/// The songs of a playlist as they were, to go back to.
pub struct Kept(Version, usize);

/// A playlist that Spotify knows nothing of, with all that belongs to it.
pub struct Copy {
    made: Made,
    ix: usize,
    cover: Option<Vec<u8>>,
}

fn take_out(songs: &mut Vec<String>, song: &str, before: usize) {
    let same = songs.iter().enumerate().filter(|(_, other)| *other == song);
    if let Some((ix, _)) = same.take(before + 1).last() {
        songs.remove(ix);
    }
}

impl Local {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn like(&mut self, uri: &str, liked: bool) {
        let count = self.likes.len();
        self.likes
            .retain(|like| like.uri != uri || like.liked == liked);
        // Otherwise it is back to how it is on Spotify.
        if self.likes.len() == count {
            self.forget_like(uri);
            let uri = uri.to_owned();
            self.likes.insert(0, Like { uri, liked });
        }
    }

    /// Spotify has these liked songs, so what it knows already is over.
    pub fn told_likes(&mut self, songs: &[String]) {
        if !self.likes.is_empty() {
            let there: HashSet<_> = songs.iter().collect();
            self.likes
                .retain(|like| there.contains(&like.uri) != like.liked);
        }
    }

    /// Spotify has the last word on this song again.
    pub fn forget_like(&mut self, uri: &str) {
        self.likes.retain(|like| like.uri != uri);
    }

    pub fn has_likes(&self) -> bool {
        !self.likes.is_empty()
    }

    /// The liked songs, from those on Spotify.
    pub fn liked(&self, mut songs: Vec<String>) -> Vec<String> {
        if self.likes.is_empty() {
            return songs;
        }
        let there: HashSet<_> = songs.iter().cloned().collect();
        let (liked, not): (Vec<_>, Vec<_>) = self.likes.iter().partition(|like| like.liked);
        let not: HashSet<_> = not.into_iter().map(|like| &like.uri).collect();
        songs.retain(|song| !not.contains(song));
        let mut all: Vec<_> = liked.into_iter().map(|like| like.uri.clone()).collect();
        all.retain(|song| !there.contains(song));
        all.extend(songs);
        all
    }

    /// Follows an artist or no longer does.
    pub fn follow(&mut self, artist: &Collection, followed: bool) {
        self.set_follow(Saved::new(artist), followed);
    }

    fn set_follow(&mut self, artist: Saved, followed: bool) {
        let count = self.follows.len();
        self.follows
            .retain(|follow| follow.artist.uri != artist.uri || follow.followed == followed);
        // Otherwise it is back to how it is on Spotify.
        if self.follows.len() == count {
            self.forget_follow(&artist.uri);
            self.follows.insert(0, Follow { artist, followed });
        }
    }

    /// More is known about an artist than when they were followed.
    pub fn describe_follow(&mut self, artist: &Collection) {
        let mut follows = self.follows.iter_mut();
        if let Some(follow) = follows.find(|follow| follow.artist.uri == *artist.uri) {
            follow.artist = Saved::new(artist);
        }
    }

    /// These artists are followed on Spotify, so what it knows already is over.
    pub fn told_follows(&mut self, artists: &[Collection]) {
        let is_there = |uri: &str| artists.iter().any(|artist| *artist.uri == *uri);
        self.follows
            .retain(|follow| is_there(&follow.artist.uri) != follow.followed);
    }

    /// Spotify has the last word on this artist again.
    pub fn forget_follow(&mut self, uri: &str) {
        self.follows.retain(|follow| follow.artist.uri != uri);
    }

    /// The artists to show, from those who are followed on Spotify.
    pub fn artists(&self, mut artists: Vec<Collection>) -> Vec<Collection> {
        let (followed, not): (Vec<_>, Vec<_>) =
            self.follows.iter().partition(|follow| follow.followed);
        artists.retain(|artist| !not.iter().any(|not| not.artist.uri == *artist.uri));
        let here = followed.into_iter().map(|follow| Collection {
            kind: Kind::Artist,
            ..follow.artist.collection()
        });
        let mut all: Vec<_> = here.filter(|artist| !artists.contains(artist)).collect();
        all.extend(artists);
        all
    }

    pub fn version(&self, uri: &str) -> Version {
        if let Some(made) = self.made.iter().find(|made| made.uri == uri) {
            return Version::Made(made.songs.clone());
        }
        let edited = self.edited.get(uri);
        Version::Edited(
            edited
                .map(|edited| edited.songs.clone())
                .unwrap_or_default(),
        )
    }

    pub fn keep_songs(&self, uri: &str) -> Kept {
        let count = self.edited.get(uri).map_or(0, |edited| edited.count);
        Kept(self.version(uri), count)
    }

    pub fn restore_songs(&mut self, uri: &str, Kept(version, count): Kept) {
        match version {
            Version::Made(songs) => {
                if let Some(made) = self.made_mut(uri) {
                    made.songs = songs;
                }
            }
            Version::Edited(songs) => {
                let edited = self.edited.entry(uri.to_owned()).or_default();
                edited.songs = songs;
                edited.count = count;
                self.tidy(uri);
            }
        }
    }

    /// Everything that Spotify does not know about playlists, likes and artists, in the order to tell it.
    /// What should be first in a list there comes last.
    pub fn changes(&self) -> Vec<Change> {
        let keep = |uri: &String, kept| Change::Keep {
            uri: uri.clone(),
            kept,
        };
        let removed = self.removed.iter().map(|uri| keep(uri, false));
        let saved = self.saved.iter().rev().map(|saved| keep(&saved.uri, true));
        let made = self.made.iter().rev().map(|made| Change::Make {
            uri: made.uri.clone(),
            name: made.name.clone(),
            songs: made.songs.clone(),
        });
        let likes = self.likes.iter().rev().map(|like| Change::Like {
            uri: like.uri.clone(),
            liked: like.liked,
        });
        let follows = self.follows.iter().rev().map(|follow| Change::Follow {
            artist: follow.artist.clone(),
            followed: follow.followed,
        });
        let edited = self.edited.iter();
        // Nobody will see those changes.
        let edited = edited.filter(|(uri, _)| !self.removed.contains(uri));
        let edited = edited.flat_map(|(uri, edited)| edited.changes(uri));
        removed
            .chain(saved)
            .chain(made)
            .chain(edited)
            .chain(likes)
            .chain(follows)
            .collect()
    }

    /// How many changes there are.
    pub fn count(&self) -> usize {
        let profile = usize::from(self.name.is_some()) + usize::from(self.picture.is_some());
        self.changes().len() + profile
    }

    /// Whether playlists that are on Spotify were removed here.
    pub fn has_removed(&self) -> bool {
        !self.removed.is_empty()
    }

    /// Spotify knows about this change now. If the change was to make a playlist, that is `made`
    /// there. The person may have gone on changing things while it was sent.
    pub fn sent(&mut self, change: &Change, made: Option<&str>) {
        match change {
            Change::Like { uri, liked } => {
                let count = self.likes.len();
                self.forget_like(uri);
                if self.likes.len() == count {
                    // They changed their mind.
                    self.like(uri, !liked);
                }
            }
            Change::Follow { artist, followed } => {
                let count = self.follows.len();
                self.forget_follow(&artist.uri);
                if self.follows.len() == count {
                    // They changed their mind.
                    self.set_follow(artist.clone(), !followed);
                }
            }
            Change::Make { uri, name, songs } => {
                if let Some(made) = made {
                    self.sent_playlist(uri, name, songs, made);
                }
            }
            Change::Keep { uri, kept } => {
                self.forget(uri);
                if !kept {
                    self.edited.remove(uri);
                }
            }
            Change::Rename { uri, name } => {
                let now = self.edited.get(uri).and_then(|edited| edited.name.as_ref());
                if now == Some(name) {
                    self.told_name(uri);
                }
            }
            Change::Cover { uri, cover } => {
                let now = self.edited.get(uri);
                if now.and_then(|edited| edited.cover.as_ref()) == Some(cover) {
                    self.told_cover(uri);
                }
            }
            Change::Songs { uri, edit } => {
                self.edited.entry(uri.clone()).or_default().sent_songs(edit);
                self.tidy(uri);
            }
        }
    }

    fn sent_playlist(&mut self, uri: &str, name: &str, songs: &[String], on_spotify: &str) {
        let Some(ix) = self.made.iter().position(|made| made.uri == uri) else {
            // It was deleted here in the meantime.
            self.removed.push(on_spotify.to_owned());
            return;
        };
        let made = self.made.remove(ix);
        let mut edited = Edited {
            name: (made.name != name).then_some(made.name),
            cover: made.cover.map(Picture::Chosen),
            count: made.songs.len(),
            songs: Vec::new(),
        };
        let missing = |from: &[String], list: &[String]| -> Vec<String> {
            let there: HashSet<_> = from.iter().collect();
            let missing = list.iter().filter(|song| !there.contains(song));
            missing.cloned().collect()
        };
        let gone = missing(&made.songs, songs).into_iter();
        edited.songs.extend(gone.map(|song| Edit::Remove(song, 0)));
        let new = missing(songs, &made.songs);
        if !new.is_empty() {
            edited.songs.push(Edit::Add(new));
        }
        self.edited.insert(on_spotify.to_owned(), edited);
        self.tidy(on_spotify);
    }

    /// Whether Spotify does not have this playlist.
    pub fn is_made(&self, uri: &str) -> bool {
        self.made.iter().any(|made| made.uri == uri)
    }

    /// Whether this playlist has other songs than on Spotify.
    pub fn has_other_songs(&self, uri: &str) -> bool {
        let edited = self.edited.get(uri);
        self.is_made(uri) || edited.is_some_and(|edited| !edited.songs.is_empty())
    }

    /// Whether this song is in a playlist only here.
    pub fn was_added(&self, uri: &str, song: &str) -> bool {
        let edited = self.edited.get(uri);
        let mut edits = edited.iter().flat_map(|edited| &edited.songs);
        edits.any(|edit| matches!(edit, Edit::Add(songs) if songs.iter().any(|s| s == song)))
    }

    /// The playlists to show, from those in the library on Spotify.
    pub fn playlists(&self, mut playlists: Vec<Collection>) -> Vec<Collection> {
        playlists.retain(|playlist| !self.removed.iter().any(|uri| **uri == *playlist.uri));
        for playlist in &mut playlists {
            if let Some(edited) = self.edited.get(&*playlist.uri) {
                edited.show_on(playlist);
            }
        }
        let made = self.made.iter().map(Made::collection);
        let saved = self.saved.iter().map(Saved::collection);
        let mut all: Vec<_> = made
            .chain(saved.filter(|saved| !playlists.contains(saved)))
            .collect();
        all.extend(playlists);
        all
    }

    pub fn make(&mut self, name: String, songs: Vec<String>) -> Collection {
        let made = Made {
            uri: format!("orbit:playlist:{}", Uuid::new_v4().simple()),
            name,
            cover: None,
            songs,
        };
        let collection = made.collection();
        self.made.insert(0, made);
        collection
    }

    /// Adds those songs to a playlist that are not in it. `now` is what is, and is brought up to
    /// date. Returns how many were added.
    pub fn add(&mut self, uri: &str, now: &mut Vec<String>, songs: Vec<String>) -> usize {
        let mut there: HashSet<_> = now.iter().cloned().collect();
        let mut added = songs;
        added.retain(|song| there.insert(song.clone()));
        let count = added.len();
        now.extend(added.iter().cloned());
        if let Some(made) = self.made_mut(uri) {
            made.songs.extend(added);
        } else if count > 0 {
            let edited = self.edited.entry(uri.to_owned()).or_default();
            edited.songs.push(Edit::Add(added));
            edited.count = now.len();
        }
        count
    }

    /// Takes a song out of a playlist that comes after `before` of the same.
    pub fn remove(&mut self, uri: &str, song: &str, before: usize, left: usize) {
        if let Some(made) = self.made_mut(uri) {
            take_out(&mut made.songs, song, before);
            return;
        }
        let was_added = self.was_added(uri, song);
        let edited = self.edited.entry(uri.to_owned()).or_default();
        if was_added {
            edited.take_back(|edit| edit == song);
        } else {
            let song = song.to_owned();
            edited.songs.push(Edit::Remove(song, before));
        }
        edited.count = left;
        self.tidy(uri);
    }

    /// Spotify has these songs in a playlist now, so changes to them here are over.
    pub fn told_songs(&mut self, uri: &str, songs: &[String]) {
        if let Some(edited) = self.edited.get_mut(uri) {
            edited.take_back(|song| songs.iter().any(|told| told == song));
            let told = |edit: &Edit| matches!(edit, Edit::Remove(song, _) if songs.contains(song));
            edited.songs.retain(|edit| !told(edit));
            self.tidy(uri);
        }
    }

    pub fn rename(&mut self, uri: &str, name: String) {
        if let Some(made) = self.made_mut(uri) {
            made.name = name;
        } else {
            self.edited.entry(uri.to_owned()).or_default().name = Some(name);
        }
    }

    /// Spotify knows the name.
    pub fn told_name(&mut self, uri: &str) {
        if let Some(edited) = self.edited.get_mut(uri) {
            edited.name = None;
            self.tidy(uri);
        }
    }

    pub fn set_cover(&mut self, uri: &str, cover: Picture) {
        if let Some(made) = self.made_mut(uri) {
            made.cover = match cover {
                Picture::Chosen(address) => Some(address),
                Picture::None => None,
            };
        } else {
            self.edited.entry(uri.to_owned()).or_default().cover = Some(cover);
        }
    }

    /// Spotify knows the cover.
    pub fn told_cover(&mut self, uri: &str) {
        if let Some(edited) = self.edited.get_mut(uri) {
            edited.cover = None;
            self.tidy(uri);
        }
    }

    /// Puts someone's playlist in the library.
    pub fn save(&mut self, playlist: &Collection) {
        let count = self.removed.len();
        self.removed.retain(|uri| **uri != *playlist.uri);
        if self.removed.len() == count {
            self.saved.insert(0, Saved::new(playlist));
        }
    }

    /// Takes a playlist out of the library.
    pub fn take_out(&mut self, uri: &str) {
        if !self.forget(uri) {
            self.removed.push(uri.to_owned());
        }
    }

    /// Whether this playlist is only in the library here.
    pub fn is_only_here(&self, uri: &str) -> bool {
        self.is_made(uri) || self.saved.iter().any(|saved| saved.uri == uri)
    }

    /// Spotify knows whether this playlist is in the library. Returns whether it was so only here.
    pub fn forget(&mut self, uri: &str) -> bool {
        let was_here = self.is_only_here(uri);
        self.made.retain(|made| made.uri != uri);
        self.saved.retain(|saved| saved.uri != uri);
        self.removed.retain(|removed| removed != uri);
        was_here
    }

    /// The playlists that look different on Spotify, or are not there.
    pub fn own_versions(&self) -> impl Iterator<Item = &str> {
        let made = self.made.iter().map(|made| made.uri.as_str());
        made.chain(self.edited.keys().map(String::as_str))
    }

    /// The addresses of all pictures in use.
    fn images(&self) -> HashSet<&str> {
        let made = self.made.iter().filter_map(|made| made.cover.as_deref());
        let edited = self
            .edited
            .values()
            .filter_map(|edited| edited.cover.as_ref());
        let chosen = edited
            .chain(&self.picture)
            .filter_map(|picture| match picture {
                Picture::Chosen(address) => Some(address.as_str()),
                Picture::None => None,
            });
        made.chain(chosen).collect()
    }

    fn made_mut(&mut self, uri: &str) -> Option<&mut Made> {
        self.made.iter_mut().find(|made| made.uri == uri)
    }

    /// Drops what no longer says anything.
    fn tidy(&mut self, uri: &str) {
        let plain = |edited: &Edited| {
            edited.name.is_none() && edited.cover.is_none() && edited.songs.is_empty()
        };
        if self.edited.get(uri).is_some_and(plain) {
            self.edited.remove(uri);
        }
    }
}

impl Edited {
    fn changes(&self, uri: &str) -> impl Iterator<Item = Change> {
        let name = self.name.iter().map(|name| Change::Rename {
            uri: uri.to_owned(),
            name: name.clone(),
        });
        let cover = self.cover.iter().map(|cover| Change::Cover {
            uri: uri.to_owned(),
            cover: cover.clone(),
        });
        let songs = self.songs.iter().map(|edit| Change::Songs {
            uri: uri.to_owned(),
            edit: edit.clone(),
        });
        name.chain(cover).chain(songs)
    }

    /// Spotify has made this change to the songs.
    fn sent_songs(&mut self, edit: &Edit) {
        let Edit::Add(sent) = edit else {
            if let Some(ix) = self.songs.iter().position(|other| other == edit) {
                self.songs.remove(ix);
            }
            return;
        };
        let here: HashSet<String> = self
            .songs
            .iter()
            .filter_map(|edit| match edit {
                Edit::Add(songs) => Some(songs.iter().cloned()),
                Edit::Remove(..) => None,
            })
            .flatten()
            .collect();
        self.take_back(|song| sent.iter().any(|sent| sent == song));
        // Those were taken out here while they were sent.
        let gone = sent.iter().filter(|song| !here.contains(*song)).cloned();
        self.songs.extend(gone.map(|song| Edit::Remove(song, 0)));
    }

    /// Forgets that songs were added.
    fn take_back(&mut self, is_one: impl Fn(&str) -> bool) {
        for edit in &mut self.songs {
            if let Edit::Add(songs) = edit {
                songs.retain(|song| !is_one(song));
            }
        }
        let is_nothing = |edit: &Edit| matches!(edit, Edit::Add(songs) if songs.is_empty());
        self.songs.retain(|edit| !is_nothing(edit));
    }

    fn show_on(&self, playlist: &mut Collection) {
        if let Some(name) = &self.name {
            playlist.name = name.as_str().into();
        }
        if !self.songs.is_empty() {
            playlist.detail = song_count(self.count);
        }
        if let Some(cover) = &self.cover {
            playlist.cover = match cover {
                Picture::Chosen(address) => vec![address.as_str().into()],
                Picture::None => Vec::new(),
            };
            playlist.thumbnail.clone_from(&playlist.cover);
        }
    }
}

impl Made {
    fn collection(&self) -> Collection {
        let cover: Vec<_> = self.cover.iter().map(|url| url.as_str().into()).collect();
        Collection {
            kind: Kind::Playlist,
            uri: self.uri.as_str().into(),
            name: self.name.as_str().into(),
            detail: song_count(self.songs.len()),
            artists: Vec::new(),
            thumbnail: cover.clone(),
            cover,
            rights: Rights {
                songs: true,
                details: true,
            },
        }
    }
}

impl Saved {
    pub fn uri(&self) -> &str {
        &self.uri
    }

    fn new(playlist: &Collection) -> Self {
        let owned = |urls: &[std::sync::Arc<str>]| urls.iter().map(|url| url.to_string()).collect();
        Self {
            uri: playlist.uri.to_string(),
            name: playlist.name.to_string(),
            detail: playlist.detail.to_string(),
            cover: owned(&playlist.cover),
            thumbnail: owned(&playlist.thumbnail),
        }
    }

    fn collection(&self) -> Collection {
        let shared = |urls: &[String]| urls.iter().map(|url| url.as_str().into()).collect();
        Collection {
            kind: Kind::Playlist,
            uri: self.uri.as_str().into(),
            name: self.name.as_str().into(),
            detail: self.detail.as_str().into(),
            artists: Vec::new(),
            cover: shared(&self.cover),
            thumbnail: shared(&self.thumbnail),
            rights: Rights::default(),
        }
    }
}

/// What the file holds.
type Accounts = BTreeMap<String, Local>;

struct Store {
    username: String,
    accounts: Accounts,
}

impl Global for Store {}

/// Whether changes to the profile stay here instead of going to Spotify.
pub fn is_chosen(cx: &App) -> bool {
    !settings::get(cx).save_to_spotify
}

/// The same for changes to the library. Without the one on Spotify, nobody would see what became of
/// them there.
pub fn keeps_library(cx: &App) -> bool {
    is_chosen(cx) || !settings::get(cx).sync_library
}

/// Reads the changes of the account that is signed in now.
pub fn open(username: String, cx: &mut App) {
    match read() {
        Ok(accounts) => cx.set_global(Store { username, accounts }),
        Err(error) => {
            // Nothing can be changed then, or it would replace what is in the file.
            log::error!("Could not read {FILE}: {error}");
            if cx.has_global::<Store>() {
                cx.remove_global::<Store>();
            }
        }
    }
}

fn read() -> io::Result<Accounts> {
    let path = config::path(FILE)?;
    match config::read(&path)? {
        Some(bytes) => Ok(serde_json::from_slice(&bytes)?),
        None => Ok(Accounts::new()),
    }
}

pub fn get(cx: &App) -> &Local {
    static NOTHING: LazyLock<Local> = LazyLock::new(Local::default);
    let store = cx.try_global::<Store>();
    let local = store.and_then(|store| store.accounts.get(&store.username));
    local.unwrap_or(&NOTHING)
}

/// Changes something and saves it. If that does not work, nothing changes.
pub fn change<T>(cx: &mut App, change: impl FnOnce(&mut Local) -> T) -> Result<T, Error> {
    let failed = |error: io::Error| Error::Unavailable(format!("{FILE}: {error}"));
    let Some(store) = cx.try_global::<Store>() else {
        return Err(failed(io::ErrorKind::NotFound.into()));
    };
    let (username, mut accounts) = (store.username.clone(), store.accounts.clone());
    let local = accounts.entry(username.clone()).or_default();
    let before = local.clone();
    let result = change(local);
    if *local == before {
        return Ok(result);
    }
    let unused: Vec<_> = {
        let used = local.images();
        let old = before.images().into_iter();
        old.filter(|image| !used.contains(image)).collect()
    };
    accounts.retain(|_, local| !local.is_empty());
    let json = serde_json::to_vec_pretty(&accounts).expect("changes are plain data");
    config::path(FILE)
        .and_then(|path| config::write(&path, &json))
        .map_err(failed)?;
    for image in unused {
        if let Err(error) = image_path(image).and_then(|path| config::remove(&path)) {
            log::warn!("Could not remove a picture: {error}");
        }
    }
    cx.set_global(Store { username, accounts });
    Ok(result)
}

/// Copies a playlist that only exists here, to bring it back after it was deleted.
pub fn copy(uri: &str, cx: &App) -> Option<Copy> {
    let mut made = get(cx).made.iter();
    let ix = made.position(|made| made.uri == uri)?;
    let made = get(cx).made[ix].clone();
    let cover = made.cover.as_deref().and_then(image).and_then(Result::ok);
    Some(Copy { made, ix, cover })
}

pub fn bring_back(copy: Copy, cx: &mut App) -> Result<Collection, Error> {
    let Copy {
        mut made,
        ix,
        cover,
    } = copy;
    made.cover = cover.map(|cover| save_image(&cover)).transpose()?;
    let collection = made.collection();
    change(cx, |local| {
        local.made.insert(ix.min(local.made.len()), made);
    })?;
    Ok(collection)
}

/// Keeps a picture and returns its address.
pub fn save_image(bytes: &[u8]) -> Result<String, Error> {
    let address = format!("{IMAGE_ADDRESS}{}", Uuid::new_v4().simple());
    image_path(&address)
        .and_then(|path| config::write(&path, bytes))
        .map_err(|error| Error::Unavailable(error.to_string()))?;
    Ok(address)
}

/// The picture with this address, or nothing if it is not one from here.
pub fn image(address: &str) -> Option<io::Result<Vec<u8>>> {
    address
        .starts_with(IMAGE_ADDRESS)
        .then(|| fs::read(image_path(address)?))
}

/// The picture with this address, which has to be one from here.
pub fn read_image(address: &str) -> Result<Vec<u8>, Error> {
    let image = image(address).unwrap_or_else(|| Err(io::ErrorKind::NotFound.into()));
    image.map_err(|error| Error::Unavailable(error.to_string()))
}

fn image_path(address: &str) -> io::Result<std::path::PathBuf> {
    let name = address.strip_prefix(IMAGE_ADDRESS).unwrap_or_default();
    // The file can be edited, and must not lead anywhere else.
    if name.is_empty() || !name.chars().all(|letter| letter.is_ascii_alphanumeric()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(config::path(IMAGES)?.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(songs: &[&str]) -> Vec<String> {
        songs.iter().map(|&song| song.to_owned()).collect()
    }

    fn playlist(uri: &str) -> Collection {
        let mut local = Local::default();
        let made = local.make(uri.to_owned(), Vec::new());
        Collection {
            uri: uri.into(),
            ..made
        }
    }

    fn names(playlists: Vec<Collection>) -> Vec<String> {
        let names = playlists.iter().map(|playlist| playlist.name.to_string());
        names.collect()
    }

    #[test]
    fn likes_go_on_top_of_those_on_spotify() {
        let mut local = Local::default();
        local.like("b", false);
        local.like("x", true);
        local.like("y", true);
        // Spotify has this one already, where it stays.
        local.like("c", true);
        assert_eq!(local.liked(owned(&["a", "b", "c"])), ["y", "x", "a", "c"]);
        // Changing one's mind leaves nothing behind.
        local.like("b", true);
        local.like("x", false);
        assert_eq!(local.liked(owned(&["a", "b"])), ["c", "y", "a", "b"]);
        local.told_likes(&owned(&["a", "c"]));
        assert_eq!(local.liked(owned(&["a"])), ["y", "a"]);
    }

    #[test]
    fn artists_are_followed_and_unfollowed() {
        let artist = |uri: &str| Collection {
            kind: Kind::Artist,
            ..playlist(uri)
        };
        let mut local = Local::default();
        local.follow(&artist("b"), false);
        local.follow(&artist("x"), true);
        let shown = local.artists(vec![artist("a"), artist("b")]);
        assert_eq!(shown, [artist("x"), artist("a")]);
        assert!(shown.iter().all(|artist| artist.kind == Kind::Artist));

        // Following someone again while Spotify is told that this is over.
        let [_, gone] = &local.changes()[..] else {
            panic!("there are two changes");
        };
        let gone = gone.clone();
        let first = local.changes()[0].clone();
        local.follow(&artist("b"), true);
        local.sent(&first, None);
        assert_eq!(local.artists(Vec::new()), [artist("b"), artist("x")]);
        local.sent(&gone, None);
        local.told_follows(&[artist("b")]);
        assert!(local.is_empty());
    }

    #[test]
    fn edited_songs_follow_what_changes_on_spotify() {
        let mut local = Local::default();
        let mut now = owned(&["a", "b", "a"]);
        assert_eq!(local.add("p", &mut now, owned(&["b", "x", "x"])), 1);
        assert_eq!(now, ["a", "b", "a", "x"]);
        local.remove("p", "a", 1, 3);
        let on_spotify = owned(&["a", "b", "a", "new"]);
        assert_eq!(local.version("p").of(on_spotify), ["a", "b", "new", "x"]);
        // It was only here, so taking it out leaves nothing behind.
        local.remove("p", "x", 0, 2);
        local.told_songs("p", &owned(&["a"]));
        assert!(local.is_empty());
    }

    #[test]
    fn a_song_can_come_back() {
        let mut local = Local::default();
        local.remove("p", "a", 0, 1);
        let mut now = local.version("p").of(owned(&["a", "b"]));
        assert_eq!(local.add("p", &mut now, owned(&["a"])), 1);
        assert_eq!(local.version("p").of(owned(&["a", "b"])), ["b", "a"]);
    }

    #[test]
    fn playlists_are_made_saved_edited_and_removed() {
        let mut local = Local::default();
        let made = local.make("Made".into(), owned(&["a"]));
        local.save(&playlist("s"));
        local.take_out("q");
        local.rename("p", "Renamed".into());
        local.set_cover("p", Picture::Chosen("orbit://images/1".into()));
        let shown = local.playlists(vec![playlist("p"), playlist("q")]);
        assert_eq!(shown[2].cover.len(), 1);
        assert_eq!(names(shown), ["Made", "s", "Renamed"]);

        // Each of them can be undone.
        local.save(&playlist("q"));
        local.take_out("s");
        local.take_out(&made.uri);
        local.told_name("p");
        local.told_cover("p");
        assert!(local.is_empty());
    }

    #[test]
    fn songs_go_back_to_how_they_were() {
        let mut local = Local::default();
        let made = local.make("Made".into(), owned(&["a", "b"])).uri;
        for uri in ["p", &made] {
            let kept = local.keep_songs(uri);
            local.add(uri, &mut owned(&["a", "b"]), owned(&["x"]));
            local.remove(uri, "a", 0, 2);
            local.restore_songs(uri, kept);
        }
        assert_eq!(local.version(&made).of(Vec::new()), ["a", "b"]);
        assert!(local.edited.is_empty());
    }

    /// Everything there is to send, as if Spotify took all of it.
    fn send_all(local: &mut Local) -> Vec<Change> {
        let mut sent = Vec::new();
        while let Some(change) = local.changes().into_iter().next() {
            local.sent(&change, Some("on-spotify"));
            sent.push(change);
            assert!(sent.len() < 50, "the same change comes again and again");
        }
        sent
    }

    #[test]
    fn nothing_is_left_once_everything_was_sent() {
        let mut local = Local::default();
        local.like("a", true);
        local.like("b", true);
        let made = local.make("Made".into(), owned(&["a"])).uri;
        local.set_cover(&made, Picture::Chosen("orbit://images/1".into()));
        local.save(&playlist("s"));
        local.rename("gone", "Never seen".into());
        local.take_out("gone");
        local.rename("p", "Renamed".into());
        local.add("p", &mut Vec::new(), owned(&["x", "y"]));
        local.remove("p", "a", 0, 1);
        let sent = send_all(&mut local);
        assert!(local.is_empty());
        assert_eq!(sent.len(), 9);
        // The playlist has to be there before its cover, and the latest like comes last.
        let cover = Change::Cover {
            uri: "on-spotify".into(),
            cover: Picture::Chosen("orbit://images/1".into()),
        };
        assert!(sent.contains(&cover));
        let liked = true;
        let uri = "b".into();
        assert_eq!(sent.last(), Some(&Change::Like { uri, liked }));
    }

    #[test]
    fn changes_made_while_sending_are_not_lost() {
        let mut local = Local::default();
        local.like("a", true);
        let made = local.make("Made".into(), owned(&["a", "b"])).uri;
        local.add("p", &mut Vec::new(), owned(&["x", "y"]));
        let sending = local.changes();
        local.like("a", false);
        local.rename(&made, "Other".into());
        local.remove(&made, "a", 0, 1);
        local.add(&made, &mut owned(&["b"]), owned(&["c"]));
        local.remove("p", "x", 0, 1);
        for change in &sending {
            local.sent(change, Some("on-spotify"));
        }
        assert_eq!(local.liked(owned(&["a"])), [""; 0]);
        let songs = local.version("on-spotify").of(owned(&["a", "b"]));
        assert_eq!(songs, ["b", "c"]);
        assert_eq!(local.version("p").of(owned(&["x", "y"])), ["y"]);
        let name = local.edited["on-spotify"].name.as_deref();
        assert_eq!(name, Some("Other"));
    }

    #[test]
    fn what_was_written_can_be_read() {
        let mut local = Local::default();
        local.like("a", true);
        local.make("Made".into(), owned(&["a"]));
        local.save(&playlist("s"));
        local.remove("p", "a", 0, 1);
        local.set_cover("p", Picture::None);
        let json = serde_json::to_string(&local).unwrap();
        assert_eq!(serde_json::from_str::<Local>(&json).unwrap(), local);
    }

    #[test]
    fn pictures_only_come_from_their_folder() {
        assert!(image("https://i.scdn.co/image/1").is_none());
        assert!(image("orbit://images/../settings").unwrap().is_err());
        assert!(image("orbit://images/").unwrap().is_err());
    }
}
