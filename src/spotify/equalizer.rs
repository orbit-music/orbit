//! Makes parts of the sound louder or quieter, from the bass to the treble.

use std::{
    f64::consts::PI,
    sync::atomic::{AtomicI8, Ordering},
};

use librespot_playback::{NUM_CHANNELS, SAMPLE_RATE};

const CHANNELS: usize = NUM_CHANNELS as usize;
pub const BANDS: usize = 6;
/// The middle of each band, in hertz.
pub const FREQUENCIES: [u32; BANDS] = [60, 150, 400, 1000, 2400, 15000];
/// How narrow each band is. The last one is far from its neighbor, so it is wider.
const NARROWNESS: [f64; BANDS] = [1.1, 1.1, 1.1, 1.1, 0.9, 0.7];
/// The most that a band gets louder or quieter, in decibels.
pub const MOST: i8 = 12;
/// How far a band moves with each moment, in decibels. Moving at once would click.
const STEP: f64 = 160. / SAMPLE_RATE as f64;
/// How fast it gets louder again after it was too loud, in one moment.
const RELEASE: f32 = 1. / (SAMPLE_RATE as f32 * 0.3);
/// Too quiet to hear.
const NOTHING: f64 = 1e-6;

/// How much louder each band is, in decibels.
pub type Levels = [i8; BANDS];

/// There is one equalizer, whatever plays the music.
static CHOSEN: [AtomicI8; BANDS] = [const { AtomicI8::new(0) }; BANDS];

/// Changes how music sounds from now on.
pub fn set_equalizer(levels: Levels) {
    for (chosen, level) in CHOSEN.iter().zip(levels) {
        chosen.store(level.clamp(-MOST, MOST), Ordering::Relaxed);
    }
}

pub fn chosen() -> Levels {
    std::array::from_fn(|band| CHOSEN[band].load(Ordering::Relaxed))
}

pub struct Equalizer {
    bands: [Band; BANDS],
    /// Whether it changes nothing, and is done with what it changed before.
    rests: bool,
    /// How much quieter everything is right now, so that nothing is louder than the device can be.
    held: f32,
}

impl Equalizer {
    pub fn new() -> Self {
        Self {
            bands: std::array::from_fn(|band| Band::new(FREQUENCIES[band], NARROWNESS[band])),
            rests: true,
            held: 1.,
        }
    }

    /// Moves toward these levels from now on.
    pub fn follow(&mut self, levels: Levels) {
        for (band, level) in self.bands.iter_mut().zip(levels) {
            band.goal = level.into();
        }
        self.rests = levels == [0; BANDS] && self.bands.iter().all(Band::rests);
    }

    /// Changes a moment of the song.
    pub fn shape(&mut self, moment: &mut [f32; CHANNELS]) {
        if self.rests {
            return;
        }
        self.bands.iter_mut().for_each(Band::step);
        for (channel, sample) in moment.iter_mut().enumerate() {
            let sound = f64::from(*sample);
            *sample = self
                .bands
                .iter_mut()
                .fold(sound, |sound, band| band.shape(channel, sound)) as f32;
        }
    }

    /// Keeps a moment, as loud as it is going to be heard, from being too loud. That would crackle.
    /// A song by itself never is, unless it was changed, but two are if they are `crossing`.
    pub fn hold(&mut self, moment: &mut [f32; CHANNELS], crossing: bool) {
        if self.rests && !crossing && self.held == 1. {
            return;
        }
        let loudest = moment
            .iter()
            .fold(1_f32, |most, sample| most.max(sample.abs()));
        self.held = (self.held + RELEASE).min(1.).min(1. / loudest);
        for sample in moment {
            *sample *= self.held;
        }
    }
}

/// A filter for one band. This kind, by Andrew Simper, stays smooth while it is changed.
struct Band {
    /// Where its middle is.
    pitch: f64,
    narrowness: f64,
    /// The chosen level, in decibels.
    goal: f64,
    /// The level on its way there.
    level: f64,
    a: [f64; 3],
    /// How much of the band is added to the sound.
    added: f64,
    /// What it remembers of each channel.
    past: [[f64; 2]; CHANNELS],
}

impl Band {
    fn new(frequency: u32, narrowness: f64) -> Self {
        let mut band = Self {
            pitch: (PI * f64::from(frequency) / f64::from(SAMPLE_RATE)).tan(),
            narrowness,
            goal: 0.,
            level: 0.,
            a: [0.; 3],
            added: 0.,
            past: [[0.; 2]; CHANNELS],
        };
        band.tune();
        band
    }

    fn step(&mut self) {
        if self.level != self.goal {
            let left = self.goal - self.level;
            if left.abs() <= STEP {
                self.level = self.goal;
            } else {
                self.level += STEP.copysign(left);
            }
            self.tune();
        }
    }

    fn tune(&mut self) {
        let gain = 10_f64.powf(self.level / 40.);
        let width = 1. / (self.narrowness * gain);
        let first = 1. / (1. + self.pitch * (self.pitch + width));
        let second = self.pitch * first;
        self.a = [first, second, self.pitch * second];
        self.added = width * (gain * gain - 1.);
    }

    fn rests(&self) -> bool {
        self.level == 0. && self.past.iter().flatten().all(|past| past.abs() < NOTHING)
    }

    fn shape(&mut self, channel: usize, sound: f64) -> f64 {
        let [a1, a2, a3] = self.a;
        let [near, low] = &mut self.past[channel];
        let rest = sound - *low;
        let band = a1 * *near + a2 * rest;
        let below = *low + a2 * *near + a3 * rest;
        *near = 2. * band - *near;
        *low = 2. * below - *low;
        sound + self.added * band
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    const FLAT: Levels = [0; BANDS];

    /// Plays a tone through the equalizer, and says how loud each moment is on the left.
    fn play(
        equalizer: &mut Equalizer,
        levels: Levels,
        frequency: u32,
        loudness: f32,
        moments: std::ops::Range<usize>,
    ) -> Vec<f32> {
        let turn = TAU * f64::from(frequency) / f64::from(SAMPLE_RATE);
        let tone = moments.map(|at| (at, (turn * at as f64).sin() as f32 * loudness));
        tone.map(|(at, sample)| {
            if at % 64 == 0 {
                equalizer.follow(levels);
            }
            let mut moment = [sample, -sample];
            equalizer.shape(&mut moment);
            equalizer.hold(&mut moment, false);
            assert_eq!(moment[0], -moment[1]);
            moment[0]
        })
        .collect()
    }

    fn loudest(sound: &[f32]) -> f32 {
        sound.iter().fold(0., |most, sample| most.max(sample.abs()))
    }

    /// How much louder a tone gets, in decibels.
    fn change(levels: Levels, frequency: u32) -> f32 {
        let sound = play(&mut Equalizer::new(), levels, frequency, 0.1, 0..44_100);
        20. * (loudest(&sound[22_050..]) / 0.1).log10()
    }

    #[test]
    fn each_band_changes_its_own_part() {
        for (band, frequency) in FREQUENCIES.into_iter().enumerate() {
            for level in [-MOST, 6, MOST] {
                let mut levels = FLAT;
                levels[band] = level;
                let change = change(levels, frequency);
                let off = (change - f32::from(level)).abs();
                assert!(off < 0.3, "{frequency}: {change} for {level}");
            }
        }
        let bass = [MOST, 0, 0, 0, 0, 0];
        assert!(change(bass, 2400).abs() < 0.1);
    }

    #[test]
    fn nothing_changes_when_it_is_flat() {
        let mut equalizer = Equalizer::new();
        let mut moment = [0.123, -1.5];
        equalizer.follow(FLAT);
        equalizer.shape(&mut moment);
        equalizer.hold(&mut moment, false);
        assert_eq!(moment, [0.123, -1.5]);
        equalizer.hold(&mut moment, true);
        assert_eq!(moment[1], -1.);
    }

    #[test]
    fn it_rests_again_once_it_is_flat() {
        let mut equalizer = Equalizer::new();
        play(&mut equalizer, [MOST; BANDS], 60, 0.1, 0..44_100);
        assert!(!equalizer.rests);
        play(&mut equalizer, FLAT, 60, 0., 0..44_100);
        assert!(equalizer.rests);
    }

    #[test]
    fn nothing_gets_too_loud() {
        let mut equalizer = Equalizer::new();
        let sound = play(&mut equalizer, [MOST; BANDS], 60, 1., 0..44_100);
        assert!(loudest(&sound) <= 1.000_001);
        assert!(loudest(&sound[22_050..]) > 0.99);
        // It lets go afterwards.
        play(&mut equalizer, FLAT, 60, 0.1, 44_100..88_200);
        assert_eq!(equalizer.held, 1.);
    }

    #[test]
    fn moving_a_band_makes_no_jumps() {
        let mut equalizer = Equalizer::new();
        let mut sound = play(&mut equalizer, FLAT, 60, 0.2, 0..4410);
        sound.extend(play(&mut equalizer, [MOST; BANDS], 60, 0.2, 4410..22_050));
        sound.extend(play(&mut equalizer, FLAT, 60, 0.2, 22_050..44_100));
        // The steepest that the louder tone is by itself.
        let steepest = loudest(&sound) * (TAU * 60. / 44_100.) as f32;
        let jump = sound.windows(2).map(|s| (s[0] - s[1]).abs());
        let jump = jump.fold(0., f32::max);
        assert!(jump < steepest * 1.5, "{jump} instead of {steepest}");
    }
}
