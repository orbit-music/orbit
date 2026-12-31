//! Tells when a song counts as listened to.

use super::plays::Play;

/// How long a song has to be heard to count, in seconds. For short ones, half of it is enough.
const COUNTS_AFTER: f32 = 30.;
/// A song that goes from its last to its first seconds has begun again.
const EDGE: f32 = 5.;

/// The song that is on.
#[derive(Debug)]
pub struct Listening {
    uri: String,
    /// In seconds.
    duration: f32,
    /// When it was first heard, in seconds since 1970.
    began: Option<i64>,
    heard: f32,
    position: f32,
}

impl Listening {
    pub fn new(uri: String, duration: f32) -> Self {
        Self {
            uri,
            duration,
            began: None,
            heard: 0.,
            position: 0.,
        }
    }

    pub fn uri(&self) -> &str {
        &self.uri
    }

    /// Whether the song repeats, now that it is at `position`.
    pub fn begins_again(&self, position: f32) -> bool {
        position < EDGE && self.position > EDGE && self.position > self.duration - EDGE
    }

    /// Another moment of the song was heard. `now` is in seconds since 1970.
    pub fn hear(&mut self, seconds: f32, position: f32, now: i64) {
        self.position = position;
        if seconds > 0. {
            self.began.get_or_insert(now);
            self.heard += seconds;
        }
    }

    /// The song as a play, once enough of it was heard.
    pub fn play(&self) -> Option<Play> {
        let enough = if self.duration > 0. {
            COUNTS_AFTER.min(self.duration / 2.)
        } else {
            COUNTS_AFTER
        };
        (self.heard >= enough).then_some(Play {
            uri: self.uri.clone(),
            at: self.began?,
            heard: self.heard,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_counts_after_half_a_minute_of_listening() {
        let mut song = Listening::new("a".into(), 200.);
        song.hear(0., 0., 5);
        song.hear(29., 29., 10);
        assert_eq!(song.play(), None);
        // Skipping ahead is not listening.
        song.hear(0., 150., 40);
        assert_eq!(song.play(), None);
        song.hear(1., 151., 41);
        let play = song.play().unwrap();
        assert_eq!((play.at, play.heard), (10, 30.));
    }

    #[test]
    fn half_of_a_short_song_is_enough() {
        let mut song = Listening::new("a".into(), 20.);
        song.hear(9., 9., 1);
        assert_eq!(song.play(), None);
        song.hear(1., 10., 2);
        assert!(song.play().is_some());
    }

    #[test]
    fn only_a_song_that_ended_begins_again() {
        let mut song = Listening::new("a".into(), 200.);
        song.hear(100., 100., 1);
        assert!(!song.begins_again(0.));
        song.hear(99., 199., 2);
        assert!(song.begins_again(0.2));
        assert!(!song.begins_again(199.5));
    }
}
