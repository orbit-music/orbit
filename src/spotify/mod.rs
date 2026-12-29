//! Spotify, through our fork of librespot: signing in, who the person is, what they
//! saved, searching, and playing music.
//!
//! librespot runs on its own threads. Everything here can be awaited from the interface, and
//! dropping what is awaited cancels it.

mod connection;
mod images;
mod library;
mod login;
mod player;
mod profile_editor;
mod runtime;
mod search;

use std::fmt;

use librespot_core::LoginError;

pub use connection::{Connection, connect};
pub use images::fetch as fetch_image;
pub use library::{Collection, Kind, Library, Song};
pub use login::{Login, SignIn};
pub use player::{Event, Events, PlayOptions, Player, Repeat, Sound, SoundQuality, Source, Track};
pub use profile_editor::ProfileEditor;
pub use search::Found;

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
