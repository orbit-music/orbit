//! Spotify, through our fork of librespot: signing in, who the person is, what they
//! saved, searching, and playing music.
//!
//! librespot runs on its own threads. Everything here can be awaited from the interface, and
//! dropping what is awaited cancels it.

mod calibration;
mod connection;
mod crossfade;
mod direct;
mod equalizer;
mod images;
mod library;
mod link;
mod login;
mod lyrics;
#[cfg(target_os = "macos")]
mod mac_audio;
mod meter;
mod output;
mod outputs;
mod player;
mod playlists;
mod profile_editor;
mod runtime;
mod search;
mod up_next;
mod volume;
mod word_times;

use std::fmt;

use librespot_core::LoginError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use calibration::{Heard, Problem as CalibrationProblem, calibrate};
pub use connection::{Connection, YouTubePlayers, connect};
pub use crossfade::set_crossfade;
pub use equalizer::{BANDS, FREQUENCIES, Levels, MOST, set_equalizer};
pub use images::fetch as fetch_image;
pub use library::{Collection, Credit, Kind, Library, Releases, Rights, Song, song_count};
pub use link::{Group, Member, Side, Speaker, linked, set_linked, set_linked_off};
pub use login::{Login, SignIn};
pub use lyrics::{Line, Lyrics, Sung, Words, sung};
pub use meter::Meter;
pub use outputs::{
    CAN_PICK_OUTPUT, default_output, is_built_in, outputs, own_volume, set_output, set_own_volume,
    set_pause_on_change,
};
pub use player::{
    Event, Events, PlayOptions, Player, Repeat, Resume, Sound, SoundQuality, Source, Track,
};
pub use profile_editor::ProfileEditor;
pub use runtime::spawn;
pub use search::Found;
pub use up_next::{Spot, UpNext};
pub use volume::from_steep;
pub use word_times::is_wide;

/// Where the audio comes from. What there is to play always comes from Spotify.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MusicSource {
    Spotify,
    YouTube,
}

impl MusicSource {
    /// The one that works with the account, unless the person chose one.
    pub fn chosen_or_best(chosen: Option<Self>, premium: bool) -> Self {
        chosen.unwrap_or(if premium {
            Self::Spotify
        } else {
            Self::YouTube
        })
    }
}

/// Why music cannot play although someone is signed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    /// Spotify requires it for playing music in other apps.
    NeedsPremium,
    /// yt-dlp is not there yet, which gets the music from YouTube.
    NeedsDownloader,
}

impl Obstacle {
    pub fn explanation(self) -> &'static str {
        match self {
            Self::NeedsPremium => t!("Playing from Spotify needs a Premium account"),
            Self::NeedsDownloader => t!("Press play to finish setting up"),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Error {
    /// The person declined in the browser.
    Declined,
    /// Nobody finished signing in within a few minutes.
    TimedOut,
    /// The saved login was revoked. Only signing in again helps.
    LoginExpired,
    /// Spotify refused the login itself for lack of Premium, which it rarely does.
    NeedsPremium,
    /// Spotify could not be reached, or something went wrong on the way. The login may be good.
    Unavailable(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Declined => write!(f, "sign-in was declined"),
            Error::TimedOut => write!(f, "sign-in was not finished in time"),
            Error::LoginExpired => write!(f, "the saved login no longer works"),
            Error::NeedsPremium => write!(f, "the account does not have Premium"),
            Error::Unavailable(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<librespot_core::Error> for Error {
    fn from(error: librespot_core::Error) -> Self {
        match error.error.downcast_ref::<LoginError>() {
            Some(refusal) if refusal.is_bad_credentials() => Error::LoginExpired,
            Some(refusal) if refusal.is_premium_required() => Error::NeedsPremium,
            _ => Error::Unavailable(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MusicSource::{self, Spotify, YouTube};

    #[test]
    fn music_comes_from_where_it_works_until_someone_chooses() {
        assert_eq!(MusicSource::chosen_or_best(None, true), Spotify);
        assert_eq!(MusicSource::chosen_or_best(None, false), YouTube);
        assert_eq!(MusicSource::chosen_or_best(Some(Spotify), false), Spotify);
        assert_eq!(MusicSource::chosen_or_best(Some(YouTube), true), YouTube);
    }
}
