//! Finds the beats in the music.

use crate::{player::Spectrum, spotify::Meter};

/// How many tones the rays around the planet show.
pub const TONES: usize = 64;
/// Those of them that drums and basses have, up to about 130 Hz.
const LOW: usize = 12;
const SENSITIVITY: f32 = 0.45;
/// How much louder than just before the low tones have to get for a beat, and how soon after
/// another there can be one, in seconds.
const JUMP: f32 = 0.2;
const APART: f32 = 0.26;

pub struct Pulse {
    spectrum: Spectrum,
    pub tones: Vec<f32>,
    /// How strong the low tones are, and all together. These move calmly.
    pub low: f32,
    pub energy: f32,
    /// Jumps to 1 with each beat, and then falls.
    pub beat: f32,
    usual: f32,
    since: f32,
}

impl Pulse {
    pub fn new() -> Self {
        Self {
            spectrum: Spectrum::new(),
            tones: vec![0.; TONES],
            low: 0.,
            energy: 0.,
            beat: 0.,
            usual: 0.,
            since: APART,
        }
    }

    /// Returns whether there is a beat right now.
    pub fn listen(&mut self, meter: Option<&Meter>, elapsed: f32) -> bool {
        match meter {
            Some(meter) => {
                self.spectrum.update(meter, TONES, SENSITIVITY, 0.);
                self.tones = self.spectrum.heights();
            }
            None => self.tones = vec![0.; TONES],
        }
        self.follow(elapsed)
    }

    pub fn is_quiet(&self) -> bool {
        self.beat < 0.01 && self.tones.iter().all(|tone| *tone < 0.01)
    }

    fn follow(&mut self, elapsed: f32) -> bool {
        let mean = |tones: &[f32]| tones.iter().sum::<f32>() / tones.len().max(1) as f32;
        let ease = |rate: f32| 1. - (-rate * elapsed).exp();
        let low = mean(&self.tones[..LOW.min(self.tones.len())]);
        self.low += (low - self.low) * ease(14.);
        self.energy += (mean(&self.tones) - self.energy) * ease(2.5);
        self.since += elapsed;
        let beat = low - self.usual > JUMP && self.since >= APART;
        self.usual += (low - self.usual) * ease(7.);
        self.beat *= (-5. * elapsed).exp();
        if beat {
            self.beat = 1.;
            self.since = 0.;
        }
        beat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many beats it finds in so many pictures, when the low tones are this strong in each.
    fn beats(low: impl Fn(usize) -> f32, high: f32, frames: usize) -> usize {
        let mut pulse = Pulse::new();
        (0..frames)
            .filter(|frame| {
                pulse.tones = vec![high; TONES];
                pulse.tones[..LOW].fill(low(*frame));
                pulse.follow(1. / 60.)
            })
            .count()
    }

    #[test]
    fn every_drum_is_a_beat_and_a_steady_sound_is_not() {
        // Twice a second, for five seconds.
        let drum = |frame: usize| (1. - (frame % 30) as f32 / 12.).max(0.);
        assert_eq!(beats(drum, 0.3, 300), 10);
        assert!(beats(|_| 0.6, 0.3, 300) <= 1);
        assert_eq!(beats(|_| 0., 0.9, 300), 0);
    }
}
