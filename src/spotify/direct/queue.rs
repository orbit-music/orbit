//! What plays, and in which order.

use std::{collections::VecDeque, sync::Arc};

use uuid::Uuid;

use crate::spotify::{Repeat, Spot, UpNext, up_next::SHOWN};

pub struct Queue {
    uris: Arc<[String]>,
    /// Positions in `uris`, in the order they play.
    order: Vec<usize>,
    /// Where in `order` it is now.
    at: usize,
    pub repeat: Repeat,
    /// What the person put in the queue. It plays before the rest.
    pub queued: VecDeque<String>,
    /// The song from there that it is at. The others go on after it.
    visiting: Option<String>,
}

impl Queue {
    /// Begins at the song at `first`, or else wherever suits.
    pub fn new(uris: Arc<[String]>, first: Option<usize>, shuffled: bool, repeat: Repeat) -> Self {
        let mut order: Vec<_> = (0..uris.len()).collect();
        if shuffled && first.is_none() {
            shuffle(&mut order);
        }
        let mut queue = Self {
            at: first.unwrap_or(0).min(order.len().saturating_sub(1)),
            uris,
            order,
            repeat,
            queued: VecDeque::new(),
            visiting: None,
        };
        if shuffled {
            queue.set_shuffled(true);
        }
        queue
    }

    /// Other songs, before which what the person put in the queue still plays.
    pub fn replace(&mut self, mut other: Self) {
        other.queued = std::mem::take(&mut self.queued);
        *self = other;
    }

    pub fn current(&self) -> Option<&str> {
        if let Some(uri) = &self.visiting {
            return Some(uri);
        }
        self.order
            .get(self.at)
            .map(|&song| self.uris[song].as_str())
    }

    /// Up to `count` songs after this one, the next first.
    pub fn upcoming(&self, count: usize) -> impl Iterator<Item = &str> {
        let queued = self.queued.iter().map(String::as_str);
        queued.chain(self.rest(count)).take(count)
    }

    /// The same without what the person put in the queue.
    fn rest(&self, count: usize) -> impl Iterator<Item = &str> {
        let len = self.order.len();
        let left = match self.repeat {
            Repeat::Off => len.saturating_sub(self.at + 1),
            _ => len.saturating_sub(1),
        };
        (1..=count.min(left)).map(move |step| {
            let song = self.order[(self.at + step) % len];
            self.uris[song].as_str()
        })
    }

    pub fn up_next(&self) -> UpNext {
        UpNext {
            queued: self.queued.iter().cloned().collect(),
            upcoming: self.rest(SHOWN).map(str::to_owned).collect(),
        }
    }

    /// Goes to one of the songs to come. Queued ones before it are skipped, but not for a song from
    /// the rest.
    pub fn jump(&mut self, spot: Spot) -> bool {
        match spot {
            Spot::Queued(ix) if ix < self.queued.len() => {
                self.queued.drain(..ix);
                self.advance()
            }
            Spot::Upcoming(ix) if self.rest(ix + 1).count() == ix + 1 => {
                self.at = (self.at + ix + 1) % self.order.len();
                self.visiting = None;
                true
            }
            _ => false,
        }
    }

    /// Moves on, unless this was the end.
    pub fn advance(&mut self) -> bool {
        if let Some(next) = self.queued.pop_front() {
            self.visiting = Some(next);
            return true;
        }
        self.visiting = None;
        let after = self.after();
        self.at = after.unwrap_or(self.at);
        after.is_some()
    }

    /// Goes back a song, or stays at the first.
    pub fn go_back(&mut self) {
        // Back to where it was before the queued song.
        if self.visiting.take().is_some() {
            return;
        }
        self.at = match self.at {
            0 if self.repeat != Repeat::Off => self.order.len().saturating_sub(1),
            at => at.saturating_sub(1),
        };
    }

    /// Changes the order around the current song, which stays.
    pub fn set_shuffled(&mut self, shuffled: bool) {
        let Some(&current) = self.order.get(self.at) else {
            return;
        };
        self.order = (0..self.uris.len()).collect();
        if shuffled {
            self.order.swap(0, current);
            shuffle(&mut self.order[1..]);
            self.at = 0;
        } else {
            self.at = current;
        }
    }

    /// Lets these songs come next in this order, as far as they are still to come.
    pub fn arrange(&mut self, next: &[String]) {
        let mut to = self.at + 1;
        for uri in next {
            let mut rest = to..self.order.len();
            if let Some(from) = rest.find(|&ix| self.uris[self.order[ix]] == *uri) {
                self.order.swap(to, from);
                to += 1;
            }
        }
    }

    fn after(&self) -> Option<usize> {
        if self.at + 1 < self.order.len() {
            Some(self.at + 1)
        } else if self.repeat != Repeat::Off && !self.order.is_empty() {
            Some(0)
        } else {
            None
        }
    }
}

fn shuffle(order: &mut [usize]) {
    order.sort_by_cached_key(|_| Uuid::new_v4());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(first: Option<usize>, shuffled: bool, repeat: Repeat) -> Queue {
        let uris: Vec<_> = (0..20).map(|song| song.to_string()).collect();
        Queue::new(uris.into(), first, shuffled, repeat)
    }

    fn rest(mut queue: Queue) -> Vec<String> {
        let mut songs = vec![queue.current().unwrap().to_owned()];
        while queue.advance() {
            songs.push(queue.current().unwrap().to_owned());
        }
        songs
    }

    #[test]
    fn plays_from_the_chosen_song_to_the_end() {
        assert_eq!(
            rest(queue(Some(17), false, Repeat::Off)),
            ["17", "18", "19"]
        );
    }

    #[test]
    fn shuffling_plays_everything_once_beginning_with_the_chosen_song() {
        let mut songs = rest(queue(Some(7), true, Repeat::Off));
        assert_eq!(songs[0], "7");
        songs.sort_by_key(|song| song.parse::<usize>().unwrap());
        assert_eq!(songs, rest(queue(None, false, Repeat::Off)));
    }

    #[test]
    fn the_current_song_stays_when_shuffling_changes() {
        let mut queue = queue(Some(7), false, Repeat::Off);
        queue.set_shuffled(true);
        assert_eq!(queue.current(), Some("7"));
        queue.set_shuffled(false);
        assert_eq!(queue.current(), Some("7"));
        assert_eq!(queue.upcoming(2).collect::<Vec<_>>(), ["8", "9"]);
    }

    #[test]
    fn shuffled_songs_can_keep_their_order() {
        let mut queue = queue(Some(7), true, Repeat::Off);
        let next = ["12", "x", "3", "19"].map(String::from);
        queue.arrange(&next);
        assert_eq!(queue.upcoming(3).collect::<Vec<_>>(), ["12", "3", "19"]);
        assert_eq!(rest(queue).len(), 20);
    }

    #[test]
    fn repeating_goes_around_in_both_directions() {
        let mut queue = queue(Some(19), false, Repeat::All);
        assert!(queue.advance());
        assert_eq!(queue.current(), Some("0"));
        queue.go_back();
        assert_eq!(queue.current(), Some("19"));
    }

    #[test]
    fn upcoming_songs_end_with_the_queue_or_go_around() {
        let upcoming = |queue: Queue| queue.upcoming(3).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(upcoming(queue(Some(18), false, Repeat::Off)), ["19"]);
        assert_eq!(
            upcoming(queue(Some(18), false, Repeat::All)),
            ["19", "0", "1"]
        );
        let two: Vec<_> = ["a", "b"].map(String::from).into();
        let two = Queue::new(two.into(), None, false, Repeat::All);
        assert_eq!(upcoming(two), ["b"]);
    }

    #[test]
    fn queued_songs_play_before_the_rest() {
        let mut queue = queue(Some(17), false, Repeat::Off);
        queue.queued = ["a", "b"].map(String::from).into();
        assert_eq!(queue.upcoming(3).collect::<Vec<_>>(), ["a", "b", "18"]);
        assert_eq!(rest(queue), ["17", "a", "b", "18", "19"]);
    }

    #[test]
    fn going_back_from_a_queued_song_leads_to_the_one_before_it() {
        let mut queue = queue(Some(17), false, Repeat::Off);
        queue.queued = ["a".to_owned()].into();
        assert!(queue.advance());
        assert_eq!(queue.current(), Some("a"));
        queue.go_back();
        assert_eq!(queue.current(), Some("17"));
        queue.go_back();
        assert_eq!(queue.current(), Some("16"));
    }

    #[test]
    fn queued_songs_stay_when_something_else_plays() {
        let mut old = queue(Some(1), false, Repeat::Off);
        old.queued = ["a".to_owned()].into();
        old.replace(queue(Some(18), false, Repeat::Off));
        assert_eq!(rest(old), ["18", "a", "19"]);
    }

    #[test]
    fn any_song_to_come_can_be_next() {
        let mut queue = queue(Some(2), false, Repeat::Off);
        queue.queued = ["a", "b", "c"].map(String::from).into();
        assert!(queue.jump(Spot::Queued(1)));
        assert_eq!(queue.current(), Some("b"));
        assert_eq!(queue.up_next().queued, ["c"]);
        assert!(queue.jump(Spot::Upcoming(3)));
        assert_eq!(queue.current(), Some("6"));
        assert_eq!(queue.up_next().queued, ["c"]);
        assert_eq!(queue.up_next().upcoming[0], "7");
        assert!(!queue.jump(Spot::Queued(1)));
        assert!(!queue.jump(Spot::Upcoming(13)));
        assert_eq!(queue.current(), Some("6"));
    }

    #[test]
    fn an_empty_queue_has_nothing_to_play() {
        let mut queue = Queue::new(Vec::new().into(), None, true, Repeat::All);
        assert!(!queue.advance());
        queue.go_back();
        queue.set_shuffled(true);
        assert_eq!(queue.current(), None);
        assert_eq!(queue.upcoming(3).count(), 0);
    }
}
