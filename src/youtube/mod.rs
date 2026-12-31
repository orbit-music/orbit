//! Songs from YouTube, for accounts that Spotify does not let play music in other apps.
//!
//! Finding a song asks YouTube Music's search. Getting its audio is left to
//! [yt-dlp](https://github.com/yt-dlp/yt-dlp), which the app downloads once the person agrees:
//! YouTube changes how that works all the time.

mod audio;
mod cache;
mod download;
mod install;
mod search;

use std::fmt;

pub use audio::{Audio, Progress as Arrival, Reader};
pub use cache::{SavedSongs, clear as clear_saved, forget, keep as keep_saved, set_limit};
pub use download::{is_available, warm_up};
pub use install::{Problem, Progress, install, installed, keep_up_to_date, megabytes, remove};
pub use search::Wanted;

/// Keeps Windows from showing a terminal for a program.
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// YouTube has nothing that is surely this song.
    NotFound,
    /// YouTube wants proof that a person is asking. Trying other songs would not help.
    Refused,
    /// yt-dlp is not installed.
    NoDownloader,
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound => write!(f, "YouTube does not have this song"),
            Error::Refused => write!(f, "YouTube asks to confirm that this is not a bot"),
            Error::NoDownloader => write!(f, "yt-dlp is not installed"),
            Error::Failed(reason) => write!(f, "{reason}"),
        }
    }
}

/// The song if it was saved before.
pub async fn saved(key: &str) -> Option<Audio> {
    cache::get(key).await.map(Audio::whole)
}

/// The song, once it can begin. The rest of it may still be on its way, and is saved under `key`
/// for the next time.
pub async fn audio(key: &str, wanted: &Wanted) -> Result<Audio, Error> {
    if let Some(audio) = saved(key).await {
        return Ok(audio);
    }
    let early = download::prepare()?;
    let video = search::find(wanted).await?;
    log::info!("Playing \"{}\" from YouTube video {video}", wanted.title);
    download::audio(early, &video, key).await
}
