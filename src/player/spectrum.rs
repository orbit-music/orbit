//! Turns sound into the shape of the bars that show it.

use std::{f32::consts::TAU, sync::OnceLock, time::Instant};

use crate::spotify::Meter;

/// How many samples are looked at together, about 90 ms. Deep tones cannot be told apart in less.
/// Has to be a power of 2.
const WINDOW: usize = 4096;
/// Tones from this many hertz on only get the middle of that. It follows quick sounds better.
const SHORTER: [(f32, usize); 2] = [(500., 2048), (2000., 1024)];
/// The tones shown, in hertz. Music has little outside of these.
const LOWEST: f32 = 50.;
const HIGHEST: f32 = 9_000.;
/// How far each band pulls its neighbors along, in bands. Just enough that none sticks out alone.
const SMOOTHING: f32 = 0.6;
/// High tones are quieter by nature. This much evens them out.
const TILT: f32 = 0.8;
/// How fast bands rise, and how much faster they fall with every second.
const RISE: f32 = 30.;
const GRAVITY: f32 = 24.;
/// How fast a louder sound sets the scale, and how fast that is forgotten.
const ADAPT: f32 = 12.;
const FORGET: f32 = 0.35;
/// How much a tone is compared to its own loudest instead of to that of all tones.
const OWN_SCALE: f32 = 0.75;
/// How fast a tone becomes usual, and how much of what is usual no longer raises its band. Without
/// that, songs that are loud all the way through would hardly move.
const GET_USED: f32 = 1.2;
const USUAL: f32 = 0.6;
/// How much higher everything gets in the end, and how many times that at the highest sensitivity.
/// At the lowest it is as many times less.
const GAIN: f32 = 2.4;
const SENSITIVITY: f32 = 3.;
/// How many bands to each side count for the height at the playhead, and how fast that follows
/// them up and down. Slower than they are, or it would twitch.
const AROUND: f32 = 2.;
const GROW: f32 = 12.;
const SHRINK: f32 = 5.;
/// Changes smaller than this do not show, or it would flicker between two pixels.
const SLACK: f32 = 0.06;
/// Quieter than this is silence.
const SILENCE: f32 = 1e-5;

/// How strong the tones are, in bands from the lowest to the highest.
pub struct Spectrum {
    bands: Vec<Band>,
    at_playhead: f32,
    /// The same without the slack.
    near_playhead: f32,
    /// What counts as loud, so that quiet music and a low volume move the wave as much.
    scale: f32,
    updated: Instant,
    sound: Vec<f32>,
}

#[derive(Clone, Copy, Default)]
struct Band {
    height: f32,
    falling: f32,
    /// The loudest this tone was lately, and how loud it usually is.
    peak: f32,
    usual: f32,
}

impl Spectrum {
    pub fn new() -> Self {
        Self {
            bands: Vec::new(),
            at_playhead: 0.,
            near_playhead: 0.,
            scale: 0.,
            updated: Instant::now(),
            sound: vec![0.; WINDOW],
        }
    }

    /// Moves on to what is heard now, in this many bands. The sensitivity and the place of the
    /// playhead are from 0 to 1.
    pub fn update(&mut self, meter: &Meter, count: usize, sensitivity: f32, playhead: f32) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.updated).as_secs_f32().min(0.1);
        self.updated = now;
        meter.listen(now, &mut self.sound);
        let tones = tones(&self.sound, count);
        self.follow(&tones, elapsed, sensitivity);
        self.follow_playhead(playhead, elapsed);
    }

    pub fn is_flat(&self) -> bool {
        self.at_playhead == 0. && self.bands.iter().all(|band| band.height == 0.)
    }

    /// The height at the playhead from 0 to 1, which moves more calmly than the bands there.
    pub fn at_playhead(&self) -> f32 {
        self.at_playhead
    }

    /// The height of each band from 0 to 1.
    pub fn heights(&self) -> Vec<f32> {
        let reach = (SMOOTHING * 3.).ceil() as usize;
        let smooth = |ix: usize| {
            let near = ix.saturating_sub(reach)..(ix + reach + 1).min(self.bands.len());
            let (sum, weights) = near.fold((0., 0.), |(sum, weights), other| {
                let weight = (-0.5 * (ix.abs_diff(other) as f32 / SMOOTHING).powi(2)).exp();
                (sum + weight * self.bands[other].height, weights + weight)
            });
            sum / weights
        };
        (0..self.bands.len()).map(smooth).collect()
    }

    fn follow(&mut self, tones: &[f32], elapsed: f32, sensitivity: f32) {
        let gain = GAIN * SENSITIVITY.powf(sensitivity * 2. - 1.);
        self.bands.resize(tones.len(), Band::default());
        let loudest = tones.iter().copied().fold(0., f32::max);
        self.scale = scaled(self.scale, loudest, elapsed);
        for (band, tone) in self.bands.iter_mut().zip(tones) {
            band.peak = scaled(band.peak, *tone, elapsed);
            band.usual += (tone - band.usual) * (1. - (-GET_USED * elapsed).exp());
            let mut target = 0.;
            if loudest > SILENCE {
                let scale = self.scale + (band.peak - self.scale) * OWN_SCALE;
                let usual = band.usual * USUAL;
                target = ((tone - usual) / (scale - usual).max(scale * 0.2)).clamp(0., 1.);
            }
            // Gets close to 1, but never there, so the loudest parts are not cut off flat.
            let target = (target * gain).tanh();
            if target >= band.height {
                band.height += (target - band.height) * (1. - (-RISE * elapsed).exp());
                band.falling = 0.;
            } else {
                band.falling += GRAVITY * elapsed;
                band.height = (band.height - band.falling * elapsed).max(target);
            }
        }
    }

    /// Moves the height at the playhead, which is at a place from 0 to 1, towards the bands there.
    fn follow_playhead(&mut self, place: f32, elapsed: f32) {
        let middle = place * self.bands.len() as f32 - 0.5;
        let (mut sum, mut weights) = (0., 0.);
        for (ix, band) in self.bands.iter().enumerate() {
            let weight = (1. - (ix as f32 - middle).abs() / (AROUND + 1.)).max(0.);
            sum += weight * band.height;
            weights += weight;
        }
        let there = if weights > 0. { sum / weights } else { 0. };
        let rate = if there > self.near_playhead {
            GROW
        } else {
            SHRINK
        };
        self.near_playhead += (there - self.near_playhead) * (1. - (-rate * elapsed).exp());
        if there == 0. && self.near_playhead < 0.01 {
            self.near_playhead = 0.;
            self.at_playhead = 0.;
        }
        self.at_playhead = self
            .at_playhead
            .clamp(self.near_playhead - SLACK, self.near_playhead + SLACK);
    }
}

/// Follows the loudest sound quickly and forgets it slowly.
fn scaled(scale: f32, sound: f32, elapsed: f32) -> f32 {
    let rate = if scale < SILENCE {
        return sound;
    } else if sound > scale {
        ADAPT
    } else {
        FORGET
    };
    scale + (sound - scale) * (1. - (-rate * elapsed).exp())
}

/// How strong the tones of each band are. They are spaced the way they are heard, by octaves.
fn tones(sound: &[f32], count: usize) -> Vec<f32> {
    if sound.iter().all(|sample| *sample == 0.) {
        return vec![0.; count];
    }
    let long = Tones::new(sound);
    let shorter = SHORTER.map(|(from, window)| {
        let start = (sound.len() - window) / 2;
        (from, Tones::new(&sound[start..start + window]))
    });
    let hertz = |band: usize| LOWEST * (HIGHEST / LOWEST).powf(band as f32 / count as f32);
    (0..count)
        .map(|band| {
            let (from, to) = (hertz(band), hertz(band + 1));
            let tones = shorter.iter().rev().find(|(start, _)| from >= *start);
            let tones = tones.map_or(&long, |(_, tones)| tones);
            tones.strength(from, to) * (from / LOWEST).powf(TILT)
        })
        .collect()
}

/// How strong all the tones in a sound are, evenly spaced.
struct Tones(Vec<f32>);

impl Tones {
    fn new(sound: &[f32]) -> Self {
        let length = sound.len();
        let Waves { fade, turns } = Waves::of(length);
        // Fades in and out, or the edges would sound like clicks.
        let faded = sound.iter().zip(fade);
        let mut parts: Vec<_> = faded.map(|(sample, fade)| (sample * fade, 0.)).collect();
        transform(&mut parts, turns);
        let strengths = parts[..length / 2]
            .iter()
            .map(|(re, im)| re.hypot(*im) * 4. / length as f32);
        Self(strengths.collect())
    }

    /// The strongest tone in this range of hertz.
    fn strength(&self, from: f32, to: f32) -> f32 {
        let at = |ix: usize| self.0.get(ix).copied().unwrap_or(0.);
        let place = |hertz: f32| hertz * (self.0.len() * 2) as f32 / Meter::RATE as f32;
        let (from, to) = (place(from), place(to));
        // Where the range lies between two of the tones, it gets a bit of both.
        let middle = (from + to) / 2.;
        let before = at(middle as usize);
        let between = before + (at(middle as usize + 1) - before) * middle.fract();
        let inside = (from.ceil() as usize..to.ceil() as usize).map(at);
        inside.fold(between, f32::max)
    }
}

/// What the sound is multiplied with, which is the same each time.
struct Waves {
    fade: Vec<f32>,
    /// The sine and cosine of the first half of a turn backwards, in as many steps as half the
    /// values.
    turns: Vec<(f32, f32)>,
}

impl Waves {
    /// Those for this many values, which has to be a power of 2. They are kept from the first time.
    fn of(length: usize) -> &'static Self {
        static KEPT: [OnceLock<Waves>; usize::BITS as usize] =
            [const { OnceLock::new() }; usize::BITS as usize];
        assert!(length.is_power_of_two() && length > 1);
        KEPT[length.ilog2() as usize].get_or_init(|| {
            let turn = |ix: usize| TAU * ix as f32 / length as f32;
            Self {
                fade: (0..length).map(|ix| 0.5 - 0.5 * turn(ix).cos()).collect(),
                turns: (0..length / 2).map(|ix| (-turn(ix)).sin_cos()).collect(),
            }
        })
    }
}

/// The fast Fourier transform, in place, with the `turns` for this many values.
fn transform(values: &mut [(f32, f32)], turns: &[(f32, f32)]) {
    let length = values.len();
    let shift = usize::BITS - length.ilog2();
    for ix in 0..length {
        let other = ix.reverse_bits() >> shift;
        if ix < other {
            values.swap(ix, other);
        }
    }
    let mut half = 1;
    while half < length {
        let turns = turns.iter().step_by(turns.len() / half);
        for block in values.chunks_exact_mut(half * 2) {
            let (left, right) = block.split_at_mut(half);
            for ((a, b), (sin, cos)) in left.iter_mut().zip(right).zip(turns.clone()) {
                let turned = (b.0 * cos - b.1 * sin, b.0 * sin + b.1 * cos);
                *b = (a.0 - turned.0, a.1 - turned.1);
                *a = (a.0 + turned.0, a.1 + turned.1);
            }
        }
        half *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BANDS: usize = 120;

    fn tone(hertz: f32, volume: f32) -> Vec<f32> {
        (0..WINDOW)
            .map(|ix| (TAU * hertz * ix as f32 / Meter::RATE as f32).sin() * volume)
            .collect()
    }

    fn loudest(bands: &[f32]) -> usize {
        let highest = |a: &usize, b: &usize| bands[*a].total_cmp(&bands[*b]);
        (0..bands.len()).max_by(highest).unwrap()
    }

    #[test]
    fn tones_are_found_where_they_belong() {
        for hertz in [80_f32, 440., 5000.] {
            let place = (hertz / LOWEST).ln() / (HIGHEST / LOWEST).ln() * BANDS as f32;
            let found = loudest(&tones(&tone(hertz, 0.5), BANDS));
            assert!(
                (found as f32 - place).abs() < 5.,
                "{hertz}: {found}, not {place}"
            );
        }
    }

    /// The height of a band after so many of 60 pictures a second.
    fn follow(spectrum: &mut Spectrum, tones: &[f32], band: usize, frames: usize) -> f32 {
        (0..frames).for_each(|_| spectrum.follow(tones, 1. / 60., 0.5));
        spectrum.bands[band].height
    }

    #[test]
    fn bands_jump_and_fall_at_any_volume() {
        for volume in [1., 0.01] {
            let mut spectrum = Spectrum::new();
            let sound = tones(&tone(440., volume), BANDS);
            let band = loudest(&sound);
            let silence = [0.; BANDS];
            assert!(follow(&mut spectrum, &sound, band, 6) > 0.7);
            assert!(follow(&mut spectrum, &silence, band, 3) > 0.5);
            assert_eq!(follow(&mut spectrum, &silence, band, 40), 0.);
            assert!(spectrum.is_flat());
        }
    }

    #[test]
    fn a_beat_stands_out_from_a_steady_sound() {
        let mut spectrum = Spectrum::new();
        let steady = tones(&tone(440., 0.4), BANDS);
        let beat = tones(&tone(440., 1.), BANDS);
        let band = loudest(&beat);
        follow(&mut spectrum, &beat, band, 6);
        let before = follow(&mut spectrum, &steady, band, 60);
        let after = follow(&mut spectrum, &beat, band, 6);
        assert!(after - before > 0.3, "from {before} to {after}");
    }

    #[test]
    fn a_higher_sensitivity_raises_the_bands() {
        let steady = tones(&tone(440., 0.5), BANDS);
        let band = loudest(&steady);
        let heights = [0., 0.5, 1.].map(|sensitivity| {
            let mut spectrum = Spectrum::new();
            (0..60).for_each(|_| spectrum.follow(&steady, 1. / 60., sensitivity));
            spectrum.bands[band].height
        });
        assert!(
            heights.is_sorted_by(|low, high| *low + 0.01 < *high),
            "{heights:?}"
        );
        assert!(heights[0] > 0.2);
    }

    #[test]
    fn the_playhead_only_follows_the_bands_around_it() {
        let mut spectrum = Spectrum::new();
        spectrum.bands = vec![Band::default(); 100];
        for band in &mut spectrum.bands[70..80] {
            band.height = 1.;
        }
        let mut after = |place: f32, frames: usize| {
            (0..frames).for_each(|_| spectrum.follow_playhead(place, 1. / 60.));
            spectrum.at_playhead()
        };
        assert_eq!(after(0.2, 60), 0.);
        assert!((0.1..0.5).contains(&after(0.75, 2)));
        assert!(after(0.75, 60) > 0.9);
        assert_eq!(after(0.2, 90), 0.);
        // Neither end is a problem.
        assert_eq!(after(0., 1) + after(1., 1), 0.);
    }

    #[test]
    fn neighbors_only_follow_a_little() {
        let mut spectrum = Spectrum::new();
        spectrum.bands = vec![Band::default(); 9];
        spectrum.bands[4].height = 1.;
        let heights = spectrum.heights();
        assert!(heights[4] > 0.6 && heights[3] < 0.3 && heights[2] < 0.01);
        assert_eq!(heights[3], heights[5]);
    }
}
