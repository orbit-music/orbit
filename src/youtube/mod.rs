//! Songs from YouTube, for accounts that Spotify does not let play music in other apps.
//!
//! Finding a song asks YouTube Music's search. Getting its audio is left to
//! [yt-dlp](https://github.com/yt-dlp/yt-dlp), which the app downloads once the person agrees:
//! YouTube changes how that works all the time.

mod cache;
mod download;
mod install;
mod search;

use std::{fmt, sync::Arc};

pub use cache::{
    SavedSongs, clear as clear_saved, forget, get as saved, keep as keep_saved, set_limit,
};
pub use download::is_available;
pub use install::{Problem, Progress, install, installed, keep_up_to_date, megabytes, remove};
pub use search::Wanted;

/// Keeps Windows from showing a terminal for a program.
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, PartialEq)]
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

/// The whole song as an MP4 file with AAC audio. It is saved under `key` for the next time.
pub async fn audio(key: &str, wanted: &Wanted) -> Result<Arc<[u8]>, Error> {
    if let Some(audio) = cache::get(key).await {
        return Ok(audio);
    }
    let video = search::find(wanted).await?;
    log::info!("Playing \"{}\" from YouTube video {video}", wanted.title);
    let audio = download::audio(&video).await?;
    cache::put(key, audio.clone()).await;
    Ok(audio)
}
