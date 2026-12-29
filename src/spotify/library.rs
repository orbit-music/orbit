//! What the person has saved: playlists, songs, albums and artists.

use std::{cmp::Reverse, sync::Arc};

use librespot_core::{Session, SpotifyId};
use librespot_protocol::{
    extension_kind::ExtensionKind,
    metadata::{self, Image, ImageGroup, image::Size},
    playlist4_external::{ListAttributes, SelectedListContent},
};
use protobuf::Message;

use super::{Error, runtime};

const PLAYLISTS_PER_PAGE: usize = 120;
const SAVED_PER_PAGE: u32 = 300;
/// How many things to ask about in one request.
const BATCH: usize = 50;
/// Sharp enough for a card in a grid, and for a row in a list.
pub(super) const CARD_COVER: i32 = 300;
pub(super) const ROW_COVER: i32 = 64;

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
    /// Where to download its cover, and a smaller version. Either one picture, four that make a
    /// grid, or none.
    pub cover: Vec<Arc<str>>,
    pub thumbnail: Vec<Arc<str>>,
}

/// The same collection stays the same when it is renamed or gets another cover.
impl PartialEq for Collection {
    fn eq(&self, other: &Self) -> bool {
        self.uri == other.uri
    }
}

#[derive(Clone, Debug)]
pub struct Song {
    pub title: Arc<str>,
    pub artist: Arc<str>,
    pub album: Arc<str>,
    /// Length in seconds.
    pub duration: f32,
    pub thumbnail: Option<Arc<str>>,
}

/// Songs and albums, which Spotify keeps in one list. The latest come first.
pub struct Saved {
    pub songs: Vec<String>,
    pub albums: Vec<Collection>,
}

impl Library {
    pub(super) fn new(session: Session) -> Self {
        Self(session)
    }

    /// The liked songs as a collection. How many there are may not be known yet.
    pub fn liked_songs(&self, count: Option<usize>) -> Collection {
        Collection {
            kind: Kind::LikedSongs,
            uri: format!("spotify:user:{}:collection", self.0.username()).into(),
            name: "Liked Songs".into(),
            detail: count.map(song_count).unwrap_or_default(),
            cover: Vec::new(),
            thumbnail: Vec::new(),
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
                playlists.extend(playlists_in(&page));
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
    pub async fn with_cover(self, playlist: Collection) -> Result<Collection, Error> {
        let mut songs = self.clone().songs_in(playlist.clone()).await?;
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
                    let id = uri.rsplit(':').next().unwrap_or_default();
                    let id = SpotifyId::from_base62(id)?;
                    let playlist = self.0.spclient().get_playlist(&id).await?;
                    let playlist: SelectedListContent = parse(&playlist)?;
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
    async fn describe<M: Message, T>(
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

fn parse<M: Message>(bytes: &[u8]) -> Result<M, Error> {
    M::parse_from_bytes(bytes).map_err(|error| Error::Unavailable(error.to_string()))
}

/// Whether this is, say, `spotify:track:…` for the kind `track`.
pub(super) fn is(uri: &str, kind: &str) -> bool {
    uri.split(':').nth(1) == Some(kind)
}

/// The list also has the beginnings and ends of folders in it, which are left out.
fn playlists_in(page: &SelectedListContent) -> Vec<Collection> {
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
                thumbnail: small.or_else(|| cover.clone()).into_iter().collect(),
                cover: cover.into_iter().collect(),
            }
        })
        .collect()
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
        cover: cover(CARD_COVER).into_iter().collect(),
        thumbnail: cover(ROW_COVER).into_iter().collect(),
    }
}

fn artist(uri: &str, artist: &metadata::Artist) -> Collection {
    let portrait = |width| cover(&artist.portrait_group, &artist.portrait, width);
    Collection {
        kind: Kind::Artist,
        uri: uri.into(),
        name: artist.name().into(),
        detail: "".into(),
        cover: portrait(CARD_COVER).into_iter().collect(),
        thumbnail: portrait(ROW_COVER).into_iter().collect(),
    }
}

fn song(_: &str, track: &metadata::Track) -> Song {
    let album = &track.album;
    Song {
        title: track.name().into(),
        artist: names(&track.artist),
        album: album.name().into(),
        duration: track.duration() as f32 / 1000.,
        thumbnail: cover(&album.cover_group, &album.cover, ROW_COVER),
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
        .filter_map(|track| SpotifyId::from_raw(track.gid()).ok())
        .map(|id| format!("spotify:track:{}", id.to_base62()))
        .collect()
}

fn names(artists: &[metadata::Artist]) -> Arc<str> {
    let names: Vec<_> = artists.iter().map(|artist| artist.name()).collect();
    names.join(", ").into()
}

fn song_count(count: usize) -> Arc<str> {
    match count {
        1 => "1 song".into(),
        count => format!("{count} songs").into(),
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

fn image_url(id: &[u8]) -> Option<Arc<str>> {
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
        let playlists = playlists_in(&page);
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
