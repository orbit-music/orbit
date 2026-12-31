//! Lets the end of a song and the start of the next one be heard together.

use std::{
    collections::VecDeque,
    f32::consts::FRAC_PI_2,
    sync::atomic::{AtomicU8, Ordering},
};

use librespot_playback::{NUM_CHANNELS, SAMPLE_RATE};

const CHANNELS: usize = NUM_CHANNELS as usize;
/// The longest crossfade, in seconds.
pub const LONGEST: u8 = 12;
/// What is left of a song usually plays before the next one begins. A bit more than that is due to
/// how much arrives at once, and no crossfade.
const LEEWAY: usize = SAMPLE_RATE as usize / 4;

/// There is one crossfade, whatever plays the music.
static CHOSEN: AtomicU8 = AtomicU8::new(0);

/// Changes how many seconds songs are heard together for, from the next change of songs on.
pub fn set_crossfade(seconds: u8) {
    CHOSEN.store(seconds.min(LONGEST), Ordering::Relaxed);
}

/// The length of the crossfade, in moments.
pub fn chosen() -> usize {
    usize::from(CHOSEN.load(Ordering::Relaxed)) * SAMPLE_RATE as usize
}

/// How loud the old song and the new one are after this part of a crossfade. Together they are as
/// loud as one.
pub fn balance(part: f32) -> (f32, f32) {
    let angle = part.clamp(0., 1.) * FRAC_PI_2;
    (angle.cos(), angle.sin())
}

/// The sound that waits to be played.
#[derive(Clone, Default)]
pub struct Songs {
    /// Of the current song.
    pub samples: VecDeque<f32>,
    /// What is left of the song before it.
    tail: VecDeque<f32>,
    /// How many moments at the end of the tail are heard together with the current song.
    fade: usize,
}

impl Songs {
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty() && self.tail.is_empty()
    }

    /// Whether two songs are heard, which may be louder than one.
    pub fn is_crossing(&self) -> bool {
        !self.tail.is_empty()
    }

    /// Another song begins. What is left of this one plays first, except for this many samples, and
    /// the rest is heard together with the new one. Returns how many moments that is.
    pub fn turn(&mut self, first: usize) -> usize {
        self.tail = if self.tail.is_empty() {
            std::mem::take(&mut self.samples)
        } else {
            // The last song was so short that the one before it still plays.
            std::iter::from_fn(|| (!self.is_empty()).then(|| self.next()))
                .flatten()
                .collect()
        };
        let fade = self.tail.len().saturating_sub(first) / CHANNELS;
        self.fade = if fade > LEEWAY { fade } else { 0 };
        self.fade
    }

    /// How many moments of the crossfade the current song did not arrive for yet, and how long all
    /// of it is.
    pub fn still_alone(&self) -> (usize, usize) {
        let left = (self.tail.len() / CHANNELS).min(self.fade);
        let arrived = self.samples.len() / CHANNELS;
        (left.saturating_sub(arrived), self.fade)
    }

    /// The next moment, which is silent if there is nothing.
    pub fn next(&mut self) -> [f32; CHANNELS] {
        let left = self.tail.len() / CHANNELS;
        if left == 0 {
            return take(&mut self.samples);
        }
        let old = take(&mut self.tail);
        if left > self.fade {
            return old;
        }
        let new = take(&mut self.samples);
        let (fall, rise) = balance(1. - left as f32 / self.fade as f32);
        std::array::from_fn(|channel| old[channel] * fall + new[channel] * rise)
    }
}

fn take(samples: &mut VecDeque<f32>) -> [f32; CHANNELS] {
    std::array::from_fn(|_| samples.pop_front().unwrap_or(0.))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(moments: usize, sample: f32) -> Songs {
        Songs {
            samples: vec![sample; moments * CHANNELS].into(),
            ..Default::default()
        }
    }

    fn play(songs: &mut Songs, moments: usize) -> Vec<f32> {
        (0..moments).map(|_| songs.next()[0]).collect()
    }

    #[test]
    fn the_end_and_the_start_are_heard_together() {
        let mut songs = songs(50_000, 0.5);
        assert_eq!(songs.turn(10_000 * CHANNELS), 40_000);
        songs.samples.extend(vec![-0.5; 60_000 * CHANNELS]);
        assert_eq!(songs.still_alone(), (0, 40_000));
        assert_eq!(play(&mut songs, 10_000), vec![0.5; 10_000]);
        let sound = play(&mut songs, 40_000);
        assert!(sound.is_sorted_by(|a, b| a >= b));
        assert!(sound[0] > 0.499 && sound[20_000].abs() < 0.001 && sound[39_999] < -0.499);
        assert!(!songs.is_crossing());
        // The new song did not wait for the end of the old one.
        assert_eq!(songs.samples.len(), 20_000 * CHANNELS);
    }

    #[test]
    fn without_a_crossfade_nothing_is_lost() {
        let mut songs = songs(1100, 0.5);
        assert_eq!(songs.turn(1000 * CHANNELS), 0);
        songs.samples.extend(vec![0.25; 2 * CHANNELS]);
        assert_eq!(play(&mut songs, 1100), vec![0.5; 1100]);
        assert_eq!(play(&mut songs, 3), [0.25, 0.25, 0.]);
    }

    #[test]
    fn a_very_short_song_fades_into_the_next_one_too() {
        let mut songs = songs(50_000, 0.5);
        songs.turn(0);
        songs.samples.extend(vec![0.; 20_000 * CHANNELS]);
        assert_eq!(songs.turn(0), 50_000);
        assert!(songs.samples.is_empty());
        let sound = play(&mut songs, 50_000);
        assert!(sound.is_sorted_by(|a, b| a >= b));
        assert!(songs.is_empty());
    }

    #[test]
    fn both_together_are_as_loud_as_one() {
        for part in [0., 0.2, 0.5, 0.9, 1.] {
            let (old, new) = balance(part);
            assert!((old * old + new * new - 1.).abs() < 1e-5);
        }
    }
}
