//! Downloading cover art.

use std::{sync::LazyLock, time::Duration};

use librespot_core::{error::ErrorKind, http_client::HttpClient};

use super::{Error, runtime};

/// Separate from the session's client, whose limit on requests is shared with the music itself.
/// Scrolling past many covers must not make a song wait.
static CLIENT: LazyLock<HttpClient> = LazyLock::new(|| HttpClient::new(None));

/// How long to wait, and how often, when too many covers were asked for at once.
const PAUSE: Duration = Duration::from_secs(2);
const ATTEMPTS: usize = 10;

pub async fn fetch(url: String) -> Result<Vec<u8>, Error> {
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
