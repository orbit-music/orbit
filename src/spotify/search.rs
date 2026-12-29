//! Searching all of Spotify.

use std::sync::Arc;

use serde_json::{Value, json};

use super::{
    Collection, Credit, Error, Kind, Library, Song,
    library::{CARD_COVER, FULL_COVER, ROW_COVER, is},
    runtime,
};

/// How many results to get of each kind.
const LIMIT: usize = 30;

/// The names and hashes of the web player's queries, and where their results are.
///
/// Spotify changes a hash when it changes the query, and refuses the old one from then on. The log
/// then says "412", and the new hash can be found in the requests the web player makes.
const SONGS: Query = Query {
    name: "searchTracks",
    hash: "b02683192a98dde7966b5e6655a79eeb62713eab703eda9902c932818dd52751",
    results: "tracksV2",
};
const ARTISTS: Query = Query {
    name: "searchArtists",
    hash: "7bf95d754fdbe32c8b161fbbe54d1ae50974900df4dce4c8f1afcbcad153224d",
    results: "artists",
};
const ALBUMS: Query = Query {
    name: "searchAlbums",
    hash: "202cb3305e31e5a0767ba7925f28bd728cf8f8b0217e6da43909056071cd70e9",
    results: "albumsV2",
};
const PLAYLISTS: Query = Query {
    name: "searchPlaylists",
    hash: "d520014e748f9ea44f7707d8df1819867ac1205e8b7f3e28f22fe5fc858921b1",
    results: "playlists",
};

struct Query {
    name: &'static str,
    hash: &'static str,
    results: &'static str,
}

/// What a search found, the best matches first.
#[derive(Default)]
pub struct Found {
    /// The URIs of `songs`, in the same order.
    pub song_uris: Arc<[String]>,
    pub songs: Vec<Song>,
    pub artists: Vec<Collection>,
    pub albums: Vec<Collection>,
    pub playlists: Vec<Collection>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.songs.is_empty()
            && self.artists.is_empty()
            && self.albums.is_empty()
            && self.playlists.is_empty()
    }
}

impl Library {
    /// Fails only if every kind of result does.
    pub async fn search(self, text: String) -> Result<Found, Error> {
        runtime::spawn(async move {
            let (songs, artists, albums, playlists) = tokio::join!(
                self.find(SONGS, &text, song),
                self.find(ARTISTS, &text, artist),
                self.find(ALBUMS, &text, album),
                self.find(PLAYLISTS, &text, playlist),
            );
            if let (Err(error), true, true, true) = (
                &songs,
                artists.is_err(),
                albums.is_err(),
                playlists.is_err(),
            ) {
                return Err(Error::Unavailable(error.to_string()));
            }
            let (song_uris, songs): (Vec<_>, Vec<_>) =
                songs.unwrap_or_default().into_iter().unzip();
            Ok(Found {
                song_uris: song_uris.into(),
                songs,
                artists: artists.unwrap_or_default(),
                albums: albums.unwrap_or_default(),
                playlists: playlists.unwrap_or_default(),
            })
        })
        .await
    }

    /// Reads the results with `read`, which leaves out what cannot be shown.
    async fn find<T>(
        &self,
        query: Query,
        text: &str,
        read: fn(&Value) -> Option<T>,
    ) -> Result<Vec<T>, Error> {
        let variables = json!({
            "searchTerm": text,
            "offset": 0,
            "limit": LIMIT,
            "numberOfTopResults": 20,
            "includeAudiobooks": true,
            "includePreReleases": false,
            "includeAuthors": true,
            "includeEpisodeContentRatingsV2": true,
        });
        let client = self.0.spclient();
        let answer = client.run_query(query.name, query.hash, variables).await;
        let found = answer
            .map_err(Error::from)
            .and_then(|answer| results(&answer, query.results));
        match found {
            Ok(found) => Ok(found.iter().filter_map(read).collect()),
            Err(error) => {
                log::error!("{} failed: {error}", query.name);
                Err(error)
            }
        }
    }
}

/// The results of one kind, without what is wrapped around each.
fn results(answer: &[u8], kind: &str) -> Result<Vec<Value>, Error> {
    let unexpected = |reason: String| Error::Unavailable(format!("unexpected answer: {reason}"));
    let mut answer: Value =
        serde_json::from_slice(answer).map_err(|error| unexpected(error.to_string()))?;
    let Some(Value::Array(items)) = answer
        .pointer_mut(&format!("/data/searchV2/{kind}/items"))
        .map(Value::take)
    else {
        return Err(unexpected(answer["errors"].to_string()));
    };
    let unwrap = |mut item: Value| {
        // Songs are wrapped twice.
        let inner = if item["item"].is_object() {
            &mut item["item"]
        } else {
            &mut item
        };
        inner["data"].take()
    };
    Ok(items.into_iter().map(unwrap).collect())
}

fn song(track: &Value) -> Option<(String, Song)> {
    if track["playability"]["playable"] == false {
        return None;
    }
    let album = &track["albumOfTrack"];
    let song = Song {
        title: text(&track["name"])?,
        artists: credits(track),
        album: Credit {
            name: text(&album["name"]).unwrap_or_default(),
            uri: uri(album, "album").map(Arc::from),
        },
        duration: track["duration"]["totalMilliseconds"].as_f64()? as f32 / 1000.,
        thumbnail: image(&album["coverArt"], ROW_COVER),
        cover: image(&album["coverArt"], FULL_COVER),
    };
    Some((uri(track, "track")?.to_owned(), song))
}

fn artist(artist: &Value) -> Option<Collection> {
    let name = &artist["profile"]["name"];
    let picture = &artist["visuals"]["avatarImage"];
    collection(
        Kind::Artist,
        uri(artist, "artist")?,
        name,
        Vec::new(),
        "".into(),
        picture,
    )
}

fn album(album: &Value) -> Option<Collection> {
    let uri = uri(album, "album")?;
    collection(
        Kind::Album,
        uri,
        &album["name"],
        credits(album),
        names(album),
        &album["coverArt"],
    )
}

fn playlist(playlist: &Value) -> Option<Collection> {
    let owner = text(&playlist["ownerV2"]["data"]["name"]).unwrap_or_default();
    let picture = &playlist["images"]["items"][0];
    let uri = uri(playlist, "playlist")?;
    collection(
        Kind::Playlist,
        uri,
        &playlist["name"],
        Vec::new(),
        owner,
        picture,
    )
}

fn collection(
    kind: Kind,
    uri: &str,
    name: &Value,
    artists: Vec<Credit>,
    detail: Arc<str>,
    picture: &Value,
) -> Option<Collection> {
    Some(Collection {
        kind,
        uri: uri.into(),
        name: text(name)?,
        detail,
        artists,
        cover: image(picture, CARD_COVER).into_iter().collect(),
        thumbnail: image(picture, ROW_COVER).into_iter().collect(),
        rights: Default::default(),
    })
}

/// Its URI, if it is what was searched for.
fn uri<'a>(result: &'a Value, kind: &str) -> Option<&'a str> {
    result["uri"].as_str().filter(|uri| is(uri, kind))
}

fn text(value: &Value) -> Option<Arc<str>> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(Arc::from)
}

fn names(result: &Value) -> Arc<str> {
    let credits = credits(result);
    let names: Vec<_> = credits.iter().map(|artist| &*artist.name).collect();
    names.join(", ").into()
}

fn credits(result: &Value) -> Vec<Credit> {
    let artists = result["artists"]["items"].as_array();
    let artists = artists.into_iter().flatten();
    artists
        .filter_map(|artist| {
            Some(Credit {
                name: text(&artist["profile"]["name"])?,
                uri: uri(artist, "artist").map(Arc::from),
            })
        })
        .collect()
}

/// The smallest version at least `width` wide, or else the largest. Playlists do not say how wide
/// theirs is.
fn image(picture: &Value, width: i32) -> Option<Arc<str>> {
    let versions = || {
        let sources = picture["sources"].as_array().into_iter().flatten();
        sources.filter_map(|source| {
            let url = source["url"].as_str()?;
            let width = source["width"].as_i64().unwrap_or_default();
            url.starts_with("https://").then_some((width, url))
        })
    };
    versions()
        .filter(|(actual, _)| *actual >= i64::from(width))
        .min_by_key(|(width, _)| *width)
        .or_else(|| versions().max_by_key(|(width, _)| *width))
        .map(|(_, url)| url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_are_read_and_others_left_out() {
        let track = json!({
            "uri": "spotify:track:1",
            "name": "Title",
            "duration": { "totalMilliseconds": 61500 },
            "artists": { "items": [
                { "uri": "spotify:artist:1", "profile": { "name": "One" } },
                { "profile": { "name": "Two" } },
            ] },
            "albumOfTrack": { "uri": "spotify:album:1", "name": "Album", "coverArt": { "sources": [
                { "url": "https://large", "width": 640 },
                { "url": "https://small", "width": 64 },
            ] } },
        });
        let mut gone = track.clone();
        gone["playability"] = json!({ "playable": false });
        let items: Vec<_> = [track, gone, json!({ "__typename": "NotFound" })]
            .into_iter()
            .map(|track| json!({ "item": { "data": track } }))
            .collect();
        let answer = json!({ "data": { "searchV2": { "tracksV2": { "items": items } } } });

        let found = results(answer.to_string().as_bytes(), "tracksV2").unwrap();
        let songs: Vec<_> = found.iter().filter_map(song).collect();
        assert_eq!(songs.len(), 1);
        let (uri, song) = &songs[0];
        assert_eq!(uri, "spotify:track:1");
        assert_eq!(
            (song.artist_names(), song.duration),
            ("One, Two".into(), 61.5)
        );
        assert_eq!(song.artists[0].uri.as_deref(), Some("spotify:artist:1"));
        assert_eq!(song.artists[1].uri, None);
        assert_eq!(song.album.uri.as_deref(), Some("spotify:album:1"));
        assert_eq!(song.thumbnail.as_deref(), Some("https://small"));
    }

    #[test]
    fn a_playlist_shows_its_owner_and_only_picture() {
        let found = playlist(&json!({
            "uri": "spotify:playlist:1",
            "name": "Mix",
            "ownerV2": { "data": { "name": "Owner" } },
            "images": { "items": [{ "sources": [{ "url": "https://one", "width": null }] }] },
        }))
        .unwrap();
        assert_eq!((&*found.name, &*found.detail), ("Mix", "Owner"));
        assert_eq!(&*found.cover[0], "https://one");
    }

    #[test]
    fn a_refused_query_is_an_error() {
        let answer = br#"{ "data": null, "errors": [{ "message": "no" }] }"#;
        assert!(results(answer, "artists").is_err());
    }
}
