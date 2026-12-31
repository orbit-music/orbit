//! Getting audio with yt-dlp.
//!
//! The quick way only asks yt-dlp for the link, and downloads from there in pieces, so that a song
//! can begin with the first one. For some links, YouTube gives nothing after that. Then yt-dlp gets
//! the song in its own time while the beginning plays, or before that if there is no beginning.

use std::{
    env,
    ffi::OsString,
    fmt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        LazyLock,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use reqwest::{
    Client, Response, StatusCode,
    header::{CONTENT_RANGE, RANGE},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    time::{sleep, timeout},
};

use super::{
    Audio, Error,
    audio::Listeners,
    cache,
    install::{self, Installed},
};

const PATIENCE: Duration = Duration::from_secs(60);
/// The quick way is not worth more than this.
const LINK_PATIENCE: Duration = Duration::from_secs(15);
/// AAC at 44.1 kHz, which is what the audio output plays. YouTube has 140 for nearly everything. For
/// some songs it only has videos, and 18 is a small one that has the same kind of sound in it.
const FORMAT: &str = "140/bestaudio[ext=m4a][asr=44100]/18";
/// Asks as an app whose links work without running YouTube's code and without a wait, and leaves
/// out lists of formats that are not needed.
const QUICKLY: &str = "youtube:player_client=visionos;skip=hls,dash,translated_subs";
/// How often in a row the quick way may fail before it is left out until the app opens again.
const MOST_QUICK_FAILURES: u32 = 3;
/// YouTube gives this much of every song, which is about a minute of it.
const FIRST_PIECE: u64 = 1024 * 1024;
/// YouTube sends more than this at a crawl.
const PIECE: u64 = 10 * 1024 * 1024;
/// How much has to be there before a song begins. It is about 16 seconds of it.
const BEGINNING: u64 = 256 * 1024;
/// How long YouTube may stay silent during a download.
const SILENCE: Duration = Duration::from_secs(10);
/// How often in a row a download may break off, and how long to wait before going on.
const MOST_FAILURES: u32 = 5;
const PAUSE: Duration = Duration::from_millis(500);
/// How often to look whether anybody still wants the song.
const LOOK: Duration = Duration::from_millis(500);
/// Where programs get installed that an app opened from the Dock is not told about.
#[cfg(unix)]
const MORE_FOLDERS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
#[cfg(not(unix))]
const MORE_FOLDERS: [&str; 0] = [];

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    let client = Client::builder()
        .connect_timeout(SILENCE)
        .read_timeout(SILENCE);
    client.build().unwrap_or_default()
});
static QUICK_FAILURES: AtomicU32 = AtomicU32::new(0);

/// Whether audio can be downloaded at all.
pub fn is_available() -> bool {
    program().is_some()
}

/// Opens yt-dlp once, since the first time after the computer started takes seconds.
pub async fn warm_up() {
    let Ok(mut command) = yt_dlp() else { return };
    command.arg("--version").stdout(Stdio::null());
    let _ = timeout(PATIENCE, command.status()).await;
}

/// yt-dlp, opened while it is not known yet which video it is going to be.
pub struct Early(Option<Child>);

/// Saves the time that yt-dlp takes to open. Dropping this ends it again.
pub fn prepare() -> Result<Early, Error> {
    let mut command = yt_dlp()?;
    if QUICK_FAILURES.load(Ordering::Relaxed) >= MOST_QUICK_FAILURES {
        return Ok(Early(None));
    }
    command
        .args(["--extractor-args", QUICKLY, "--format", FORMAT])
        .args(["--get-url", "--batch-file", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command.spawn();
    let child = child.inspect_err(|error| log::warn!("yt-dlp did not start: {error}"));
    Ok(Early(child.ok()))
}

/// The song from this video, which is saved under `key` once all of it is there.
pub async fn audio(early: Early, video: &str, key: &str) -> Result<Audio, Error> {
    let mut is_quick_to_blame = false;
    if let Some(child) = early.0 {
        let mut is_video = false;
        match quickly(child, video, key, &mut is_video).await {
            Ok(audio) => {
                QUICK_FAILURES.store(0, Ordering::Relaxed);
                return Ok(audio);
            }
            // Asking again right away would only make it worse.
            Err(Error::Refused) => return Err(Error::Refused),
            Err(error) => {
                log::warn!(
                    "Getting video {video} the slow way, since the quick one failed: {error}"
                );
                // The links of videos do not work this way, which says nothing about other songs.
                is_quick_to_blame = !is_video;
            }
        }
    }
    let audio = slowly(video).await?;
    // Without a connection, neither of them works.
    if is_quick_to_blame {
        QUICK_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
    cache::put(key, audio.clone()).await;
    Ok(Audio::whole(audio))
}

/// Also tells whether there is only a video of the song, as soon as that is known.
async fn quickly(
    child: Child,
    video: &str,
    key: &str,
    is_video: &mut bool,
) -> Result<Audio, Error> {
    let link = timeout(LINK_PATIENCE, link(child, video));
    let link = link
        .await
        .map_err(|_| Error::Failed("yt-dlp took too long to find the link".into()))??;
    *is_video = has_video(&link);
    let video = video.to_owned();
    let otherwise = async move { slowly(&video).await };
    stream(link, key, BEGINNING, FIRST_PIECE, otherwise).await
}

/// Whether the link is for format 18, which has a picture too.
fn has_video(link: &str) -> bool {
    let parts = link.split_once('?').map_or("", |(_, parts)| parts);
    parts.split('&').any(|part| part == "itag=18")
}

/// Where the video's audio is.
async fn link(mut child: Child, video: &str) -> Result<String, Error> {
    let gone = |error| Error::Failed(format!("yt-dlp ended early: {error}"));
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(Error::Failed("yt-dlp has no input".into()));
    };
    let address = format!("https://www.youtube.com/watch?v={video}\n");
    input.write_all(address.as_bytes()).await.map_err(gone)?;
    // It begins once there are no more videos to come.
    input.shutdown().await.map_err(gone)?;
    drop(input);
    let mut line = String::new();
    let mut output = BufReader::new(output);
    output.read_line(&mut line).await.map_err(gone)?;
    let line = line.trim();
    if line.starts_with("https://") {
        return Ok(line.to_owned());
    }
    let mut message = Vec::new();
    if let Some(mut errors) = child.stderr.take() {
        errors.read_to_end(&mut message).await.map_err(gone)?;
    }
    Err(problem(&String::from_utf8_lossy(&message)))
}

/// Begins to download, and returns once there is enough to play. If the link stops working, all of
/// the song comes from `otherwise`.
async fn stream(
    link: String,
    key: &str,
    beginning: u64,
    first_piece: u64,
    otherwise: impl Future<Output = Result<Vec<u8>, Error>> + Send + 'static,
) -> Result<Audio, Error> {
    let first = piece(&link, 0, first_piece).await;
    let (response, size) = first.map_err(|obstacle| Error::Failed(obstacle.to_string()))?;
    let audio = Audio::empty(size);
    let listeners = audio.downgrade();
    let key = key.to_owned();
    tokio::spawn(async move {
        let result = match download(&link, response, size, &listeners).await {
            Some(Err(Obstacle::Refused(status))) => {
                log::info!("Getting the rest of a song the slow way, since YouTube says {status}");
                let whole = while_wanted(&listeners, otherwise).await;
                whole.map(|whole| add_rest(&listeners, &whole?))
            }
            Some(Err(Obstacle::Broken(problem))) => Some(Err(Error::Failed(format!(
                "the download broke off: {problem}"
            )))),
            Some(Ok(())) => Some(Ok(())),
            None => None,
        };
        if let (Some(result), Some(audio)) = (result, listeners.audio()) {
            if result.is_ok() {
                cache::put(&key, audio.bytes()).await;
            }
            audio.end(result);
        }
    });
    loop {
        match audio.has(beginning, Duration::ZERO) {
            Ok(true) => break,
            Ok(false) => sleep(Duration::from_millis(5)).await,
            Err(problem) => return Err(Error::Failed(problem)),
        }
    }
    // Otherwise it cannot be played before its end is there.
    if !describes_itself(&audio.bytes()) {
        audio.finished().await?;
    }
    Ok(audio)
}

/// Why no more comes from a link.
enum Obstacle {
    /// Asking again would not change it.
    Refused(StatusCode),
    /// It may work again in a moment.
    Broken(String),
}

impl fmt::Display for Obstacle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(status) => write!(f, "YouTube answered {status}"),
            Self::Broken(problem) => write!(f, "{problem}"),
        }
    }
}

/// Adds everything to the audio, beginning with this response. Returns nothing if nobody wants it
/// any more.
async fn download(
    link: &str,
    first: Response,
    size: u64,
    listeners: &Listeners,
) -> Option<Result<(), Obstacle>> {
    let mut next = Ok((first, size));
    let mut failures = 0;
    loop {
        let problem = match next {
            Ok((_, now)) if now != size => Some("it is another file now".to_owned()),
            Ok((mut response, _)) => loop {
                let chunk = response.chunk().await;
                let audio = listeners.audio()?;
                match chunk {
                    Ok(Some(chunk)) => {
                        audio.add(&chunk);
                        failures = 0;
                    }
                    Ok(None) => break None,
                    Err(error) => break Some(error.without_url().to_string()),
                }
            },
            Err(Obstacle::Broken(problem)) => Some(problem),
            Err(refused) => return Some(Err(refused)),
        };
        if let Some(problem) = problem {
            failures += 1;
            if failures > MOST_FAILURES {
                return Some(Err(Obstacle::Broken(problem)));
            }
            log::warn!("Going on with a download that broke off: {problem}");
            sleep(PAUSE * failures).await;
        }
        let start = {
            let audio = listeners.audio()?;
            if audio.is_whole() {
                return Some(Ok(()));
            }
            audio.arrived()
        };
        next = piece(link, start, PIECE).await;
    }
}

/// Adds what is missing from the whole song, if it is the same file.
fn add_rest(listeners: &Listeners, whole: &[u8]) -> Result<(), Error> {
    let Some(audio) = listeners.audio() else {
        return Ok(());
    };
    let beginning = audio.bytes();
    match whole.strip_prefix(beginning.as_slice()) {
        Some(rest) if whole.len() as u64 == audio.size() => {
            audio.add(rest);
            Ok(())
        }
        _ => Err(Error::Failed("the rest is from another file".into())),
    }
}

/// Stops the work once nobody wants the song.
async fn while_wanted<T>(listeners: &Listeners, work: impl Future<Output = T>) -> Option<T> {
    let unwanted = async {
        while listeners.audio().is_some() {
            sleep(LOOK).await;
        }
    };
    tokio::select! {
        result = work => Some(result),
        () = unwanted => None,
    }
}

/// The next bytes from `start` on, and the size of the whole file.
async fn piece(link: &str, start: u64, length: u64) -> Result<(Response, u64), Obstacle> {
    let range = format!("bytes={start}-{}", start + length - 1);
    let response = CLIENT.get(link).header(RANGE, range).send().await;
    let response = response.map_err(|error| Obstacle::Broken(error.without_url().to_string()))?;
    let status = response.status();
    if status != StatusCode::PARTIAL_CONTENT {
        return Err(if status.is_server_error() {
            Obstacle::Broken(format!("YouTube answered {status}"))
        } else {
            Obstacle::Refused(status)
        });
    }
    let range = response.headers().get(CONTENT_RANGE);
    let size = range
        .and_then(|range| range.to_str().ok())
        .and_then(|range| range.rsplit('/').next()?.parse().ok())
        .ok_or_else(|| Obstacle::Broken("YouTube did not say how much there is".into()))?;
    Ok((response, size))
}

/// Whether what is needed to play an MP4 file is at its beginning.
fn describes_itself(bytes: &[u8]) -> bool {
    let mut rest = bytes;
    while let Some((head, _)) = rest.split_first_chunk::<8>() {
        if &head[4..] == b"moov" {
            return true;
        }
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        rest = match rest.get(length..) {
            Some(rest) if length >= 8 => rest,
            _ => return false,
        };
    }
    false
}

/// Everything at once, in the way that yt-dlp trusts the most.
async fn slowly(video: &str) -> Result<Vec<u8>, Error> {
    let mut command = yt_dlp()?;
    if let Some(Installed { engine, .. }) = install::installed() {
        let mut runtime = OsString::from("quickjs:");
        runtime.push(engine);
        command.arg("--js-runtimes").arg(runtime);
    }
    command
        // For YouTube, yt-dlp needs one of these. It only looks for Deno by itself.
        .args(["--js-runtimes", "deno", "--js-runtimes", "node"])
        .args(["--format", FORMAT, "--output", "-", "--"])
        .arg(format!("https://www.youtube.com/watch?v={video}"));

    let output = timeout(PATIENCE, command.output())
        .await
        .map_err(|_| Error::Failed("yt-dlp took too long".into()))?
        .map_err(|error| Error::Failed(format!("yt-dlp did not start: {error}")))?;
    if !output.status.success() || output.stdout.is_empty() {
        return Err(problem(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(output.stdout)
}

fn yt_dlp() -> Result<Command, Error> {
    let mut command = Command::new(program().ok_or(Error::NoDownloader)?);
    command
        .args([
            "--ignore-config",
            "--no-playlist",
            "--quiet",
            "--no-warnings",
        ])
        .env("PATH", search_path())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(super::NO_WINDOW);
    Ok(command)
}

fn problem(message: &str) -> Error {
    if message.contains("not a bot") {
        return Error::Refused;
    }
    let last = message.lines().rfind(|line| !line.trim().is_empty());
    Error::Failed(last.unwrap_or("yt-dlp returned nothing").trim().to_owned())
}

/// The one that the app got and keeps up to date, or else one that the person installed.
fn program() -> Option<PathBuf> {
    if let Some(installed) = install::installed() {
        return Some(installed.yt_dlp);
    }
    let name = Path::new("yt-dlp").with_extension(env::consts::EXE_EXTENSION);
    folders()
        .into_iter()
        .map(|folder| folder.join(&name))
        .find(|path| path.is_file())
}

fn folders() -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<_> = env::split_paths(&path).collect();
    folders.extend(MORE_FOLDERS.map(PathBuf::from));
    folders.extend(env::home_dir().map(|home| home.join(".local/bin")));
    folders
}

fn search_path() -> OsString {
    env::join_paths(folders()).unwrap_or_else(|_| env::var_os("PATH").unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_check_is_told_apart_from_other_problems() {
        let check = "ERROR: [youtube] x: Sign in to confirm you’re not a bot. Use --cookies";
        assert_eq!(problem(check), Error::Refused);
        assert_eq!(
            problem("something\nERROR: Video unavailable\n\n"),
            Error::Failed("ERROR: Video unavailable".into())
        );
        assert!(matches!(problem(""), Error::Failed(_)));
    }

    #[test]
    fn a_link_tells_whether_it_is_a_video() {
        let link =
            |format| format!("https://a.googlevideo.com/videoplayback?id=1&itag={format}&b=2");
        assert!(has_video(&link("18")));
        assert!(!has_video(&link("140")));
        assert!(!has_video(&link("180")));
        assert!(!has_video("https://a.googlevideo.com/videoplayback"));
    }

    #[test]
    fn a_song_can_only_begin_early_if_it_says_what_it_is_first() {
        let part = |name: &[u8; 4], length: usize| {
            let mut part = (length as u32).to_be_bytes().to_vec();
            part.extend_from_slice(name);
            part.resize(length, 0);
            part
        };
        let (kind, about, sound) = (part(b"ftyp", 24), part(b"moov", 700), part(b"mdat", 900));
        assert!(describes_itself(&[&kind[..], &about, &sound].concat()));
        assert!(!describes_itself(
            &[&kind[..], &sound, &about].concat()[..500]
        ));
        assert!(!describes_itself(&[0; 64]));
        assert!(!describes_itself(b""));
    }

    /// Serves these answers, one for each connection, and returns what was asked for.
    fn server(answers: Vec<String>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", server.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let answer = |answer: String| {
                let (mut stream, _) = server.accept().unwrap();
                let mut request = [0; 2048];
                let length = stream.read(&mut request).unwrap();
                stream.write_all(answer.as_bytes()).unwrap();
                let request = String::from_utf8_lossy(&request[..length]).to_lowercase();
                let range = request.lines().find(|line| line.starts_with("range:"));
                range.unwrap_or_default().to_owned()
            };
            answers.into_iter().map(answer).collect()
        });
        (address, served)
    }

    fn part(length: usize, range: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 206 Partial Content\r\nConnection: close\r\nContent-Length: {length}\r\n\
             Content-Range: bytes {range}\r\n\r\n{body}"
        )
    }

    #[tokio::test]
    async fn a_download_that_breaks_off_goes_on_where_it_was() {
        let (address, served) = server(vec![
            part(6, "0-5/6", "abc"),
            "HTTP/1.1 503 Busy\r\nConnection: close\r\nContent-Length: 0\r\n\r\n".into(),
            part(3, "3-5/6", "def"),
        ]);
        // Nothing is saved without a key.
        let audio = stream(address, "", 6, 6, nothing()).await.unwrap();
        assert_eq!(audio.finished().await, Ok(()));
        assert_eq!(audio.bytes(), b"abcdef");
        let asked = served.join().unwrap();
        assert!(asked[0].contains("bytes=0-"), "{asked:?}");
        assert!(asked[2].contains("bytes=3-"), "{asked:?}");
    }

    async fn nothing() -> Result<Vec<u8>, Error> {
        Err(Error::NotFound)
    }

    const REFUSED: &str =
        "HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";

    /// Gets the first 8 of 12 bytes, which can be played, and is refused the rest.
    async fn only_the_beginning(whole: Result<&'static [u8], Error>) -> Audio {
        // An empty box that says what the file is.
        let (address, _) = server(vec![part(8, "0-7/12", "\0\0\0\x08moov"), REFUSED.into()]);
        let otherwise = async move { whole.map(<[u8]>::to_vec) };
        stream(address, "", 8, 8, otherwise).await.unwrap()
    }

    #[tokio::test]
    async fn the_rest_comes_the_slow_way_if_the_link_stops_working() {
        let audio = only_the_beginning(Ok(b"\0\0\0\x08moovrest")).await;
        assert_eq!(audio.finished().await, Ok(()));
        assert_eq!(audio.bytes(), b"\0\0\0\x08moovrest");
    }

    #[tokio::test]
    async fn the_rest_of_another_file_is_not_added() {
        for whole in [&b"\0\0\0\x09moovrest"[..], b"\0\0\0\x08moovres"] {
            let audio = only_the_beginning(Ok(whole)).await;
            assert!(matches!(audio.finished().await, Err(Error::Failed(_))));
            assert_eq!(audio.arrived(), 8);
        }
    }

    #[tokio::test]
    async fn a_block_is_still_told_apart_when_the_song_plays_already() {
        let audio = only_the_beginning(Err(Error::Refused)).await;
        assert_eq!(audio.finished().await, Err(Error::Refused));
    }

    #[tokio::test]
    async fn work_stops_when_nobody_wants_the_song() {
        let audio = Audio::empty(1);
        let listeners = audio.downgrade();
        drop(audio);
        let work = while_wanted(&listeners, std::future::pending::<()>());
        assert_eq!(work.await, None);
    }

    #[tokio::test]
    async fn a_refused_link_is_a_failure() {
        let (address, served) = server(vec![
            "HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n".into(),
        ]);
        let failure = stream(address, "", 6, 6, nothing()).await.err();
        assert!(matches!(failure, Some(Error::Failed(_))));
        served.join().unwrap();
    }
}
