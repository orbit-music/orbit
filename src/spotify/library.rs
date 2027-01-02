//! What the person has saved: playlists, songs, albums and artists.

use std::{
    cmp::Reverse,
    collections::HashMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use librespot_core::{Session, SpotifyId};
use librespot_protocol::{
    extension_kind::ExtensionKind,
    metadata::{self, AlbumGroup, Image, ImageGroup, image::Size},
    playlist4_external::{ListAttributes, MetaItem, SelectedListContent},
};
use protobuf::Message;
use reqwest::{
    Method,
    header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue},
};
use serde::Serialize;
use uuid::Uuid;

use super::{Error, player, runtime};

const PLAYLISTS_PER_PAGE: usize = 120;
const SAVED_PER_PAGE: u32 = 300;
/// How many things to ask about in one request.
const BATCH: usize = 50;
/// Sharp enough for a card in a grid, and for a row in a list.
pub(super) const CARD_COVER: i32 = 300;
pub(super) const ROW_COVER: i32 = 64;
/// The largest there is.
pub(super) const FULL_COVER: i32 = 640;

/// Reads the person's library and searches Spotify, for as long as the connection lasts.
#[derive(Clone)]
pub struct Library(pub(super) Session);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    LikedSongs,
    Playlist,
    Album,
    Artist,
}

/// Something with songs in it.
#[derive(Clone, Debug)]
pub struct Collection {
    pub kind: Kind,
    pub uri: Arc<str>,
    pub name: Arc<str>,
    /// Who made it or how long it is. May be empty.
    pub detail: Arc<str>,
    /// Who made it, if it is an album.
    pub artists: Vec<Credit>,
    /// Where to download its cover, and a smaller version. Either one picture, four that make a
    /// grid, or none.
    pub cover: Vec<Arc<str>>,
    pub thumbnail: Vec<Arc<str>>,
    pub rights: Rights,
}

/// What the person may change about a playlist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    /// Which songs are in it.
    pub songs: bool,
    /// Its name. Only so for their own playlists.
    pub details: bool,
}

/// The same collection stays the same when it is renamed or gets another cover.
impl PartialEq for Collection {
    fn eq(&self, other: &Self) -> bool {
        self.uri == other.uri
    }
}

/// The name of an artist or album, and where to find it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credit {
    pub name: Arc<str>,
    /// Missing if Spotify has no page for it.
    pub uri: Option<Arc<str>>,
}

impl Credit {
    /// What the name stands for. Its cover is still to be looked up.
    pub fn collection(&self) -> Option<Collection> {
        let uri = self.uri.clone()?;
        let kind = if is(&uri, "artist") {
            Kind::Artist
        } else if is(&uri, "album") {
            Kind::Album
        } else {
            return None;
        };
        Some(Collection {
            kind,
            uri,
            name: self.name.clone(),
            detail: "".into(),
            artists: Vec::new(),
            cover: Vec::new(),
            thumbnail: Vec::new(),
            rights: Rights::default(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Song {
    pub title: Arc<str>,
    pub artists: Vec<Credit>,
    pub album: Credit,
    /// Length in seconds.
    pub duration: f32,
    pub thumbnail: Option<Arc<str>>,
    /// Where to download its cover in full.
    pub cover: Option<Arc<str>>,
}

impl Song {
    pub fn artist_names(&self) -> String {
        let names: Vec<_> = self.artists.iter().map(|artist| &*artist.name).collect();
        names.join(", ")
    }
}

/// Songs and albums, which Spotify keeps in one list. The latest come first.
#[derive(Default)]
pub struct Saved {
    pub songs: Vec<String>,
    pub albums: Vec<Collection>,
}

/// What an artist made, the latest first. The covers say the year instead of the artist.
pub struct Releases {
    pub albums: Vec<Collection>,
    pub singles: Vec<Collection>,
}

/// Adds to one of the person's saved lists, or removes from it. Spotify's own apps send the same,
/// which is not part of its public API.
#[derive(Serialize)]
struct SavedChange<'a> {
    username: &'a str,
    set: &'a str,
    items: [SavedItem<'a>; 1],
    client_update_id: &'a str,
}

#[derive(Serialize)]
struct SavedItem<'a> {
    uri: &'a str,
    /// In seconds since 1970.
    added_at: u64,
    is_removed: bool,
}

impl Library {
    pub(super) fn new(session: Session) -> Self {
        Self(session)
    }

    pub fn username(&self) -> String {
        self.0.username()
    }

    /// The cover of a song, as an encoded image.
    pub async fn cover(self, uri: String) -> Option<Vec<u8>> {
        let cover = runtime::spawn(async move { Ok(player::cover(&self.0, &uri).await) });
        cover.await.ok().flatten()
    }

    /// The liked songs as a collection. How many there are may not be known yet.
    pub fn liked_songs(&self, count: Option<usize>) -> Collection {
        Collection {
            kind: Kind::LikedSongs,
            uri: format!("spotify:user:{}:collection", self.0.username()).into(),
            name: t!("Liked Songs").into(),
            detail: count.map(song_count).unwrap_or_default(),
            artists: Vec::new(),
            cover: Vec::new(),
            thumbnail: Vec::new(),
            rights: Rights::default(),
        }
    }

    pub async fn playlists(self) -> Result<Vec<Collection>, Error> {
        runtime::spawn(async move {
            let mut playlists = Vec::new();
            let mut from = 0;
            loop {
                let client = self.0.spclient();
                let page = client.get_rootlist(from, Some(PLAYLISTS_PER_PAGE)).await?;
                let page: SelectedListContent = parse(&page)?;
                playlists.extend(playlists_in(&page, &self.0.username()));
                let count = page.contents.items.len();
                from += count;
                if count == 0 || from >= page.length() as usize {
                    return Ok(playlists);
                }
            }
        })
        .await
    }

    /// Makes a cover for a playlist without one, from the albums its first songs are on.
    pub async fn with_cover(
        self,
        playlist: Collection,
        mut songs: Vec<String>,
    ) -> Result<Collection, Error> {
        songs.truncate(BATCH);
        let covers = runtime::spawn(async move {
            self.describe(ExtensionKind::TRACK_V4, &songs, song_covers)
                .await
        });
        let covers = covers.await?.into_iter().flatten().flatten();
        let (cover, thumbnail) = grid(covers).into_iter().unzip();
        Ok(Collection {
            cover,
            thumbnail,
            ..playlist
        })
    }

    pub async fn saved(self) -> Result<Saved, Error> {
        runtime::spawn(async move {
            let uris = self.saved_uris("collection").await?;
            let (songs, others): (Vec<_>, Vec<_>) =
                uris.into_iter().partition(|uri| is(uri, "track"));
            let albums: Vec<_> = others.into_iter().filter(|uri| is(uri, "album")).collect();
            let albums = self
                .describe(ExtensionKind::ALBUM_V4, &albums, album)
                .await?;
            Ok(Saved {
                songs,
                albums: albums.into_iter().flatten().collect(),
            })
        })
        .await
    }

    /// Adds a song to the liked songs or removes it. Doing either twice changes nothing.
    pub async fn set_liked(self, uri: String, liked: bool) -> Result<(), Error> {
        self.set_saved("collection", uri, liked).await
    }

    /// Follows an artist or no longer does. Doing either twice changes nothing.
    pub async fn set_following(self, uri: String, followed: bool) -> Result<(), Error> {
        self.set_saved("artist", uri, followed).await
    }

    /// Adds something to one of the person's saved lists, or removes it.
    async fn set_saved(self, set: &'static str, uri: String, saved: bool) -> Result<(), Error> {
        runtime::spawn(async move {
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            let change = SavedChange {
                username: &self.0.username(),
                set,
                items: [SavedItem {
                    uri: &uri,
                    added_at: now.unwrap_or_default().as_secs(),
                    is_removed: !saved,
                }],
                client_update_id: &Uuid::new_v4().simple().to_string(),
            };
            let body = serde_json::to_vec(&change)
                .map_err(|error| Error::Unavailable(error.to_string()))?;
            let json = HeaderValue::from_static("application/json");
            let headers = HeaderMap::from_iter([(ACCEPT, json.clone()), (CONTENT_TYPE, json)]);
            self.0
                .spclient()
                .request(
                    &Method::POST,
                    "/collection/v2/write",
                    Some(headers),
                    Some(&body),
                )
                .await?;
            Ok(())
        })
        .await
    }

    pub async fn artists(self) -> Result<Vec<Collection>, Error> {
        runtime::spawn(async move {
            let mut uris = self.saved_uris("artist").await?;
            uris.retain(|uri| is(uri, "artist"));
            let artists = self
                .describe(ExtensionKind::ARTIST_V4, &uris, artist)
                .await?;
            Ok(artists.into_iter().flatten().collect())
        })
        .await
    }

    /// An album or artist in full, of which only the URI has to be known.
    pub async fn look_up(self, known: Collection) -> Result<Collection, Error> {
        runtime::spawn(async move {
            let uri = &known.uri;
            match known.kind {
                Kind::Album => Ok(album(
                    uri,
                    &self.lookup(ExtensionKind::ALBUM_V4, uri).await?,
                )),
                Kind::Artist => Ok(artist(
                    uri,
                    &self.lookup(ExtensionKind::ARTIST_V4, uri).await?,
                )),
                Kind::LikedSongs | Kind::Playlist => Ok(known),
            }
        })
        .await
    }

    /// The albums and singles of the artist with this URI.
    pub async fn releases(self, artist: Arc<str>) -> Result<Releases, Error> {
        runtime::spawn(async move {
            let artist: metadata::Artist = self.lookup(ExtensionKind::ARTIST_V4, &artist).await?;
            let (albums, singles) = tokio::try_join!(
                self.releases_in(&artist.album_group),
                self.releases_in(&artist.single_group),
            )?;
            Ok(Releases { albums, singles })
        })
        .await
    }

    async fn releases_in(&self, groups: &[AlbumGroup]) -> Result<Vec<Collection>, Error> {
        let uris = newest_versions(groups);
        let releases = self
            .describe(ExtensionKind::ALBUM_V4, &uris, release)
            .await?;
        Ok(latest_first(releases.into_iter().flatten().collect()))
    }

    /// The songs in a collection. For an artist, those are their most popular ones.
    pub async fn songs_in(self, collection: Collection) -> Result<Vec<String>, Error> {
        runtime::spawn(async move {
            let uri = &collection.uri;
            match collection.kind {
                Kind::LikedSongs => {
                    let mut uris = self.saved_uris("collection").await?;
                    uris.retain(|uri| is(uri, "track"));
                    Ok(uris)
                }
                Kind::Playlist => {
                    let playlist = self.playlist(uri).await?;
                    let items = &playlist.contents.items;
                    if items.len() < playlist.length() as usize {
                        log::warn!("Got {} of {} songs", items.len(), playlist.length());
                    }
                    let songs = items.iter().map(|item| item.uri().to_owned());
                    Ok(songs.filter(|uri| is(uri, "track")).collect())
                }
                Kind::Album => {
                    let album = self.lookup(ExtensionKind::ALBUM_V4, uri).await?;
                    Ok(songs_of_album(&album))
                }
                Kind::Artist => {
                    let artist = self.lookup(ExtensionKind::ARTIST_V4, uri).await?;
                    Ok(songs_of_artist(&artist, &self.0.country()))
                }
            }
        })
        .await
    }

    /// When each song in the playlist with this URI was added, in milliseconds since 1970.
    pub async fn dates_in(self, uri: Arc<str>) -> Result<HashMap<String, i64>, Error> {
        runtime::spawn(async move {
            let playlist = self.playlist(&uri).await?;
            let items = playlist.contents.items.iter();
            Ok(items
                .map(|item| (item.uri().to_owned(), item.attributes.timestamp()))
                .collect())
        })
        .await
    }

    async fn playlist(&self, uri: &str) -> Result<SelectedListContent, Error> {
        let id = uri.rsplit(':').next().unwrap_or_default();
        let id = SpotifyId::from_base62(id)?;
        parse(&self.0.spclient().get_playlist(&id).await?)
    }

    /// The songs in the collection with this URI.
    pub(super) async fn songs_of(self, uri: Arc<str>) -> Result<Vec<String>, Error> {
        let kind = if is(&uri, "user") && uri.ends_with(":collection") {
            Kind::LikedSongs
        } else if is(&uri, "album") {
            Kind::Album
        } else if is(&uri, "artist") {
            Kind::Artist
        } else {
            Kind::Playlist
        };
        self.songs_in(Collection {
            kind,
            uri,
            name: "".into(),
            detail: "".into(),
            artists: Vec::new(),
            cover: Vec::new(),
            thumbnail: Vec::new(),
            rights: Rights::default(),
        })
        .await
    }

    /// What to show for each of these songs, or nothing for those Spotify no longer has.
    pub async fn songs(self, uris: Vec<String>) -> Result<Vec<Option<Song>>, Error> {
        runtime::spawn(async move { self.describe(ExtensionKind::TRACK_V4, &uris, song).await })
            .await
    }

    /// Everything in one of the person's saved lists, the latest first.
    async fn saved_uris(&self, set: &str) -> Result<Vec<String>, Error> {
        let mut items = Vec::new();
        let mut token = None;
        loop {
            let client = self.0.spclient();
            let page = client
                .get_collection_page(set, token.as_deref(), SAVED_PER_PAGE)
                .await?;
            items.extend(page.items.into_iter().filter(|item| !item.is_removed));
            let next = page.next_page_token.filter(|next| !next.is_empty());
            // The same token again would go on forever.
            if next.is_none() || next == token {
                break;
            }
            token = next;
        }
        items.sort_by_key(|item| Reverse(item.added_at));
        Ok(items.into_iter().map(|item| item.uri).collect())
    }

    async fn lookup<M: Message>(&self, kind: ExtensionKind, uri: &str) -> Result<M, Error> {
        let uris = [uri.to_owned()];
        let mut found = self.0.spclient().get_metadata_batch(kind, &uris).await?;
        match found.remove(uri) {
            Some(bytes) => parse(&bytes),
            None => Err(Error::Unavailable(format!("Spotify has nothing on {uri}"))),
        }
    }

    /// Looks everything up and reads it with `read`, in the same order.
    pub(super) async fn describe<M: Message, T>(
        &self,
        kind: ExtensionKind,
        uris: &[String],
        read: fn(&str, &M) -> T,
    ) -> Result<Vec<Option<T>>, Error> {
        let mut described = Vec::with_capacity(uris.len());
        for uris in uris.chunks(BATCH) {
            let found = self.0.spclient().get_metadata_batch(kind, uris).await?;
            described.extend(uris.iter().map(|uri| {
                let message = parse::<M>(found.get(uri)?)
                    .inspect_err(|error| log::warn!("Could not read {uri}: {error}"));
                Some(read(uri, &message.ok()?))
            }));
        }
        Ok(described)
    }
}

pub(super) fn parse<M: Message>(bytes: &[u8]) -> Result<M, Error> {
    M::parse_from_bytes(bytes).map_err(|error| Error::Unavailable(error.to_string()))
}

/// Whether this is, say, `spotify:track:…` for the kind `track`.
pub(super) fn is(uri: &str, kind: &str) -> bool {
    uri.split(':').nth(1) == Some(kind)
}

/// The list also has the beginnings and ends of folders in it, which are left out.
fn playlists_in(page: &SelectedListContent, username: &str) -> Vec<Collection> {
    let contents = &page.contents;
    contents
        .items
        .iter()
        .zip(&contents.meta_items)
        .filter(|(item, about)| is(item.uri(), "playlist") && !about.attributes.name().is_empty())
        .map(|(item, about)| {
            let cover = playlist_cover(&about.attributes, "default");
            let small = playlist_cover(&about.attributes, "small").or_else(|| cover.clone());
            let cover = cover.or_else(|| image_url(about.attributes.picture()));
            Collection {
                kind: Kind::Playlist,
                uri: item.uri().into(),
                name: about.attributes.name().into(),
                detail: song_count(about.length().max(0) as usize),
                artists: Vec::new(),
                thumbnail: small.or_else(|| cover.clone()).into_iter().collect(),
                cover: cover.into_iter().collect(),
                rights: rights(about, username),
            }
        })
        .collect()
}

fn rights(playlist: &MetaItem, username: &str) -> Rights {
    let own = playlist.owner_username() == username;
    Rights {
        songs: own || playlist.capabilities.can_edit_items(),
        details: own,
    }
}

fn playlist_cover(playlist: &ListAttributes, size: &str) -> Option<Arc<str>> {
    let mut sizes = playlist.picture_size.iter();
    sizes
        .find(|picture| picture.target_name() == size)
        .map(|picture| picture.url())
        .filter(|url| url.starts_with("https://"))
        .map(Arc::from)
}

fn album(uri: &str, album: &metadata::Album) -> Collection {
    let cover = |width| cover(&album.cover_group, &album.cover, width);
    Collection {
        kind: Kind::Album,
        uri: uri.into(),
        name: album.name().into(),
        detail: names(&album.artist),
        artists: credits(&album.artist),
        cover: cover(CARD_COVER).into_iter().collect(),
        thumbnail: cover(ROW_COVER).into_iter().collect(),
        rights: Rights::default(),
    }
}

/// Year, month and day, the last two of which may be 0.
type Date = (i32, i32, i32);

fn release(uri: &str, found: &metadata::Album) -> (Date, Collection) {
    let date = (found.date.year(), found.date.month(), found.date.day());
    let year = match date.0 {
        0 => "".into(),
        year => year.to_string().into(),
    };
    let release = Collection {
        detail: year,
        ..album(uri, found)
    };
    (date, release)
}

fn latest_first(mut releases: Vec<(Date, Collection)>) -> Vec<Collection> {
    releases.retain(|(_, release)| !release.name.is_empty());
    releases.sort_by_key(|(date, _)| Reverse(*date));
    releases.into_iter().map(|(_, release)| release).collect()
}

/// Each group has all versions of one album, the current one first.
fn newest_versions(groups: &[AlbumGroup]) -> Vec<String> {
    let current = groups.iter().filter_map(|group| group.album.first());
    current
        .filter_map(|album| uri_of("album", album.gid()))
        .map(|uri| uri.to_string())
        .collect()
}

fn artist(uri: &str, artist: &metadata::Artist) -> Collection {
    let portrait = |width| cover(&artist.portrait_group, &artist.portrait, width);
    Collection {
        kind: Kind::Artist,
        uri: uri.into(),
        name: artist.name().into(),
        detail: "".into(),
        artists: Vec::new(),
        cover: portrait(CARD_COVER).into_iter().collect(),
        thumbnail: portrait(ROW_COVER).into_iter().collect(),
        rights: Rights::default(),
    }
}

pub(super) fn song(_: &str, track: &metadata::Track) -> Song {
    let album = &track.album;
    Song {
        title: track.name().into(),
        artists: credits(&track.artist),
        album: Credit {
            name: album.name().into(),
            uri: uri_of("album", album.gid()),
        },
        duration: track.duration() as f32 / 1000.,
        thumbnail: cover(&album.cover_group, &album.cover, ROW_COVER),
        cover: cover(&album.cover_group, &album.cover, FULL_COVER),
    }
}

/// The cover of the album a song is on, and a smaller version.
type Covers = (Arc<str>, Arc<str>);

fn song_covers(_: &str, track: &metadata::Track) -> Option<Covers> {
    let album = &track.album;
    let cover = |width| cover(&album.cover_group, &album.cover, width);
    Some((cover(CARD_COVER)?, cover(ROW_COVER)?))
}

/// The first four different covers, or only the first if there are fewer.
fn grid(covers: impl IntoIterator<Item = Covers>) -> Vec<Covers> {
    let mut grid = Vec::with_capacity(4);
    for cover in covers {
        if !grid.contains(&cover) {
            grid.push(cover);
        }
        if grid.len() == 4 {
            return grid;
        }
    }
    grid.truncate(1);
    grid
}

fn songs_of_album(album: &metadata::Album) -> Vec<String> {
    song_uris(album.disc.iter().flat_map(|disc| &disc.track))
}

/// What is popular differs by country.
fn songs_of_artist(artist: &metadata::Artist, country: &str) -> Vec<String> {
    let top = &artist.top_track;
    top.iter()
        .find(|top| top.country() == country)
        .or_else(|| top.first())
        .map(|top| song_uris(&top.track))
        .unwrap_or_default()
}

fn song_uris<'a>(tracks: impl IntoIterator<Item = &'a metadata::Track>) -> Vec<String> {
    tracks
        .into_iter()
        .filter_map(|track| uri_of("track", track.gid()))
        .map(|uri| uri.to_string())
        .collect()
}

fn names(artists: &[metadata::Artist]) -> Arc<str> {
    let names: Vec<_> = artists.iter().map(|artist| artist.name()).collect();
    names.join(", ").into()
}

fn credits(artists: &[metadata::Artist]) -> Vec<Credit> {
    let artists = artists.iter();
    artists
        .map(|artist| Credit {
            name: artist.name().into(),
            uri: uri_of("artist", artist.gid()),
        })
        .collect()
}

fn uri_of(kind: &str, id: &[u8]) -> Option<Arc<str>> {
    let id = SpotifyId::from_raw(id).ok()?.to_base62();
    Some(format!("spotify:{kind}:{id}").into())
}

pub fn song_count(count: usize) -> Arc<str> {
    match count {
        1 => t!("1 song").into(),
        count => t!("{count} songs", count).into(),
    }
}

/// The smallest image at least `width` wide, or else the largest.
fn cover(group: &ImageGroup, single: &[Image], width: i32) -> Option<Arc<str>> {
    let images = if group.image.is_empty() {
        single
    } else {
        &group.image
    };
    images
        .iter()
        .filter(|image| width_of(image) >= width)
        .min_by_key(|image| width_of(image))
        .or_else(|| images.iter().max_by_key(|image| width_of(image)))
        .and_then(|image| image_url(image.file_id()))
}

fn width_of(image: &Image) -> i32 {
    match (image.width(), image.size()) {
        (0, Size::SMALL) => 64,
        (0, Size::DEFAULT) => 300,
        (0, Size::LARGE | Size::XLARGE) => 640,
        (width, _) => width,
    }
}

pub(super) fn image_url(id: &[u8]) -> Option<Arc<str>> {
    let hex: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    (!hex.is_empty()).then(|| format!("https://i.scdn.co/image/{hex}").into())
}

#[cfg(test)]
mod tests {
    use librespot_protocol::playlist4_external::{Item, MetaItem};

    use super::*;

    #[test]
    fn playlists_are_told_apart_from_folders() {
        let mut page = SelectedListContent::new();
        let contents = page.contents.mut_or_insert_default();
        for (uri, name) in [
            ("spotify:start-group:1:Folder", ""),
            ("spotify:playlist:abc", "Morning"),
            ("spotify:end-group:1", ""),
        ] {
            let mut item = Item::new();
            item.set_uri(uri.into());
            contents.items.push(item);
            let mut about = MetaItem::new();
            about
                .attributes
                .mut_or_insert_default()
                .set_name(name.into());
            about.set_length(1);
            contents.meta_items.push(about);
        }
        let playlists = playlists_in(&page, "me");
        assert_eq!(playlists.len(), 1);
        assert_eq!(&*playlists[0].name, "Morning");
        assert_eq!(&*playlists[0].detail, "1 song");
    }

    #[test]
    fn covers_are_just_large_enough() {
        let image = |size, id| {
            let mut image = Image::new();
            image.set_size(size);
            image.set_file_id(vec![id]);
            image
        };
        let images = [
            image(Size::LARGE, 3),
            image(Size::SMALL, 1),
            image(Size::DEFAULT, 2),
        ];
        let url = |width| cover(&ImageGroup::new(), &images, width);
        assert_eq!(url(64).as_deref(), Some("https://i.scdn.co/image/01"));
        assert_eq!(url(100).as_deref(), Some("https://i.scdn.co/image/02"));
        assert_eq!(url(2000).as_deref(), Some("https://i.scdn.co/image/03"));
        assert_eq!(cover(&ImageGroup::new(), &[], 64), None);
    }

    #[test]
    fn songs_know_where_their_artists_and_album_are() {
        let mut track = metadata::Track::new();
        for (name, id) in [("One", vec![1; 16]), ("Two", Vec::new())] {
            let mut artist = metadata::Artist::new();
            artist.set_name(name.into());
            artist.set_gid(id);
            track.artist.push(artist);
        }
        track.album.mut_or_insert_default().set_gid(vec![2; 16]);
        let song = song("", &track);
        let artist = song.artists[0].collection().unwrap();
        assert_eq!((artist.kind, &*artist.name), (Kind::Artist, "One"));
        assert!(song.artists[1].collection().is_none());
        assert_eq!(song.album.collection().unwrap().kind, Kind::Album);
    }

    #[test]
    fn releases_come_latest_first_and_once() {
        let made = |name: &str, year, month| {
            let mut album = metadata::Album::new();
            album.set_name(name.into());
            let date = album.date.mut_or_insert_default();
            date.set_year(year);
            date.set_month(month);
            release("spotify:album:1", &album)
        };
        let found = latest_first(vec![
            made("Old", 1999, 5),
            made("New", 2020, 9),
            made("", 2021, 1),
            made("Newer", 2020, 10),
        ]);
        let names: Vec<_> = found.iter().map(|one| (&*one.name, &*one.detail)).collect();
        assert_eq!(names, [("Newer", "2020"), ("New", "2020"), ("Old", "1999")]);

        let mut group = AlbumGroup::new();
        for id in [1, 2] {
            let mut version = metadata::Album::new();
            version.set_gid(vec![id; 16]);
            group.album.push(version);
        }
        let current = uri_of("album", &[1; 16]).unwrap();
        assert_eq!(newest_versions(&[group]), [&*current]);
    }

    #[test]
    fn a_grid_takes_four_different_covers() {
        let grid_of = |ids: &[&str]| -> Vec<String> {
            let covers = ids.iter().map(|&id| (id.into(), id.into()));
            let grid = grid(covers);
            grid.into_iter()
                .map(|(cover, _)| cover.to_string())
                .collect()
        };
        let many = ["a", "a", "b", "c", "a", "d", "e"];
        assert_eq!(grid_of(&many), ["a", "b", "c", "d"]);
        assert_eq!(grid_of(&["a", "b", "a", "c"]), ["a"]);
        assert!(grid_of(&[]).is_empty());
    }

    #[test]
    fn an_artists_songs_are_the_popular_ones_nearby() {
        let mut artist = metadata::Artist::new();
        for (country, id) in [("SE", 1), ("US", 2)] {
            let mut track = metadata::Track::new();
            track.set_gid(vec![id; 16]);
            let mut top = metadata::TopTracks::new();
            top.set_country(country.into());
            top.track.push(track);
            artist.top_track.push(top);
        }
        let nearby = songs_of_artist(&artist, "US");
        let first = songs_of_artist(&artist, "SE");
        assert!(nearby.len() == 1 && is(&nearby[0], "track"));
        assert_ne!(nearby, first);
        assert_eq!(songs_of_artist(&artist, "FR"), first);
    }
}
