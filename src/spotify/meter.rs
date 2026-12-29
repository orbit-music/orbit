//! The sound at the moment it is heard.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use librespot_playback::{NUM_CHANNELS, SAMPLE_RATE};

/// How many samples are kept, about 1.5 seconds. The output plays them up to a second late.
const KEPT: usize = 1 << 16;

/// Lets others see the sound while it plays. Clones are the same meter.
#[derive(Clone, Default)]
pub struct Meter(Arc<Mutex<Recent>>);

#[derive(Default)]
struct Recent {
    /// The latest samples, with both channels in one.
    samples: VecDeque<f32>,
    /// When the last of them will have been heard.
    ends: Option<Instant>,
}

impl Meter {
    pub const RATE: u32 = SAMPLE_RATE;

    /// Fills `sound` with what is heard around this moment. Where there is nothing, it is silent.
    pub fn listen(&self, now: Instant, sound: &mut [f32]) {
        sound.fill(0.);
        let recent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(ends) = recent.ends else { return };
        let to_come = match ends.checked_duration_since(now) {
            Some(left) => samples_in(left) as isize,
            None => -(samples_in(now.duration_since(ends)) as isize),
        };
        let first = recent.samples.len() as isize - to_come - sound.len() as isize / 2;
        for (ix, sample) in sound.iter_mut().enumerate() {
            let heard = usize::try_from(first + ix as isize).ok();
            if let Some(heard) = heard.and_then(|ix| recent.samples.get(ix)) {
                *sample = *heard;
            }
        }
    }

    /// Adds samples that come right after the earlier ones, or now if those are over.
    pub(super) fn add(&self, now: Instant, samples: &[f64]) {
        let mut recent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let begins = match recent.ends {
            Some(ends) if ends >= now => ends,
            _ => {
                recent.samples.clear();
                now
            }
        };
        let samples = samples.chunks_exact(usize::from(NUM_CHANNELS));
        recent.ends = Some(begins + length(samples.len()));
        let mixed = samples.map(|both| (both.iter().sum::<f64>() / both.len() as f64) as f32);
        recent.samples.extend(mixed);
        let too_many = recent.samples.len().saturating_sub(KEPT);
        recent.samples.drain(..too_many);
    }

    /// Takes back what has not been heard yet, as the sound stops here.
    pub(super) fn cut(&self, now: Instant) {
        let mut recent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(left) = recent
            .ends
            .and_then(|ends| ends.checked_duration_since(now))
        {
            let heard = recent.samples.len().saturating_sub(samples_in(left));
            recent.samples.truncate(heard);
            recent.ends = Some(now);
        }
    }
}

/// How long this many samples take.
fn length(samples: usize) -> Duration {
    Duration::from_secs_f64(samples as f64 / f64::from(SAMPLE_RATE))
}

fn samples_in(time: Duration) -> usize {
    (time.as_secs_f64() * f64::from(SAMPLE_RATE)).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_is_seen_when_it_is_heard() {
        let meter = Meter::default();
        let start = Instant::now();
        // Both arrive at once, so the second is heard after the first.
        meter.add(start, &[0.25; 2000]);
        meter.add(start, &[0.5; 2000]);
        let at = |samples: usize| {
            let mut sound = [9.; 10];
            meter.listen(start + length(samples), &mut sound);
            sound
        };
        assert_eq!(at(500), [0.25; 10]);
        assert_eq!(at(1500), [0.5; 10]);
        assert_eq!(at(1000)[0], 0.25);
        assert_eq!(at(1000)[9], 0.5);
        assert_eq!(at(3000), [0.; 10]);
    }

    #[test]
    fn a_pause_is_silent() {
        let meter = Meter::default();
        let start = Instant::now();
        meter.add(start, &[0.25; 200]);
        meter.add(start + length(5000), &[0.5; 200]);
        let mut sound = [9.; 10];
        meter.listen(start + length(3000), &mut sound);
        assert_eq!(sound, [0.; 10]);
        meter.listen(start + length(5050), &mut sound);
        assert_eq!(sound, [0.5; 10]);
    }

    #[test]
    fn what_is_cut_is_not_seen() {
        let meter = Meter::default();
        let start = Instant::now();
        meter.add(start, &[0.25; 2000]);
        meter.cut(start + length(400));
        let mut sound = [9.; 10];
        meter.listen(start + length(200), &mut sound);
        assert_eq!(sound, [0.25; 10]);
        meter.listen(start + length(500), &mut sound);
        assert_eq!(sound, [0.; 10]);
    }
}
