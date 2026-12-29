//! Downloading cover art.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};

use librespot_core::{error::ErrorKind, http_client::HttpClient};

use super::{Error, runtime};

/// Separate from the session's client, whose limit on requests is shared with the music itself.
/// Scrolling past many covers must not make a song wait.
static CLIENT: LazyLock<HttpClient> = LazyLock::new(|| HttpClient::new(None));

/// Covers that were just uploaded, by address. Spotify may need a moment until it has them.
static UPLOADED: LazyLock<Mutex<HashMap<String, Vec<u8>>>> = LazyLock::new(Mutex::default);

/// How long to wait, and how often, when too many covers were asked for at once.
const PAUSE: Duration = Duration::from_secs(2);
const ATTEMPTS: usize = 10;

/// Answers with this image from now on when `url` is asked for.
pub(super) fn remember(url: &str, image: Vec<u8>) {
    let mut uploaded = UPLOADED.lock().unwrap_or_else(PoisonError::into_inner);
    uploaded.insert(url.to_owned(), image);
}

fn remembered(url: &str) -> Option<Vec<u8>> {
    let uploaded = UPLOADED.lock().unwrap_or_else(PoisonError::into_inner);
    uploaded.get(url).cloned()
}

pub async fn fetch(url: String) -> Result<Vec<u8>, Error> {
    if let Some(image) = remembered(&url) {
        return Ok(image);
    }
    runtime::spawn(async move {
        for _ in 1..ATTEMPTS {
            match CLIENT.get(&url).await {
                Err(error) if error.kind == ErrorKind::ResourceExhausted => {
                    tokio::time::sleep(PAUSE).await;
                }
                result => return Ok(result?.to_vec()),
            }
        }
        Ok(CLIENT.get(&url).await?.to_vec())
    })
    .await
}
