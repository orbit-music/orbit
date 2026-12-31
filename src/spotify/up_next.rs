//! What plays after the current song.

use librespot_playback::player::{PlayerEvent, QueueTrack};

use super::library::is;

/// How many songs of the playlist or album to show. More would mean telling about them each time.
pub(super) const SHOWN: usize = 100;

/// The songs to come, by URI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpNext {
    /// What the person put in the queue, which plays first.
    pub queued: Vec<String>,
    /// How what is playing goes on after that. Only the beginning of it.
    pub upcoming: Vec<String>,
}

impl UpNext {
    pub fn has_songs(&self) -> bool {
        !self.queued.is_empty() || !self.upcoming.is_empty()
    }
}

/// One of the songs to come, by its place in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Queued(usize),
    Upcoming(usize),
}

/// Keeps up with librespot, which tells about its queue, but not when it moves on in it.
#[derive(Default)]
pub(super) struct Follower {
    current: Option<String>,
    up_next: UpNext,
}

impl Follower {
    /// What comes next now, if the event changed that.
    pub fn follow(&mut self, event: &PlayerEvent) -> Option<UpNext> {
        match event {
            PlayerEvent::SetQueue {
                current_track,
                next_tracks,
                ..
            } => {
                self.current = current_track.as_ref().map(|track| track.uri.clone());
                self.up_next = read(next_tracks);
            }
            PlayerEvent::TrackChanged { audio_item } => {
                if self.current.as_ref() == Some(&audio_item.uri) {
                    return None;
                }
                self.move_to(&audio_item.uri);
            }
            _ => return None,
        }
        Some(self.up_next.clone())
    }

    fn move_to(&mut self, uri: &str) {
        let last = self.current.replace(uri.to_owned());
        let UpNext { queued, upcoming } = &mut self.up_next;
        let place = |songs: &[String]| songs.iter().position(|song| song == uri);
        if let Some(ix) = place(queued) {
            queued.drain(..=ix);
        } else if let Some(ix) = place(upcoming) {
            upcoming.drain(..=ix);
        } else if let Some(last) = last {
            // It went back.
            upcoming.insert(0, last);
        }
    }
}

/// The list also has marks in it for where it starts over, which are left out.
fn read(tracks: &[QueueTrack]) -> UpNext {
    let songs = tracks.iter().filter(|track| is(&track.uri, "track"));
    let (queued, upcoming): (Vec<_>, Vec<_>) = songs.partition(|track| track.provider == "queue");
    let uri = |track: &QueueTrack| track.uri.clone();
    UpNext {
        queued: queued.into_iter().map(uri).collect(),
        upcoming: upcoming.into_iter().map(uri).take(SHOWN).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(uri: &str, provider: &str) -> QueueTrack {
        QueueTrack {
            uri: uri.into(),
            provider: provider.into(),
        }
    }

    fn follower() -> Follower {
        Follower {
            current: Some("now".into()),
            up_next: UpNext {
                queued: vec!["q1".into(), "q2".into()],
                upcoming: vec!["a".into(), "b".into(), "c".into()],
            },
        }
    }

    #[test]
    fn queued_songs_are_told_apart() {
        let read = read(&[
            track("spotify:track:q", "queue"),
            track("spotify:track:a", "context"),
            track("spotify:delimiter", "context"),
            track("spotify:track:b", "autoplay"),
        ]);
        assert_eq!(read.queued, ["spotify:track:q"]);
        assert_eq!(read.upcoming, ["spotify:track:a", "spotify:track:b"]);
    }

    #[test]
    fn what_plays_is_no_longer_next() {
        let mut follower = follower();
        follower.move_to("q1");
        assert_eq!(follower.up_next.queued, ["q2"]);
        follower.move_to("b");
        assert_eq!(follower.up_next.queued, ["q2"]);
        assert_eq!(follower.up_next.upcoming, ["c"]);
    }

    #[test]
    fn going_back_brings_the_last_song_back() {
        let mut follower = follower();
        follower.move_to("before");
        assert_eq!(follower.up_next.upcoming, ["now", "a", "b", "c"]);
    }
}
