//! What the person searched for before. It stays on this computer.

use std::io;

use serde::{Deserialize, Serialize};

use crate::config;

const FILE: &str = "recent-searches.json";
const MOST: usize = 10;

/// The latest searches of one person.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Recent {
    username: String,
    /// The latest first.
    searches: Vec<String>,
    /// The latest one, while it may turn out to be only half of what the person is typing.
    #[serde(skip)]
    unfinished: Option<String>,
}

impl Recent {
    pub fn load(username: String) -> Self {
        let bytes = config::path(FILE).and_then(|path| config::read(&path));
        let bytes = bytes.unwrap_or_else(|error| {
            log::warn!("Could not read the recent searches: {error}");
            None
        });
        bytes
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|recent| recent.username == username)
            .unwrap_or_else(|| Self {
                username,
                ..Self::default()
            })
    }

    /// Whether these are the searches of this person.
    pub fn is_of(&self, username: &str) -> bool {
        self.username == username
    }

    pub fn searches(&self) -> &[String] {
        &self.searches
    }

    /// Puts a search first.
    pub fn add(&mut self, text: &str) {
        if self.searches.first().is_some_and(|first| first == text) {
            return;
        }
        if let Some(half) = self.unfinished.take()
            && (is_start(&half, text) || is_start(text, &half))
        {
            self.searches.retain(|other| *other != half);
        }
        let count = self.searches.len();
        self.searches.retain(|other| !is_same(other, text));
        // One from before was meant as it is.
        if self.searches.len() == count {
            self.unfinished = Some(text.to_owned());
        }
        self.searches.insert(0, text.to_owned());
        self.searches.truncate(MOST);
        self.save();
    }

    /// The person is done with the latest one. What they type next is another search.
    pub fn finish(&mut self) {
        self.unfinished = None;
    }

    pub fn remove(&mut self, text: &str) {
        self.searches.retain(|other| other != text);
        self.save();
    }

    /// Returns what there was.
    pub fn clear(&mut self) -> Vec<String> {
        let searches = std::mem::take(&mut self.searches);
        self.save();
        searches
    }

    /// Brings back what was cleared, after anything searched since.
    pub fn restore(&mut self, searches: Vec<String>) {
        for text in searches {
            if !self.searches.iter().any(|other| is_same(other, &text)) {
                self.searches.push(text);
            }
        }
        self.searches.truncate(MOST);
        self.save();
    }

    fn save(&self) {
        // Nobody is signed in.
        if self.username.is_empty() {
            return;
        }
        let saved = serde_json::to_vec(self)
            .map_err(io::Error::from)
            .and_then(|bytes| config::write(&config::path(FILE)?, &bytes));
        if let Err(error) = saved {
            log::warn!("Could not save the recent searches: {error}");
        }
    }
}

/// Deletes them, for when the person signs out.
pub fn forget_recent() {
    if let Err(error) = config::path(FILE).and_then(|path| config::remove(&path)) {
        log::warn!("Could not forget the recent searches: {error}");
    }
}

fn is_same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

fn is_start(start: &str, text: &str) -> bool {
    text.to_lowercase().starts_with(&start.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Belongs to nobody, so it is never saved.
    fn recent(searches: &[&str]) -> Recent {
        let mut recent = Recent::default();
        for text in searches {
            recent.add(text);
            recent.finish();
        }
        recent
    }

    #[test]
    fn the_latest_is_first_and_nothing_is_there_twice() {
        let mut recent = recent(&["queen", "abba", "Queen"]);
        assert_eq!(recent.searches(), ["Queen", "abba"]);
        for number in 0..20 {
            recent.add(&format!("{number}"));
            recent.finish();
        }
        assert_eq!(recent.searches().len(), MOST);
        assert_eq!(recent.searches()[0], "19");
    }

    #[test]
    fn half_a_search_makes_way_for_all_of_it() {
        let mut recent = recent(&["day"]);
        recent.add("daft");
        recent.add("Daft Punk");
        assert_eq!(recent.searches(), ["Daft Punk", "day"]);
    }

    #[test]
    fn a_search_from_before_stays_when_more_is_typed() {
        let mut recent = recent(&["daft", "abba"]);
        recent.add("daft");
        recent.add("daft punk");
        assert_eq!(recent.searches(), ["daft punk", "daft", "abba"]);
    }

    #[test]
    fn clearing_can_be_undone() {
        let mut recent = recent(&["queen", "abba"]);
        let cleared = recent.clear();
        assert!(recent.searches().is_empty());
        recent.add("Abba");
        recent.restore(cleared);
        assert_eq!(recent.searches(), ["Abba", "queen"]);
    }
}
