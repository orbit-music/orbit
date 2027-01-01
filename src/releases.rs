//! Programs that were published on GitHub, and downloading them safely.

use std::{fmt, io, sync::LazyLock, time::Duration};

use reqwest::{
    Client, StatusCode,
    header::{RANGE, USER_AGENT},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::time::sleep;

/// How long a server may stay silent.
const PATIENCE: Duration = Duration::from_secs(30);
/// How often in a row a download may break off, and how long to wait before going on.
const MOST_FAILURES: u32 = 6;
const PAUSE: Duration = Duration::from_secs(2);

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    let client = Client::builder()
        .connect_timeout(PATIENCE)
        .read_timeout(PATIENCE);
    client.build().unwrap_or_default()
});

/// How far getting a program is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Progress {
    #[default]
    Beginning,
    /// In bytes.
    Downloading { done: u64, total: u64 },
    /// Unpacking and trying it out.
    Preparing,
}

impl Progress {
    /// How much of the download is done, from 0 to 1.
    pub fn share(self) -> f32 {
        match self {
            Progress::Beginning => 0.,
            Progress::Downloading { done, total } => (done as f32 / total.max(1) as f32).min(1.),
            Progress::Preparing => 1.,
        }
    }
}

#[derive(Debug)]
pub enum Problem {
    /// The files could not be downloaded.
    Download(String),
    /// They could not be used.
    Other(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Download(reason) | Problem::Other(reason) => write!(f, "{reason}"),
        }
    }
}

impl From<reqwest::Error> for Problem {
    fn from(error: reqwest::Error) -> Self {
        Problem::Download(error.to_string())
    }
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Problem::Other(error.to_string())
    }
}

/// A version of a program.
#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    pub tag_name: String,
    assets: Vec<Asset>,
}

/// One of its files.
#[derive(Clone, Debug, Deserialize)]
pub struct Asset {
    name: String,
    /// In bytes.
    pub size: u64,
    /// Such as `sha256:0123…`.
    digest: Option<String>,
    browser_download_url: String,
}

impl Release {
    /// Without the `v` in front.
    pub fn version(&self) -> &str {
        self.tag_name.trim_start_matches('v')
    }

    pub fn asset(&self, name: &str) -> Result<&Asset, Problem> {
        let asset = self.assets.iter().find(|asset| asset.name == name);
        asset.ok_or_else(|| Problem::Other(format!("{} has no {name}", self.tag_name)))
    }
}

/// The latest version that was published in this repository on GitHub, if there is any.
pub async fn latest(repository: &str) -> Result<Option<Release>, Problem> {
    let address = format!("https://api.github.com/repos/{repository}/releases/latest");
    // GitHub turns away requests that do not say what they are from.
    let request = CLIENT.get(address).header(USER_AGENT, crate::NAME);
    let response = request.send().await?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let bytes = response.error_for_status()?.bytes().await?;
    let release: Release =
        serde_json::from_slice(&bytes).map_err(|error| Problem::Other(error.to_string()))?;
    // It becomes the name of a folder.
    let is_plain = |tag: &str| tag.starts_with(|c: char| c.is_ascii_alphanumeric());
    if !is_plain(&release.tag_name) || release.tag_name.contains(['/', '\\', ':']) {
        return Err(Problem::Other(format!("odd version {}", release.tag_name)));
    }
    Ok(Some(release))
}

/// Tells `got` how many bytes there are so far. A connection that breaks off is picked up again.
pub async fn download(asset: &Asset, mut got: impl FnMut(u64)) -> Result<Vec<u8>, Problem> {
    let mut bytes = Vec::new();
    let mut failures = 0;
    loop {
        let before = bytes.len();
        let Err(error) = go_on(&asset.browser_download_url, &mut bytes, &mut got).await else {
            break;
        };
        // One that never got anywhere will not work a moment later either.
        failures = if bytes.len() > before {
            1
        } else {
            failures + 1
        };
        if bytes.is_empty() || failures > MOST_FAILURES {
            return Err(error.into());
        }
        sleep(PAUSE).await;
    }
    if is_genuine(&bytes, asset.digest.as_deref()) {
        Ok(bytes)
    } else {
        Err(Problem::Download(format!(
            "{} is not what was published",
            asset.name
        )))
    }
}

/// Downloads what is missing after these bytes.
async fn go_on(
    address: &str,
    bytes: &mut Vec<u8>,
    got: &mut impl FnMut(u64),
) -> Result<(), reqwest::Error> {
    let mut request = CLIENT.get(address).header(USER_AGENT, crate::NAME);
    if !bytes.is_empty() {
        request = request.header(RANGE, format!("bytes={}-", bytes.len()));
    }
    let mut response = request.send().await?.error_for_status()?;
    if response.status() != StatusCode::PARTIAL_CONTENT {
        bytes.clear();
    }
    while let Some(chunk) = response.chunk().await? {
        bytes.extend_from_slice(&chunk);
        got(bytes.len() as u64);
    }
    Ok(())
}

/// Whether these are the bytes that were published. Without a checksum there is no telling.
fn is_genuine(bytes: &[u8], digest: Option<&str>) -> bool {
    let published = digest.and_then(|digest| digest.strip_prefix("sha256:"));
    published.is_some_and(|published| {
        let actual = format!("{:x}", Sha256::digest(bytes));
        actual.eq_ignore_ascii_case(published)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_published_is_genuine() {
        let digest = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(is_genuine(b"abc", Some(digest)));
        assert!(!is_genuine(b"abd", Some(digest)));
        assert!(!is_genuine(b"abc", Some("md5:900150983cd24fb0")));
        assert!(!is_genuine(b"abc", None));
    }

    #[test]
    fn a_download_that_breaks_off_goes_on_where_it_was() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", server.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let answers = [
                "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabc",
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\n\r\ndef",
            ];
            answers.map(|answer| {
                let (mut stream, _) = server.accept().unwrap();
                let mut request = [0; 2048];
                let length = stream.read(&mut request).unwrap();
                stream.write_all(answer.as_bytes()).unwrap();
                String::from_utf8_lossy(&request[..length]).to_lowercase()
            })
        });
        let asset = Asset {
            name: "letters".into(),
            size: 6,
            digest: Some(format!("sha256:{:x}", Sha256::digest(b"abcdef"))),
            browser_download_url: address,
        };
        let mut last = 0;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let bytes = runtime.block_on(download(&asset, |bytes| last = bytes));
        assert_eq!(bytes.unwrap(), b"abcdef");
        assert_eq!(last, 6);
        let [first, second] = served.join().unwrap();
        assert!(!first.contains("range:"));
        assert!(second.contains("range: bytes=3-"));
    }

    #[test]
    fn the_share_grows_and_never_overflows() {
        let downloading = |done, total| Progress::Downloading { done, total }.share();
        assert_eq!(Progress::Beginning.share(), 0.);
        assert_eq!(downloading(25, 100), 0.25);
        assert_eq!(downloading(120, 100), 1.);
        assert_eq!(downloading(0, 0), 0.);
    }
}
