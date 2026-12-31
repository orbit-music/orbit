//! The file with everything that was played.

use std::{collections::BTreeMap, io};

use chrono::{DateTime, Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::config;

const FILE: &str = "history.json";
/// How many plays to keep for each person. More than a week of music without a break.
const MOST: usize = 5000;

/// A song that was listened to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Play {
    pub uri: String,
    /// When it began, in seconds since 1970.
    pub at: i64,
    /// How much of it was heard, in seconds.
    pub heard: f32,
}

impl Play {
    /// The day it was on where the person is.
    pub fn day(&self) -> NaiveDate {
        let at = DateTime::from_timestamp(self.at, 0).unwrap_or_default();
        at.with_timezone(&Local).date_naive()
    }
}

/// The plays of everyone who signed in here, by username. The latest are last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Plays(BTreeMap<String, Vec<Play>>);

impl Plays {
    pub fn load() -> Self {
        let bytes = config::path(FILE).and_then(|path| config::read(&path));
        let bytes = bytes.unwrap_or_else(|error| {
            log::warn!("Could not read the history: {error}");
            None
        });
        let Some(bytes) = bytes else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            log::warn!("Could not understand the history: {error}");
            Self::default()
        })
    }

    pub fn save(&self) {
        let saved = serde_json::to_vec(self)
            .map_err(io::Error::from)
            .and_then(|bytes| config::write(&config::path(FILE)?, &bytes));
        if let Err(error) = saved {
            log::warn!("Could not save the history: {error}");
        }
    }

    pub fn of(&self, username: &str) -> &[Play] {
        self.0.get(username).map_or(&[], Vec::as_slice)
    }

    /// Adds a play, or corrects how much of it was heard.
    pub fn put(&mut self, username: &str, play: Play) {
        let plays = self.0.entry(username.to_owned()).or_default();
        match plays.last_mut() {
            Some(last) if (last.at, &last.uri) == (play.at, &play.uri) => *last = play,
            _ => plays.push(play),
        }
        let extra = plays.len().saturating_sub(MOST);
        plays.drain(..extra);
    }

    /// Returns what there was.
    pub fn clear(&mut self, username: &str) -> Vec<Play> {
        self.0.remove(username).unwrap_or_default()
    }

    /// Brings back what was cleared, before anything played since.
    pub fn restore(&mut self, username: &str, mut cleared: Vec<Play>) {
        let plays = self.0.entry(username.to_owned()).or_default();
        cleared.retain(|old| !plays.iter().any(|play| play.at == old.at));
        cleared.append(plays);
        *plays = cleared;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(uri: &str, at: i64, heard: f32) -> Play {
        Play {
            uri: uri.into(),
            at,
            heard,
        }
    }

    #[test]
    fn a_play_grows_and_a_repeat_is_another() {
        let mut plays = Plays::default();
        plays.put("me", play("a", 1, 30.));
        plays.put("me", play("a", 1, 200.));
        plays.put("me", play("a", 201, 30.));
        assert_eq!(plays.of("me"), [play("a", 1, 200.), play("a", 201, 30.)]);
        assert!(plays.of("someone else").is_empty());
    }

    #[test]
    fn only_the_latest_are_kept() {
        let mut plays = Plays::default();
        for at in 0..MOST as i64 + 3 {
            plays.put("me", play("a", at, 30.));
        }
        assert_eq!(plays.of("me").len(), MOST);
        assert_eq!(plays.of("me")[0].at, 3);
    }

    #[test]
    fn clearing_can_be_undone() {
        let mut plays = Plays::default();
        plays.put("me", play("a", 1, 30.));
        plays.put("me", play("b", 2, 30.));
        let cleared = plays.clear("me");
        assert!(plays.of("me").is_empty());
        // The song that was playing goes on.
        plays.put("me", play("b", 2, 40.));
        plays.put("me", play("c", 3, 30.));
        plays.restore("me", cleared);
        let expected = [play("a", 1, 30.), play("b", 2, 40.), play("c", 3, 30.)];
        assert_eq!(plays.of("me"), expected);
    }
}
