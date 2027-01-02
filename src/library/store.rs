use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{App, Context, EventEmitter, Task, prelude::*};

use super::{
    Deleted, Open,
    collection_page::Sort,
    follows::Follows,
    like_effect::{LONGEST, LikeEffect},
    likes::Likes,
    notice::{refuse, say_with_undo},
};
use crate::{
    language::Language,
    local::{self, Local, Version},
    settings,
    spotify::{self, Collection, Error, Found, Kind, Lyrics, Releases, Song},
};

/// How long to say that a like was not saved.
const REFUSAL_SHOWN: Duration = Duration::from_secs(5);

/// The person's library, loaded when they sign in.
///
/// It stays while a lost connection is restored, and is then refreshed.
pub struct Library {
    /// Present while someone is signed in.
    pub(super) source: Option<spotify::Library>,
    /// Someone is about to be signed in.
    connecting: bool,
    /// Spotify cannot be reached, although someone signed in.
    out_of_reach: bool,
    /// Whether what is above includes the library on Spotify.
    synced: bool,
    /// What the names and details above are in.
    language: Language,
    /// Begins with the liked songs.
    pub(super) playlists: Shelf,
    /// The songs of playlists that were changed here, by URI, until they are loaded again.
    pub(super) changed: HashMap<Arc<str>, Arc<[String]>>,
    /// The playlists without a cover of their own.
    pub(super) made_covers: HashSet<Arc<str>>,
    /// How the person sorted playlists, until the app closes.
    pub(super) sorts: HashMap<Arc<str>, Sort>,
    albums: Shelf,
    pub(super) artists: Shelf,
    pub(super) follows: Follows,
    /// Once loaded, so that opening them is instant.
    likes: Likes,
    /// Telling Spotify about likes, by song.
    saving: HashMap<String, Task<()>>,
    /// The songs and artists the person just liked or no longer likes, and since when.
    effects: Vec<(String, bool, Instant)>,
    /// Says when those are over.
    settling: Task<()>,
    /// The song whose like Spotify just refused, for as long as that is shown.
    refused: Option<(String, Task<()>)>,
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
    pub(super) fn settle(&mut self, loaded: Result<Vec<Collection>, Error>) {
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

/// Any name of an artist or album in the app can be pressed to see its page.
impl EventEmitter<Open> for Library {}

impl Library {
    pub fn new() -> Self {
        Self {
            source: None,
            connecting: false,
            out_of_reach: false,
            synced: true,
            language: Language::English,
            playlists: Shelf::Loading,
            changed: HashMap::new(),
            made_covers: HashSet::new(),
            sorts: HashMap::new(),
            albums: Shelf::Loading,
            artists: Shelf::Loading,
            follows: Follows::default(),
            likes: Likes::default(),
            saving: HashMap::new(),
            effects: Vec::new(),
            settling: Task::ready(()),
            refused: None,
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

    /// Who is signed in.
    pub fn username(&self) -> Option<String> {
        self.source.as_ref().map(spotify::Library::username)
    }

    /// Says whether a library is on its way.
    pub fn set_connecting(&mut self, connecting: bool, cx: &mut Context<Self>) {
        if self.connecting != connecting {
            self.connecting = connecting;
            cx.notify();
        }
    }

    /// Says whether Spotify cannot be reached, although someone signed in.
    pub fn set_out_of_reach(&mut self, out_of_reach: bool, cx: &mut Context<Self>) {
        if self.out_of_reach != out_of_reach {
            self.out_of_reach = out_of_reach;
            cx.notify();
        }
    }

    pub fn is_out_of_reach(&self) -> bool {
        self.out_of_reach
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
        self.likes.songs()
    }

    /// Whether the person likes this song, once that is known.
    pub fn is_liked(&self, uri: &str) -> Option<bool> {
        self.likes.contains(uri)
    }

    /// Whether the last change to this song's like was just refused.
    pub fn was_refused(&self, uri: &str) -> bool {
        self.refused.as_ref().is_some_and(|(song, _)| song == uri)
    }

    /// What the heart of this song or artist is doing, if the person just pressed it.
    pub fn like_effect(&self, uri: &str) -> Option<LikeEffect> {
        let mut effects = self.running_effects();
        effects.find_map(|(song, effect)| (song == uri).then_some(effect))
    }

    /// Whether a heart is breaking. Lists of liked songs keep its song until that is over, or it
    /// would not be seen.
    pub fn is_heart_breaking(&self) -> bool {
        self.running_effects().any(|(_, effect)| !effect.liked)
    }

    fn running_effects(&self) -> impl Iterator<Item = (&str, LikeEffect)> {
        self.effects.iter().filter_map(|(song, liked, since)| {
            let elapsed = since.elapsed();
            let liked = *liked;
            let effect = LikeEffect { liked, elapsed };
            (!effect.is_over()).then_some((song.as_str(), effect))
        })
    }

    /// Begins what the heart of a song or an artist does.
    pub(super) fn start_effect(&mut self, uri: &str, liked: bool, cx: &mut Context<Self>) {
        self.effects
            .retain(|(song, _, since)| song != uri && since.elapsed() < LONGEST);
        if cx.reduce_motion() {
            return;
        }
        self.effects.push((uri.to_owned(), liked, Instant::now()));
        self.settling = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LONGEST).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        });
    }

    pub(super) fn stop_effect(&mut self, uri: &str) {
        self.effects.retain(|(other, ..)| other != uri);
    }

    /// Likes a song or takes that back. It shows at once, and is undone if Spotify refuses.
    pub fn set_liked(&mut self, uri: &str, liked: bool, cx: &mut Context<Self>) {
        let was_liked = self.is_liked(uri);
        self.change_like(uri, liked, cx);
        if was_liked == Some(true) && self.is_liked(uri) == Some(false) {
            let (this, uri) = (cx.entity(), uri.to_owned());
            say_with_undo(t!("Removed from your liked songs"), cx, move |cx| {
                this.update(cx, |this, cx| this.change_like(&uri, true, cx));
            });
        }
    }

    /// Takes a like back without a message about it.
    pub(super) fn unlike_quietly(&mut self, uri: &str, cx: &mut Context<Self>) {
        self.change_like(uri, false, cx);
    }

    fn change_like(&mut self, uri: &str, liked: bool, cx: &mut Context<Self>) {
        self.refused = None;
        if local::keeps_library(cx) {
            if self.is_liked(uri) != Some(!liked) {
                return;
            }
            if let Err(error) = local::change(cx, |local| local.like(uri, liked)) {
                return refuse(t!("Couldn't save that"), &error, cx);
            }
            self.start_effect(uri, liked, cx);
            self.likes.show(uri, liked);
            return self.show_likes(cx);
        }
        self.start_effect(uri, liked, cx);
        if self.likes.change(uri, liked) {
            self.save_like(uri.to_owned(), liked, cx);
        }
        self.show_likes(cx);
    }

    fn save_like(&mut self, uri: String, liked: bool, cx: &mut Context<Self>) {
        let source = self.source.clone();
        let song = uri.clone();
        let task = cx.spawn(async move |this, cx| {
            let saved = match source {
                Some(source) => source.set_liked(song.clone(), liked).await,
                None => Err(signed_out()),
            };
            let _ = this.update(cx, |this, cx| match saved {
                Ok(()) => {
                    this.told(cx, |local| local.forget_like(&song));
                    match this.likes.saved(&song, liked) {
                        Some(liked) => this.save_like(song, liked, cx),
                        None => drop(this.saving.remove(&song)),
                    }
                }
                Err(error) => {
                    log::error!("Could not save a like: {error}");
                    this.saving.remove(&song);
                    this.likes.undo(&song);
                    this.stop_effect(&song);
                    this.refuse(song, cx);
                    this.show_likes(cx);
                }
            });
        });
        self.saving.insert(uri, task);
    }

    fn refuse(&mut self, uri: String, cx: &mut Context<Self>) {
        let hide = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFUSAL_SHOWN).await;
            let _ = this.update(cx, |this, cx| {
                this.refused = None;
                cx.notify();
            });
        });
        self.refused = Some((uri, hide));
    }

    /// Brings the number of liked songs up to date.
    fn show_likes(&mut self, cx: &mut Context<Self>) {
        let liked = self.liked_collection();
        if let Shelf::Ready(playlists) = &mut self.playlists
            && let (Some(first), Some(liked)) = (playlists.first_mut(), liked)
        {
            *first = liked;
        }
        cx.notify();
    }

    pub fn albums(&self) -> &Shelf {
        &self.albums
    }

    pub fn artists(&self) -> &Shelf {
        &self.artists
    }

    /// Begins again if the person decided whether to have the library on Spotify, or for another
    /// language.
    pub fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let settings = settings::get(cx);
        let is_as_synced = self.synced == settings.sync_library;
        if self.source.is_none() || (is_as_synced && self.language == settings.language) {
            return;
        }
        if is_as_synced {
            // What is there can stay until it is there in the other language.
            return self.load(cx);
        }
        for shelf in [&mut self.playlists, &mut self.albums, &mut self.artists] {
            *shelf = Shelf::Loading;
        }
        self.load(cx);
    }

    /// Loads everything, again if need be.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        for shelf in [&mut self.playlists, &mut self.albums, &mut self.artists] {
            shelf.begin();
        }
        self.likes.begin_loading();
        self.follows.begin_loading();
        cx.notify();

        let synced = settings::get(cx).sync_library;
        self.synced = synced;
        self.language = settings::get(cx).language;
        let artwork = source.clone();
        let spotify = synced.then_some(source);
        let playlists = or_nothing(spotify.clone().map(spotify::Library::playlists));
        let saved = or_nothing(spotify.clone().map(spotify::Library::saved));
        let artists = or_nothing(spotify.map(spotify::Library::artists));
        self.tasks = [
            cx.spawn(async move |this, cx| {
                let loaded = playlists.await;
                let bare = this.update(cx, |this, cx| {
                    let mut loaded = loaded.map(|playlists| local::get(cx).playlists(playlists));
                    let bare = loaded.iter().flatten().filter(|playlist| is_bare(playlist));
                    let bare: Vec<_> = bare.cloned().collect();
                    if let Ok(playlists) = &mut loaded {
                        keep_covers(playlists, this.playlists.collections());
                    }
                    let liked = this.liked_collection();
                    this.playlists.settle(
                        loaded.map(|playlists| liked.into_iter().chain(playlists).collect()),
                    );
                    cx.notify();
                    bare.into_iter()
                        .map(|playlist| (local::get(cx).version(&playlist.uri), playlist))
                        .collect::<Vec<_>>()
                });
                // One after the other, because each takes a few requests.
                for (version, playlist) in bare.into_iter().flatten() {
                    match with_cover(artwork.clone(), playlist, version).await {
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
                    if synced && let Ok(saved) = &loaded {
                        this.told(cx, |local| local.told_likes(&saved.songs));
                    }
                    this.albums.settle(loaded.map(|saved| {
                        this.likes.loaded(local::get(cx).liked(saved.songs));
                        saved.albums
                    }));
                    this.show_likes(cx);
                });
            }),
            cx.spawn(async move |this, cx| {
                let loaded = artists.await;
                let _ = this.update(cx, |this, cx| this.show_loaded_artists(loaded, synced, cx));
            }),
        ];
    }

    /// Shows a cover that was made for a playlist without one.
    pub(super) fn set_cover(&mut self, playlist: Collection, cx: &mut Context<Self>) {
        let made = self.made_covers.contains(&playlist.uri);
        if let Shelf::Ready(playlists) = &mut self.playlists
            && let Some(shown) = playlists.iter_mut().find(|shown| **shown == playlist)
            // The person may have chosen one in the meantime.
            && (made || shown.cover.is_empty())
        {
            self.made_covers.insert(playlist.uri);
            // The rest may have changed in the meantime.
            shown.cover = playlist.cover;
            shown.thumbnail = playlist.thumbnail;
            cx.notify();
        }
    }

    fn liked_collection(&self) -> Option<Collection> {
        let count = self.liked_songs().map(|songs| songs.len());
        Some(self.source.as_ref()?.liked_songs(count))
    }

    /// The URIs of the songs in `collection`.
    pub fn songs_in(
        &mut self,
        collection: &Collection,
        cx: &mut Context<Self>,
    ) -> Task<Result<Arc<[String]>, Error>> {
        if collection.kind == Kind::LikedSongs
            && let Some(songs) = self.liked_songs()
        {
            return Task::ready(Ok(songs.clone()));
        }
        self.changed.remove(&collection.uri);
        let source = self.source.clone();
        let collection = collection.clone();
        let version = local::get(cx).version(&collection.uri);
        cx.background_spawn(async move {
            let source = source.ok_or_else(signed_out)?;
            Ok(songs_as_left(source, collection, version).await?.into())
        })
    }

    /// When each song in this playlist was added, in milliseconds since 1970. Those that are only
    /// here are missing.
    pub fn dates_in(
        &self,
        playlist: &Collection,
        cx: &mut Context<Self>,
    ) -> Task<Result<HashMap<String, i64>, Error>> {
        if local::get(cx).version(&playlist.uri).is_made() {
            return Task::ready(Ok(HashMap::new()));
        }
        let source = self.source.clone();
        let uri = playlist.uri.clone();
        cx.background_spawn(async move { source.ok_or_else(signed_out)?.dates_in(uri).await })
    }

    /// Whether these are other songs than the ones Spotify has in this collection, and would play.
    pub fn has_other_songs(&self, collection: &Collection, cx: &App) -> bool {
        let local = local::get(cx);
        match collection.kind {
            Kind::LikedSongs => local.has_likes(),
            _ => local.has_other_songs(&collection.uri),
        }
    }

    /// The liked songs, if they are not the same as on Spotify.
    pub fn other_liked_songs(&self, cx: &App) -> Option<Arc<[String]>> {
        let differ = local::get(cx).has_likes();
        self.liked_songs().filter(|_| differ).cloned()
    }

    /// Forgets every change that is not on Spotify.
    pub fn forget_local(&mut self, cx: &mut Context<Self>) -> Result<(), Error> {
        let versions: Vec<Arc<str>> = local::get(cx).own_versions().map(Arc::from).collect();
        local::change(cx, |local| *local = Local::default())?;
        for uri in versions {
            // Its page would still show what it was.
            cx.emit(Deleted(uri));
        }
        self.changed.clear();
        self.made_covers.clear();
        self.playlists = Shelf::Loading;
        self.load(cx);
        Ok(())
    }

    /// Changes here are over once Spotify knows better.
    pub(super) fn told(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Local)) {
        if let Err(error) = local::change(cx, change) {
            log::error!("Could not save a change: {error}");
        }
    }

    /// An album or artist in full, of which only the name and URI are known.
    pub fn look_up(
        &self,
        known: Collection,
        cx: &mut Context<Self>,
    ) -> Task<Result<Collection, Error>> {
        let source = self.source.clone();
        cx.background_spawn(async move { source.ok_or_else(signed_out)?.look_up(known).await })
    }

    /// The albums and singles of the artist with this URI.
    pub fn releases(
        &self,
        artist: Arc<str>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Releases, Error>> {
        let source = self.source.clone();
        cx.background_spawn(async move { source.ok_or_else(signed_out)?.releases(artist).await })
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

    /// The small cover of the song with this URI, as an encoded image.
    pub fn cover(&self, uri: String, cx: &mut Context<Self>) -> Task<Option<Vec<u8>>> {
        let source = self.source.clone();
        cx.background_spawn(async move { source?.cover(uri).await })
    }

    /// The lyrics of the song with this URI, if anyone has them.
    pub fn lyrics(
        &self,
        uri: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<Option<Lyrics>, Error>> {
        let source = self.source.clone();
        cx.background_spawn(async move { source.ok_or_else(signed_out)?.lyrics(uri).await })
    }

    /// The same lyrics with the times of the words, if anyone has them.
    pub fn word_times(
        &self,
        uri: String,
        lyrics: Lyrics,
        cx: &mut Context<Self>,
    ) -> Task<Result<Option<Lyrics>, Error>> {
        let source = self.source.clone();
        cx.background_spawn(async move {
            let source = source.ok_or_else(signed_out)?;
            source.word_times(uri, lyrics).await
        })
    }

    /// Searches all of Spotify, not only what was saved.
    pub fn search(&self, text: String, cx: &mut Context<Self>) -> Task<Result<Found, Error>> {
        let source = self.source.clone();
        cx.background_spawn(async move { source.ok_or_else(signed_out)?.search(text).await })
    }
}

/// What Spotify answers, or nothing if it is not asked.
async fn or_nothing<T: Default>(
    asked: Option<impl Future<Output = Result<T, Error>>>,
) -> Result<T, Error> {
    match asked {
        Some(asked) => asked.await,
        None => Ok(T::default()),
    }
}

/// The songs in a collection, with the changes that Spotify does not know about.
async fn songs_as_left(
    source: spotify::Library,
    collection: Collection,
    version: Version,
) -> Result<Vec<String>, Error> {
    let songs = if version.is_made() {
        Vec::new()
    } else {
        source.songs_in(collection).await?
    };
    Ok(version.of(songs))
}

/// Makes a cover for a playlist from its songs.
pub(super) async fn with_cover(
    source: spotify::Library,
    playlist: Collection,
    version: Version,
) -> Result<Collection, Error> {
    let songs = songs_as_left(source.clone(), playlist.clone(), version).await?;
    source.with_cover(playlist, songs).await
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

pub(super) fn signed_out() -> Error {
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
