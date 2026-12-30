//! Gets yt-dlp, and the small JavaScript engine that it needs for YouTube, from where their makers
//! publish them. They are only for this app and stay in its own folder.

use std::{
    fmt, fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
    process::Stdio,
    sync::LazyLock,
    time::{Duration, SystemTime},
};

use reqwest::{
    Client, StatusCode,
    header::{RANGE, USER_AGENT},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::{
    process::Command,
    sync::{Mutex, watch},
    time::{sleep, timeout},
};
use uuid::Uuid;
use zip::ZipArchive;

use crate::config;

const YT_DLP: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const QUICK_JS: &str = "https://api.github.com/repos/quickjs-ng/quickjs/releases/latest";
/// How long a server may stay silent.
const PATIENCE: Duration = Duration::from_secs(30);
/// How often in a row a download may break off, and how long to wait before going on.
const MOST_FAILURES: u32 = 6;
const PAUSE: Duration = Duration::from_secs(2);
/// Systems check a program for viruses the first time it runs.
const FIRST_RUN_PATIENCE: Duration = Duration::from_secs(120);
/// YouTube changes all the time, and an old yt-dlp stops working.
const CHECK_EVERY: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Its age says when there was last a look for a newer version.
const CHECKED: &str = "checked";
/// What the folder of something unfinished begins with.
const DRAFT: &str = "draft-";

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    let client = Client::builder()
        .connect_timeout(PATIENCE)
        .read_timeout(PATIENCE);
    client.build().unwrap_or_default()
});
/// Only one of these happens at a time.
static WORKING: Mutex<()> = Mutex::const_new(());

/// What to download for a system.
struct Files {
    /// yt-dlp as a folder. The single file unpacks itself each time, which takes seconds.
    archive: &'static str,
    /// The program in that folder.
    program: &'static str,
    engine: &'static str,
    /// What to say before the download, in megabytes.
    megabytes: u64,
}

const FILES: Option<Files> = if cfg!(target_os = "macos") {
    Some(Files {
        archive: "yt-dlp_macos.zip",
        program: "yt-dlp_macos",
        engine: if cfg!(target_arch = "aarch64") {
            "qjs-darwin-arm64"
        } else {
            "qjs-darwin-x86_64"
        },
        megabytes: 57,
    })
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some(Files {
        archive: "yt-dlp_win.zip",
        program: "yt-dlp.exe",
        engine: "qjs-windows-x86_64.exe",
        megabytes: 26,
    })
} else if cfg!(all(windows, target_arch = "aarch64")) {
    Some(Files {
        archive: "yt-dlp_win_arm64.zip",
        program: "yt-dlp_arm64.exe",
        // Windows runs these as well.
        engine: "qjs-windows-x86_64.exe",
        megabytes: 25,
    })
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some(Files {
        archive: "yt-dlp_linux.zip",
        program: "yt-dlp_linux",
        engine: "qjs-linux-x86_64",
        megabytes: 44,
    })
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some(Files {
        archive: "yt-dlp_linux_aarch64.zip",
        program: "yt-dlp_linux_aarch64",
        engine: "qjs-linux-aarch64",
        megabytes: 44,
    })
} else {
    None
};
const ENGINE: &str = if cfg!(windows) { "qjs.exe" } else { "qjs" };

/// How many megabytes it downloads, or nothing if there is no download for this system.
pub fn megabytes() -> Option<u64> {
    FILES.map(|files| files.megabytes)
}

/// How far it is.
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

/// The programs in use.
pub struct Installed {
    pub version: String,
    pub yt_dlp: PathBuf,
    pub engine: PathBuf,
}

pub fn installed() -> Option<Installed> {
    installed_in(&folder().ok()?, FILES?.program)
}

/// The newest version in there. Versions are dates, so they sort.
fn installed_in(folder: &Path, program: &str) -> Option<Installed> {
    versions(folder)
        .into_iter()
        .map(|version| Installed {
            yt_dlp: folder.join(&version).join(program),
            engine: folder.join(&version).join(ENGINE),
            version,
        })
        .filter(|one| one.yt_dlp.is_file() && one.engine.is_file())
        .max_by(|one, other| one.version.cmp(&other.version))
}

fn versions(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !name.starts_with(DRAFT))
        .collect()
}

fn folder() -> io::Result<PathBuf> {
    config::programs_folder()
}

/// Downloads the latest version and tells about the progress. Dropping this cancels it.
pub async fn install(progress: watch::Sender<Progress>) -> Result<(), Problem> {
    let _working = WORKING.lock().await;
    let folder = folder()?;
    tidy(&folder);
    let release = latest(YT_DLP).await?;
    get(&folder, release, &progress).await?;
    fs::write(folder.join(CHECKED), [])?;
    Ok(())
}

/// Replaces what [`install`] got if there is a newer version, which it looks for once a week.
pub async fn keep_up_to_date() {
    let Ok(_working) = WORKING.try_lock() else {
        return;
    };
    let (Some(installed), Ok(folder)) = (installed(), folder()) else {
        return;
    };
    tidy(&folder);
    if !is_due(&folder.join(CHECKED)) {
        return;
    }
    let renewed = async {
        let release = latest(YT_DLP).await?;
        if release.tag_name > installed.version {
            get(&folder, release, &watch::Sender::default()).await?;
        }
        fs::write(folder.join(CHECKED), [])?;
        Ok::<_, Problem>(())
    };
    if let Err(problem) = renewed.await {
        log::warn!("Could not renew yt-dlp: {problem}");
    }
}

/// Deletes everything that [`install`] got.
pub async fn remove() -> Result<(), Problem> {
    let _working = WORKING.lock().await;
    match fs::remove_dir_all(folder()?) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn is_due(checked: &Path) -> bool {
    let changed = fs::metadata(checked).and_then(|data| data.modified());
    let age = changed.map(|time| SystemTime::now().duration_since(time));
    !matches!(age, Ok(Ok(age)) if age < CHECK_EVERY)
}

/// Removes what is left of older versions and canceled downloads. Not right after an update, when
/// the older one may still be getting a song.
fn tidy(folder: &Path) {
    let Some(files) = FILES else { return };
    let newest = installed_in(folder, files.program).map(|installed| installed.version);
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let is_newest = newest.as_deref() == entry.file_name().to_str();
        if entry.path().is_dir() && !is_newest {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// A folder that is gone again unless it is finished.
struct Draft(PathBuf);

impl Drop for Draft {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn get(
    folder: &Path,
    release: Release,
    progress: &watch::Sender<Progress>,
) -> Result<(), Problem> {
    let files = FILES.ok_or_else(|| Problem::Other("nothing for this system".into()))?;
    let engines = latest(QUICK_JS).await?;
    let parts = [release.asset(files.archive)?, engines.asset(files.engine)?];
    let total = parts.iter().map(|asset| asset.size).sum();
    let mut before = 0;
    let mut downloaded = Vec::new();
    for asset in parts {
        let bytes = download(asset, |bytes| {
            let done = before + bytes;
            progress.send_replace(Progress::Downloading { done, total });
        });
        downloaded.push(bytes.await?);
        before += asset.size;
    }
    progress.send_replace(Progress::Preparing);

    let draft = Draft(folder.join(format!("{DRAFT}{}", Uuid::new_v4())));
    let unpacked = tokio::task::spawn_blocking(move || {
        let engine = downloaded.pop().unwrap_or_default();
        let archive = downloaded.pop().unwrap_or_default();
        unpack(archive, &draft.0)?;
        write_program(&draft.0.join(ENGINE), &engine)?;
        Ok::<_, Problem>(draft)
    });
    let draft = unpacked
        .await
        .map_err(|error| Problem::Other(error.to_string()))??;
    // The slow first start happens here instead of at the first song.
    try_out(&draft.0.join(files.program), &["--version"]).await?;
    try_out(&draft.0.join(ENGINE), &["-e", "1"]).await?;

    let place = folder.join(&release.tag_name);
    if place.exists() {
        fs::remove_dir_all(&place)?;
    }
    fs::rename(&draft.0, place)?;
    Ok(())
}

fn unpack(archive: Vec<u8>, folder: &Path) -> Result<(), Problem> {
    fs::create_dir_all(folder)?;
    ZipArchive::new(Cursor::new(archive))
        .and_then(|mut archive| archive.extract(folder))
        .map_err(|error| Problem::Other(error.to_string()))
}

fn write_program(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::write(path, bytes)?;
    #[cfg(unix)]
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    Ok(())
}

async fn try_out(program: &Path, args: &[&str]) -> Result<(), Problem> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(super::NO_WINDOW);
    let ended = timeout(FIRST_RUN_PATIENCE, command.status())
        .await
        .map_err(|_| Problem::Other(format!("{} took too long", program.display())))?;
    match ended? {
        status if status.success() => Ok(()),
        status => Err(Problem::Other(format!("{}: {status}", program.display()))),
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    /// Such as `sha256:0123…`.
    digest: Option<String>,
    browser_download_url: String,
}

impl Release {
    fn asset(&self, name: &str) -> Result<&Asset, Problem> {
        let asset = self.assets.iter().find(|asset| asset.name == name);
        asset.ok_or_else(|| Problem::Other(format!("{} has no {name}", self.tag_name)))
    }
}

async fn latest(address: &str) -> Result<Release, Problem> {
    // GitHub turns away requests that do not say what they are from.
    let request = CLIENT.get(address).header(USER_AGENT, crate::NAME);
    let bytes = request.send().await?.error_for_status()?.bytes().await?;
    let release: Release =
        serde_json::from_slice(&bytes).map_err(|error| Problem::Other(error.to_string()))?;
    // It becomes the name of a folder.
    let is_plain = |tag: &str| tag.starts_with(|c: char| c.is_ascii_alphanumeric());
    if !is_plain(&release.tag_name) || release.tag_name.contains(['/', '\\', ':']) {
        return Err(Problem::Other(format!("odd version {}", release.tag_name)));
    }
    Ok(release)
}

/// Tells `got` how many bytes there are so far. A connection that breaks off is picked up again.
async fn download(asset: &Asset, mut got: impl FnMut(u64)) -> Result<Vec<u8>, Problem> {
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
    fn the_newest_complete_version_is_used_and_the_rest_removed() {
        let Some(files) = FILES else { return };
        let folder = std::env::temp_dir().join(format!("orbit-programs-{}", Uuid::new_v4()));
        let make = |version: &str, names: &[&str]| {
            fs::create_dir_all(folder.join(version)).unwrap();
            for name in names {
                fs::write(folder.join(version).join(name), []).unwrap();
            }
        };
        assert!(installed_in(&folder, files.program).is_none());
        make("2026.03.04", &[files.program, ENGINE]);
        make("2026.12.12", &[files.program, ENGINE]);
        make("2027.01.01", &[files.program]);
        make("draft-1", &[files.program, ENGINE]);
        fs::write(folder.join(CHECKED), []).unwrap();

        let version = || installed_in(&folder, files.program).unwrap().version;
        assert_eq!(version(), "2026.12.12");
        tidy(&folder);
        assert_eq!(versions(&folder), ["2026.12.12"]);
        assert!(folder.join(CHECKED).exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_share_grows_and_never_overflows() {
        let downloading = |done, total| Progress::Downloading { done, total }.share();
        assert_eq!(Progress::Beginning.share(), 0.);
        assert_eq!(downloading(25, 100), 0.25);
        assert_eq!(downloading(120, 100), 1.);
        assert_eq!(downloading(0, 0), 0.);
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
    fn it_looks_for_a_newer_version_once_in_a_while() {
        let path = std::env::temp_dir().join(format!("orbit-checked-{}", Uuid::new_v4()));
        assert!(is_due(&path));
        fs::write(&path, []).unwrap();
        assert!(!is_due(&path));
        let before = SystemTime::now() - CHECK_EVERY;
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(before).unwrap();
        assert!(is_due(&path));
        fs::remove_file(path).unwrap();
    }
}
