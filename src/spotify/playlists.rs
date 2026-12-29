//! Changing the person's playlists.
//!
//! These are the requests that Spotify's web player sends. They are not part of its public API.

use std::{
    collections::HashSet,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use librespot_core::SpotifyId;
use librespot_protocol::playlist4_external::{
    Add, ChangeInfo, CreateListReply, Delta, Item, ListAttributeKind, ListAttributes,
    ListAttributesPartialState, ListChanges, Op, RegisterPlaylistImageRequest,
    RegisterPlaylistImageResponse, Rem, SelectedListContent, SourceInfo, UpdateListAttributes,
    op::Kind as Change, source_info::Client,
};
use protobuf::{EnumOrUnknown, MessageField};
use reqwest::Method;
use serde::Deserialize;
use tokio::sync::Mutex;

use super::{
    Error, images,
    library::{Collection, Kind, Library, Rights, image_url, is, parse, song_count},
    runtime,
};

/// One change at a time, since each builds on the last.
static CHANGING: Mutex<()> = Mutex::const_new(());

/// What became of a playlist.
pub struct Changed {
    /// All its songs now.
    pub songs: Vec<String>,
    /// How many of them are new.
    pub added: usize,
}

impl Library {
    /// Makes a playlist with these songs in it and puts it in the library.
    pub async fn create_playlist(
        self,
        name: String,
        songs: Vec<String>,
    ) -> Result<Collection, Error> {
        runtime::spawn(async move {
            let _changing = CHANGING.lock().await;
            let mut ops = vec![rename(&name)];
            if !songs.is_empty() {
                ops.push(add(&songs, End::Last));
            }
            let client = self.0.spclient();
            let made = client
                .request_with_protobuf(&Method::POST, "/playlist/v2/playlist", None, &delta(ops))
                .await?;
            let made: CreateListReply = parse(&made)?;
            let uri = made.uri().to_owned();
            if !is(&uri, "playlist") {
                return Err(Error::Unavailable("Spotify made no playlist".into()));
            }
            self.change_library(add(std::slice::from_ref(&uri), End::First))
                .await?;
            Ok(Collection {
                kind: Kind::Playlist,
                uri: uri.into(),
                name: name.into(),
                detail: song_count(songs.len()),
                artists: Vec::new(),
                cover: Vec::new(),
                thumbnail: Vec::new(),
                rights: Rights {
                    songs: true,
                    details: true,
                },
            })
        })
        .await
    }

    /// Adds the songs that are not in the playlist yet.
    pub async fn add_to_playlist(
        self,
        playlist: Arc<str>,
        songs: Vec<String>,
    ) -> Result<Changed, Error> {
        runtime::spawn(async move {
            let _changing = CHANGING.lock().await;
            let contents = self.contents(&playlist).await?;
            let mut known: HashSet<_> = contents.uris().collect();
            let new: Vec<_> = songs
                .iter()
                .filter(|uri| known.insert(uri))
                .cloned()
                .collect();
            if !new.is_empty() {
                let changes = changes(None, add(&new, End::Last));
                self.change_playlist(&playlist, &changes).await?;
            }
            let mut songs = contents.songs();
            let added = new.len();
            songs.extend(new);
            Ok(Changed { songs, added })
        })
        .await
    }

    /// Removes a song that can be in the playlist more than once: the one after `before` others of
    /// the same. Returns the songs that are left.
    pub async fn remove_from_playlist(
        self,
        playlist: Arc<str>,
        song: String,
        before: usize,
    ) -> Result<Vec<String>, Error> {
        runtime::spawn(async move {
            let _changing = CHANGING.lock().await;
            let mut contents = self.contents(&playlist).await?;
            let found = contents.place_of(&song, before);
            if let Some(ix) = found {
                // The place is only right in this version of the playlist.
                let changes = changes(contents.0.revision.clone(), remove(ix, 1));
                self.change_playlist(&playlist, &changes).await?;
                contents.0.contents.mut_or_insert_default().items.remove(ix);
            }
            // Otherwise it was removed elsewhere already.
            Ok(contents.songs())
        })
        .await
    }

    /// Takes the last of each of these songs out. Returns the songs that are left.
    pub async fn take_from_playlist(
        self,
        playlist: Arc<str>,
        songs: Vec<String>,
    ) -> Result<Vec<String>, Error> {
        runtime::spawn(async move {
            let _changing = CHANGING.lock().await;
            let mut contents = self.contents(&playlist).await?;
            let places = contents.last_places(&songs);
            if !places.is_empty() {
                let removed = runs(&places)
                    .into_iter()
                    .map(|(ix, count)| remove(ix, count));
                let changes = changes_to(contents.0.revision.clone(), removed.collect());
                self.change_playlist(&playlist, &changes).await?;
                let items = &mut contents.0.contents.mut_or_insert_default().items;
                for ix in places {
                    items.remove(ix);
                }
            }
            Ok(contents.songs())
        })
        .await
    }

    /// Puts a song behind the one that comes after this many of the same, or at the beginning.
    /// Returns all the songs.
    pub async fn put_in_playlist(
        self,
        playlist: Arc<str>,
        song: String,
        behind: Option<(String, usize)>,
    ) -> Result<Vec<String>, Error> {
        runtime::spawn(async move {
            let _changing = CHANGING.lock().await;
            let mut contents = self.contents(&playlist).await?;
            let ix = match behind {
                Some((other, before)) => contents
                    .place_of(&other, before)
                    .map_or(contents.0.contents.items.len(), |ix| ix + 1),
                None => 0,
            };
            let song = [song];
            let changes = changes(contents.0.revision.clone(), add(&song, End::At(ix)));
            self.change_playlist(&playlist, &changes).await?;
            let put = items(&song, None);
            let list = &mut contents.0.contents.mut_or_insert_default().items;
            list.splice(ix..ix, put);
            Ok(contents.songs())
        })
        .await
    }

    pub async fn rename_playlist(self, playlist: Arc<str>, name: String) -> Result<(), Error> {
        runtime::spawn(async move {
            let _changing = CHANGING.lock().await;
            self.change_playlist(&playlist, &changes(None, rename(&name)))
                .await
        })
        .await
    }

    /// Gives a playlist a cover, which has to be a JPEG. Returns where to download it.
    pub async fn set_playlist_cover(
        self,
        playlist: Arc<str>,
        image: Vec<u8>,
    ) -> Result<Arc<str>, Error> {
        runtime::spawn(async move {
            let _changing = CHANGING.lock().await;
            let mut upload = RegisterPlaylistImageRequest::new();
            upload.set_upload_token(self.upload(image.clone()).await?);
            let endpoint = format!("/playlist/v2/playlist/{}/register-image", id_of(&playlist));
            let client = self.0.spclient();
            let registered = client
                .request_with_protobuf(&Method::POST, &endpoint, None, &upload)
                .await?;
            let mut registered: RegisterPlaylistImageResponse = parse(&registered)?;
            let picture = registered.take_picture();
            let url = image_url(&picture)
                .ok_or_else(|| Error::Unavailable("Spotify did not take the image".into()))?;
            let values = ListAttributes {
                picture: Some(picture),
                ..Default::default()
            };
            self.change_playlist(&playlist, &changes(None, update(values, None)))
                .await?;
            images::remember(&url, image);
            Ok(url)
        })
        .await
    }

    pub async fn remove_playlist_cover(self, playlist: Arc<str>) -> Result<(), Error> {
        runtime::spawn(async move {
            let _changing = CHANGING.lock().await;
            let removed = Some(ListAttributeKind::LIST_PICTURE);
            let remove = update(ListAttributes::new(), removed);
            self.change_playlist(&playlist, &changes(None, remove))
                .await
        })
        .await
    }

    /// Uploads an image and returns what to call it when putting it to use.
    async fn upload(&self, image: Vec<u8>) -> Result<String, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Uploaded {
            upload_token: String,
        }

        let login = self.0.login5().auth_token().await?;
        let client = self.0.spclient().client_token().await?;
        let request = http::Request::post("https://image-upload.spotify.com/v4/playlist")
            .header("content-type", "image/jpeg")
            .header("accept", "application/json")
            .header("content-length", image.len())
            .header(
                "authorization",
                format!("{} {}", login.token_type, login.access_token),
            )
            .header("client-token", client)
            .body(image.into())
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        let answer = self.0.http_client().request_body(request).await?;
        let uploaded: Uploaded = serde_json::from_slice(&answer)
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        Ok(uploaded.upload_token)
    }

    /// Puts a playlist in the library or takes it out. For the person's own, that deletes it.
    pub async fn set_playlist_saved(self, playlist: Arc<str>, saved: bool) -> Result<(), Error> {
        runtime::spawn(async move {
            let _changing = CHANGING.lock().await;
            let uris = [playlist.to_string()];
            let change = if saved {
                add(&uris, End::First)
            } else {
                Op {
                    kind: Some(EnumOrUnknown::new(Change::REM)),
                    rem: MessageField::some(Rem {
                        items: items(&uris, None),
                        items_as_key: Some(true),
                        ..Default::default()
                    }),
                    ..Default::default()
                }
            };
            self.change_library(change).await
        })
        .await
    }

    async fn contents(&self, playlist: &str) -> Result<Contents, Error> {
        let id = SpotifyId::from_base62(id_of(playlist))?;
        let contents: SelectedListContent = parse(&self.0.spclient().get_playlist(&id).await?)?;
        Ok(Contents(contents))
    }

    async fn change_playlist(&self, playlist: &str, changes: &ListChanges) -> Result<(), Error> {
        let endpoint = format!("/playlist/v2/playlist/{}/changes", id_of(playlist));
        self.send(&endpoint, changes).await
    }

    /// Changes which playlists are in the library.
    async fn change_library(&self, change: Op) -> Result<(), Error> {
        let user = self.0.username();
        let endpoint = format!("/playlist/v2/user/{user}/rootlist/changes");
        self.send(&endpoint, &changes(None, change)).await
    }

    async fn send(&self, endpoint: &str, changes: &ListChanges) -> Result<(), Error> {
        self.0
            .spclient()
            .request_with_protobuf(&Method::POST, endpoint, None, changes)
            .await?;
        Ok(())
    }
}

/// Everything in a playlist, which may include episodes and files from a computer.
struct Contents(SelectedListContent);

impl Contents {
    fn uris(&self) -> impl Iterator<Item = &String> {
        self.0
            .contents
            .items
            .iter()
            .filter_map(|item| item.uri.as_ref())
    }

    fn songs(&self) -> Vec<String> {
        self.uris()
            .filter(|uri| is(uri, "track"))
            .cloned()
            .collect()
    }

    fn place_of(&self, song: &str, before: usize) -> Option<usize> {
        let items = self.0.contents.items.iter().enumerate();
        let mut same = items.filter(|(_, item)| item.uri() == song);
        same.nth(before).map(|(ix, _)| ix)
    }

    /// Where these songs are, the last place first.
    fn last_places(&self, songs: &[String]) -> Vec<usize> {
        let mut wanted: HashSet<_> = songs.iter().map(String::as_str).collect();
        let items = self.0.contents.items.iter().enumerate().rev();
        items
            .filter(|(_, item)| wanted.remove(item.uri()))
            .map(|(ix, _)| ix)
            .collect()
    }
}

enum End {
    First,
    Last,
    At(usize),
}

fn id_of(playlist: &str) -> &str {
    playlist.rsplit(':').next().unwrap_or_default()
}

fn add(uris: &[String], end: End) -> Op {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.unwrap_or_default().as_millis() as i64;
    let mut add = Add {
        items: items(uris, Some(now)),
        ..Default::default()
    };
    match end {
        End::First => add.set_add_first(true),
        End::Last => add.set_add_last(true),
        End::At(ix) => add.set_from_index(ix as i32),
    }
    Op {
        kind: Some(EnumOrUnknown::new(Change::ADD)),
        add: MessageField::some(add),
        ..Default::default()
    }
}

fn remove(ix: usize, count: usize) -> Op {
    Op {
        kind: Some(EnumOrUnknown::new(Change::REM)),
        rem: MessageField::some(Rem {
            from_index: Some(ix as i32),
            length: Some(count as i32),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Puts places next to each other together: where each run begins and how long it is. The last
/// comes first here too, so that removing it does not move the others.
fn runs(places: &[usize]) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &ix in places {
        match runs.last_mut() {
            Some((start, count)) if ix + 1 == *start => {
                *start = ix;
                *count += 1;
            }
            _ => runs.push((ix, 1)),
        }
    }
    runs
}

/// `added` is in milliseconds since 1970.
fn items(uris: &[String], added: Option<i64>) -> Vec<Item> {
    let items = uris.iter().map(|uri| {
        let mut item = Item::new();
        item.set_uri(uri.clone());
        if let Some(added) = added {
            item.attributes.mut_or_insert_default().set_timestamp(added);
        }
        item
    });
    items.collect()
}

fn rename(name: &str) -> Op {
    let values = ListAttributes {
        name: Some(name.to_owned()),
        ..Default::default()
    };
    update(values, None)
}

/// Changes what is known about a playlist, and removes one thing if need be.
fn update(values: ListAttributes, removed: Option<ListAttributeKind>) -> Op {
    Op {
        kind: Some(EnumOrUnknown::new(Change::UPDATE_LIST_ATTRIBUTES)),
        update_list_attributes: MessageField::some(UpdateListAttributes {
            new_attributes: MessageField::some(ListAttributesPartialState {
                values: MessageField::some(values),
                no_value: removed.into_iter().map(EnumOrUnknown::new).collect(),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn delta(ops: Vec<Op>) -> Delta {
    let source = SourceInfo {
        client: Some(EnumOrUnknown::new(Client::WEBPLAYER)),
        ..Default::default()
    };
    Delta {
        ops,
        info: MessageField::some(ChangeInfo {
            source: MessageField::some(source),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// `revision` is the version that a place in the list refers to.
fn changes(revision: Option<Vec<u8>>, op: Op) -> ListChanges {
    changes_to(revision, vec![op])
}

/// The same for several changes, one after the other.
fn changes_to(revision: Option<Vec<u8>>, ops: Vec<Op>) -> ListChanges {
    ListChanges {
        base_revision: revision,
        deltas: vec![delta(ops)],
        want_resulting_revisions: Some(false),
        want_sync_result: Some(false),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use protobuf::Message;

    use super::*;

    fn owned(uris: &[&str]) -> Vec<String> {
        uris.iter().map(|&uri| uri.to_owned()).collect()
    }

    #[test]
    fn places_count_everything_in_the_playlist() {
        let mut contents = SelectedListContent::new();
        contents.contents.mut_or_insert_default().items = items(
            &owned(&[
                "spotify:episode:e",
                "spotify:track:a",
                "spotify:track:b",
                "spotify:track:a",
            ]),
            None,
        );
        let contents = Contents(contents);
        assert_eq!(contents.songs().len(), 3);
        assert_eq!(contents.place_of("spotify:track:a", 0), Some(1));
        assert_eq!(contents.place_of("spotify:track:a", 1), Some(3));
        assert_eq!(contents.place_of("spotify:track:a", 2), None);
        let songs = owned(&["spotify:track:a", "spotify:track:b", "spotify:track:x"]);
        assert_eq!(contents.last_places(&songs), [3, 2]);
    }

    #[test]
    fn songs_next_to_each_other_are_removed_together() {
        assert_eq!(runs(&[9, 8, 7, 4, 2, 1]), [(7, 3), (4, 1), (1, 2)]);
        assert_eq!(runs(&[]), []);
    }

    #[test]
    fn changes_are_complete() {
        // Whatever Spotify requires is there, or this would fail.
        let add = add(&owned(&["spotify:track:a"]), End::Last);
        assert!(add.add.add_last() && !add.add.add_first());
        for op in [add, rename("Name"), remove(3, 2)] {
            let bytes = changes(Some(vec![1]), op).write_to_bytes().unwrap();
            let read = ListChanges::parse_from_bytes(&bytes).unwrap();
            assert_eq!(read.base_revision(), [1]);
            assert_eq!(read.deltas[0].info.source.client(), Client::WEBPLAYER);
        }
    }
}
