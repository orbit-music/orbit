//! How loud each volume is.
//!
//! Ears do not hear the size of a sound wave, but how many times larger it is than another one. About
//! 10 decibels less sound half as loud. So half the volume is 10 decibels less, a quarter is 20, and
//! each step of a slider sounds like the same change.

use std::sync::{
    Arc,
    atomic::{AtomicU16, Ordering},
};

use librespot_core::Error;
use librespot_playback::mixer::{Mixer, MixerConfig, VolumeGetter};

/// Halving the volume this often divides the wave by the square root of 10, which is 10 decibels.
const CURVE: f32 = std::f32::consts::LOG2_10 / 2.;

/// How much larger or smaller the sound wave is at this volume. Both are from 0 to 1.
pub fn gain(volume: f32) -> f32 {
    volume.clamp(0., 1.).powf(CURVE)
}

/// Turns a volume from Orbit 0.2 or older into the one that is as loud now. Back then, half the volume
/// was 30 decibels less, which can hardly be heard.
pub fn from_steep(volume: f32) -> f32 {
    if volume <= 0. {
        return 0.;
    }
    let gain = 10_f32.powf(3. * (volume.min(1.) - 1.));
    (gain.powf(1. / CURVE) * 100.).round() / 100.
}

/// The volume that the person and their other devices choose.
pub struct Volume(Arc<AtomicU16>);

impl Mixer for Volume {
    fn open(_: MixerConfig) -> Result<Self, Error> {
        Ok(Self(Arc::default()))
    }

    fn volume(&self) -> u16 {
        self.0.load(Ordering::Relaxed)
    }

    fn set_volume(&self, volume: u16) {
        self.0.store(volume, Ordering::Relaxed);
    }

    fn get_soft_volume(&self) -> Box<dyn VolumeGetter + Send> {
        Box::new(Gain(self.0.clone()))
    }
}

struct Gain(Arc<AtomicU16>);

impl VolumeGetter for Gain {
    fn attenuation_factor(&self) -> f64 {
        let volume = f32::from(self.0.load(Ordering::Relaxed)) / f32::from(u16::MAX);
        f64::from(gain(volume))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decibels(gain: f32) -> f32 {
        20. * gain.log10()
    }

    #[test]
    fn half_the_volume_sounds_half_as_loud() {
        assert_eq!(gain(0.), 0.);
        assert_eq!(gain(1.), 1.);
        assert!((decibels(gain(0.5)) + 10.).abs() < 0.01);
        assert!((decibels(gain(0.25)) + 20.).abs() < 0.01);
    }

    #[test]
    fn what_was_chosen_is_what_is_heard() {
        let volume = Volume::open(MixerConfig::default()).unwrap();
        let heard = volume.get_soft_volume();
        assert_eq!(heard.attenuation_factor(), 0.);
        volume.set_volume(u16::MAX);
        assert_eq!(volume.volume(), u16::MAX);
        assert_eq!(heard.attenuation_factor(), 1.);
    }

    #[test]
    fn an_old_volume_stays_as_loud() {
        assert_eq!(from_steep(0.), 0.);
        assert_eq!(from_steep(1.), 1.);
        for old in [0.5, 0.6, 0.8, 0.95] {
            let was = 60. * (old - 1.);
            assert!((decibels(gain(from_steep(old))) - was).abs() < 1., "{old}");
        }
    }
}
