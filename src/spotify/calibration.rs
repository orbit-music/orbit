//! Measures how long sound takes to come out of each linked speaker.
//!
//! They are linked already, as a Bluetooth speaker has another delay each time that it is opened. They
//! play a chime one after another, and a microphone hears when each of them arrives. What it hears
//! stays in memory, and only until the measuring is over.

use std::{
    f64::consts::TAU,
    ops::Range,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use rodio::cpal::{
    self, Device, FromSample, SampleFormat, SizedSample, Stream, StreamInstant,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

#[cfg(target_os = "macos")]
use super::mac_audio;
use super::{
    link::{Group, between},
    outputs,
};

/// How many moments a second has for comparing sounds. The chimes have nothing that needs more.
const RATE: f64 = 8_000.;
/// The notes of the chime that is measured: when each one starts, in seconds, and its pitch.
const NOTES: [(f64, f64); 2] = [(0., 293.7), (0.2795, 440.)];
/// How loud the overtones of a note are next to it, beginning with the note itself.
const OVERTONES: [f64; 3] = [1., 0.1, 0.028];
/// How long a note takes to fade to about a third, in seconds.
const FADE: f64 = 0.09;
/// How long to listen for the last one, in seconds. Bluetooth can take half a second.
const LISTEN: f64 = 0.8;
/// How much more is needed after that to tell what it was, in seconds.
const MORE: f64 = 0.15;
/// How long before a sound to begin listening, in seconds. Computers are not exact about when they
/// play and hear.
const EARLY: f64 = 0.05;
/// How much is compared before and after a note starts, in seconds: to find the chime in the noise of a
/// room, and then to tell exactly when it was.
const WIDE_EDGE: f64 = 0.016;
const EDGE: f64 = 0.009;
/// How far apart, in seconds, what was heard of the notes may be.
const AGREE: f64 = 0.008;
/// The walls of a room send sounds back for about this long, in seconds.
const ECHOES: f64 = 0.13;
/// How much clearer than anything else the start has to be.
const CLEAR: f32 = 2.;
/// How much, in seconds, the times that the microphone tells may move during one measurement.
const LOST: f64 = 0.001;
/// Bluetooth speakers wake up slowly, and miss what comes before that.
const WAKE_UP: Duration = Duration::from_millis(900);
/// How loud they are, first and when they were not heard.
const LOUDNESS: [f32; 2] = [0.5, 0.9];
/// How much of what was heard has to be the chime, from 0 to 1.
const ALIKE: f32 = 0.13;

/// Why nothing could be measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NoMicrophone,
    /// The person or the system does not allow it.
    NotAllowed,
    /// It was to stop early.
    Stopped,
}

/// How the calibration of a speaker went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    /// The sound took this many milliseconds.
    After(f32),
    /// Its volume is at zero.
    Muted,
    /// The microphone does not hear it, such as headphones.
    Not,
}

/// Measures the delays of these speakers and has them play in time. Those that were not heard go by
/// what they say about themselves. Calls `on_step` with the number of the speaker whose turn it is and
/// which ones were heard so far, and stops without changing anything if that returns `false`.
///
/// This takes about two seconds for each, and makes sounds. The first time, it also waits until the
/// person allowed the microphone.
pub fn calibrate(
    group: &Group,
    mut on_step: impl FnMut(usize, &[bool]) -> bool,
) -> Result<Vec<Heard>, Problem> {
    #[cfg(target_os = "macos")]
    if !mac_audio::may_listen() {
        return Err(Problem::NotAllowed);
    }
    let microphone = microphone().ok_or(Problem::NoMicrophone)?;
    let heard = Arc::new(Mutex::new(Recording::default()));
    let _listening = record(&microphone, heard.clone()).map_err(|error| {
        log::warn!("Could not use the microphone: {error}");
        Problem::NotAllowed
    })?;
    let _awake = group.keep_awake();
    thread::sleep(WAKE_UP);
    let members = group.members();
    let mut delays = vec![None; members.len()];
    let mut is_muted = vec![false; members.len()];
    let mut step = |turn: usize, delays: &[Option<f64>]| {
        let heard: Vec<_> = delays.iter().map(Option::is_some).collect();
        let goes_on = on_step(turn, &heard);
        goes_on.then_some(()).ok_or(Problem::Stopped)
    };
    for (ix, member) in members.iter().enumerate() {
        step(ix, &delays)?;
        is_muted[ix] = outputs::is_muted(&member.name);
        if !member.is_connected || is_muted[ix] {
            continue;
        }
        for loudness in LOUDNESS {
            step(ix, &delays)?;
            let begins = group.ring(ix, Chime::On, loudness);
            delays[ix] = begins.and_then(|begins| measure(begins, &heard));
            if delays[ix].is_some() {
                break;
            }
        }
    }
    step(members.len(), &delays)?;
    if delays.iter().all(Option::is_none) && lock(&heard).is_silent() {
        return Err(Problem::NotAllowed);
    }
    let reported: Vec<_> = (members.iter())
        .map(|member| outputs::reported_delay(&member.name))
        .collect();
    let delays = level(&delays, &reported);
    group.set_delays(&delays);
    let heard = delays.into_iter().zip(is_muted);
    let heard = heard.map(|(delay, is_muted)| match delay {
        Some(delay) => Heard::After(delay),
        None if is_muted => Heard::Muted,
        None => Heard::Not,
    });
    Ok(heard.collect())
}

/// After how many seconds the chime that begins now was heard.
fn measure(begins: StreamInstant, heard: &Mutex<Recording>) -> Option<f64> {
    let begins = begins.sub(Duration::from_secs_f64(EARLY))?;
    let length = EARLY + NOTES[1].0 + LISTEN;
    let started = Instant::now();
    let patience = Duration::from_secs_f64(length + 1.);
    while !lock(heard).reaches(begins, length) {
        if started.elapsed() > patience {
            return None;
        }
        thread::sleep(Duration::from_millis(10));
    }
    // The microphone has to wait while this is locked, and would miss something.
    let heard = lock(heard).part(begins, length)?;
    let sound = heard.after(begins, length)?;
    Some(find(&sound)? - EARLY)
}

/// What was measured also has the time that the microphone takes, which is the same for all. That is
/// taken away, so that it can be compared to what the other speakers say about themselves.
fn level(measured: &[Option<f64>], reported: &[f32]) -> Vec<Option<f32>> {
    let extra = measured.iter().zip(reported);
    let extra = extra
        .filter_map(|(measured, reported)| Some((*measured)? * 1000. - f64::from(*reported)))
        .fold(f64::INFINITY, f64::min);
    let own = |measured: &f64| ((measured * 1000. - extra).max(0.) * 10.).round() as f32 / 10.;
    measured
        .iter()
        .map(|measured| measured.as_ref().map(own))
        .collect()
}

/// One that is not part of Bluetooth headphones, as those sound like a phone call while it is used.
fn microphone() -> Option<Device> {
    let host = cpal::default_host();
    let all: Vec<_> = (host.input_devices().ok()?)
        .filter_map(|device| Some((device.name().ok()?, device)))
        .collect();
    #[cfg(target_os = "macos")]
    let own = mac_audio::own_microphones();
    #[cfg(not(target_os = "macos"))]
    let own: Vec<String> = Vec::new();
    let speakers = outputs::outputs();
    let default = host.default_input_device().and_then(|it| it.name().ok());
    let is_free = |name: &String| !speakers.contains(name);
    let name = (all.iter().map(|(name, _)| name))
        .filter(|name| own.contains(name) || is_free(name))
        .max_by_key(|name| (own.contains(name), default.as_ref() == Some(name)))?
        .clone();
    let (_, device) = all.into_iter().find(|(other, _)| *other == name)?;
    log::info!("Listening with {name}");
    Some(device)
}

/// What linked speakers play for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chime {
    /// Goes up. The calibration measures with it.
    On,
    /// Goes down.
    Off,
}

impl Chime {
    const RATE: f64 = 48_000.;
    /// What comes before the samples in the files.
    const HEADER: usize = 44;

    /// One channel with 16 bits for each sample.
    fn samples(self) -> &'static [[u8; 2]] {
        let file: &[u8] = match self {
            Self::On => include_bytes!("../../assets/sounds/link.wav"),
            Self::Off => include_bytes!("../../assets/sounds/link-off.wav"),
        };
        file[Self::HEADER..].as_chunks().0
    }

    /// In seconds.
    pub fn length(self) -> f64 {
        self.samples().len() as f64 / Self::RATE
    }

    /// This many seconds after it began.
    pub fn at(self, time: f64) -> f32 {
        if time < 0. {
            return 0.;
        }
        let samples = self.samples();
        let sample = |ix: usize| {
            samples
                .get(ix)
                .map_or(0., |it| i16::from_le_bytes(*it).into())
        };
        let at = time * Self::RATE;
        let (before, after): (f32, f32) = (sample(at as usize), sample(at as usize + 1));
        (before + (after - before) * at.fract() as f32) / 32_768.
    }
}

/// What the microphone heard.
#[derive(Default)]
struct Recording {
    samples: Vec<f32>,
    rate: f64,
    /// All times are in seconds after this one.
    begins: Option<StreamInstant>,
    /// The time of each piece that arrived, and the number of its first sample.
    pieces: Vec<(f64, usize)>,
}

impl Recording {
    fn add(&mut self, time: StreamInstant, rate: u32, samples: impl Iterator<Item = f32>) {
        self.rate = f64::from(rate);
        let begins = *self.begins.get_or_insert(time);
        self.pieces
            .push((between(begins, time), self.samples.len()));
        self.samples.extend(samples);
    }

    /// Whether this many seconds after that time arrived, and what is needed after them.
    fn reaches(&self, time: StreamInstant, seconds: f64) -> bool {
        let (Some(begins), Some((last, _))) = (self.begins, self.pieces.last()) else {
            return false;
        };
        *last > between(begins, time) + seconds + MORE + 0.05
    }

    /// Only what was heard around these seconds after that time. It is missing if the microphone
    /// lost something meanwhile, as nothing could be measured then.
    fn part(&self, time: StreamInstant, seconds: f64) -> Option<Self> {
        let from = between(self.begins?, time);
        let to = from + seconds + MORE;
        let first = self.pieces.partition_point(|(time, _)| *time < from - 0.05);
        let last = self.pieces.partition_point(|(time, _)| *time < to + 0.05);
        let pieces = &self.pieces[first..last];
        let end = self
            .pieces
            .get(last)
            .map_or(self.samples.len(), |(_, ix)| *ix);
        let (_, start) = *pieces.first()?;
        let part = Self {
            samples: self.samples[start..end].to_vec(),
            rate: self.rate,
            begins: self.begins,
            pieces: pieces
                .iter()
                .map(|(time, ix)| (*time, ix - start))
                .collect(),
        };
        let few = pieces.len().min(9);
        let lost = part.offset(pieces.len() - few..pieces.len()) - part.offset(0..few);
        if lost.abs() > LOST {
            log::info!("The microphone lost {:.1} ms", lost * 1000.);
            return None;
        }
        Some(part)
    }

    /// When the first sample was heard, according to these pieces. Computers tell the time of each a
    /// bit too early or late, so this is the middle one.
    fn offset(&self, pieces: Range<usize>) -> f64 {
        let guesses = self.pieces[pieces].iter();
        let mut guesses: Vec<_> = guesses
            .map(|(time, ix)| time - *ix as f64 / self.rate)
            .collect();
        guesses.sort_by(f64::total_cmp);
        guesses.get(guesses.len() / 2).copied().unwrap_or(0.)
    }

    /// What was heard in this many seconds after that time, and a bit more.
    fn after(&self, time: StreamInstant, seconds: f64) -> Option<Vec<f32>> {
        let offset = self.offset(0..self.pieces.len());
        let first = (between(self.begins?, time) - offset) * self.rate;
        let step = self.rate / RATE;
        // A bit of a blur keeps out what is too high to compare.
        let blur = (step.round() as i64).max(1);
        let sample = |at: i64| {
            let at = usize::try_from(at).ok();
            at.and_then(|at| self.samples.get(at))
                .copied()
                .unwrap_or(0.)
        };
        let count = ((seconds + MORE) * RATE) as usize;
        let sound = (0..count).map(|ix| {
            let at = first + ix as f64 * step;
            let around = -(blur / 2)..blur - blur / 2;
            let sum: f64 = around
                .map(|away| {
                    let at = at + away as f64 + if blur % 2 == 0 { 0.5 } else { 0. };
                    let (whole, part) = (at.floor() as i64, at.fract());
                    let (near, far) = (sample(whole), sample(whole + 1));
                    f64::from(near) * (1. - part) + f64::from(far) * part
                })
                .sum();
            (sum / blur as f64) as f32
        });
        Some(sound.collect())
    }

    /// A Mac gives silence to apps that may not listen. A real microphone always has some noise.
    fn is_silent(&self) -> bool {
        self.samples.iter().all(|sample| *sample == 0.)
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn record(
    device: &Device,
    into: Arc<Mutex<Recording>>,
) -> Result<Stream, Box<dyn std::error::Error>> {
    let usual = device.default_input_config()?;
    let stream = match usual.sample_format() {
        SampleFormat::I16 => record_as::<i16>(device, &usual.config(), into),
        SampleFormat::I32 => record_as::<i32>(device, &usual.config(), into),
        _ => record_as::<f32>(device, &usual.config(), into),
    }?;
    stream.play()?;
    Ok(stream)
}

fn record_as<T: SizedSample>(
    device: &Device,
    config: &cpal::StreamConfig,
    into: Arc<Mutex<Recording>>,
) -> Result<Stream, cpal::BuildStreamError>
where
    f32: FromSample<T>,
{
    let (channels, rate) = (usize::from(config.channels), config.sample_rate.0);
    device.build_input_stream(
        config,
        move |sound: &[T], info: &cpal::InputCallbackInfo| {
            let sound = sound.chunks_exact(channels);
            let first = sound.map(|moment| f32::from_sample_(moment[0]));
            lock(&into).add(info.timestamp().capture, rate, first);
        },
        |error| log::warn!("The microphone has a problem: {error}"),
        None,
    )
}

/// After how many seconds the chime begins in this sound, if it is there.
///
/// A note sounds the same all the time that it rings, so only its start tells when it was. The walls of
/// a room send it back, sometimes louder than it came from the speaker. What arrives first counts.
fn find(sound: &[f32]) -> Option<f64> {
    let most = around(EARLY + LISTEN);
    let both = both_start(sound, 0..most, WIDE_EDGE).0;
    let best = (0..most).max_by(|a, b| both[*a].total_cmp(&both[*b]))?;
    let other = (both.iter().enumerate())
        .filter(|(ix, _)| ix + around(0.03) < best || *ix > best + around(ECHOES))
        .map(|(_, start)| *start)
        .fold(0., f32::max);
    let clear = both[best] / other.max(1e-9);
    // Now only around there, but more exactly.
    let from = best.saturating_sub(around(0.03));
    let (near, each) = both_start(sound, from..best + around(0.012), EDGE);
    let rise = |starts: &[f32]| {
        let tops = (best - from).saturating_sub(around(0.012))..starts.len();
        let top = tops.max_by(|a, b| starts[*a].total_cmp(&starts[*b]))?;
        Some(from as f64 / RATE + rise(starts, top))
    };
    let first = rise(&near)?;
    let agree = (each.iter()).all(|it| rise(it).is_some_and(|it| (it - first).abs() < AGREE));
    let alike = NOTES
        .map(|(begins, pitch)| alike(sound, best + around(begins), pitch))
        .into_iter()
        .fold(1., f32::min);
    log::debug!("Heard after {first:.4} s, {alike:.2} alike, {clear:.1} times as clear, {agree}");
    (alike >= ALIKE && agree && clear >= CLEAR).then_some(first)
}

/// How much each of these moments looks like the start of the chime, and like the start of each note
/// if the chime began then. Something else may sound like one of them, but not like both of them at the
/// right times.
fn both_start(sound: &[f32], moments: Range<usize>, edge: f64) -> (Vec<f32>, [Vec<f32>; 2]) {
    let each = NOTES.map(|(begins, pitch)| {
        let begins = around(begins);
        starts(
            sound,
            moments.start + begins..moments.end + begins,
            pitch,
            edge,
        )
    });
    let pairs = each[0].iter().zip(&each[1]);
    let both = pairs.map(|(first, second)| (first * second).sqrt());
    (both.collect(), each)
}

/// How much each of these moments looks like the start of this note: by what comes after it that did
/// not ring before.
fn starts(sound: &[f32], moments: Range<usize>, pitch: f64, edge: f64) -> Vec<f32> {
    let edge = around(edge);
    let mut starts = vec![0.; moments.len()];
    for (ix, loudness) in OVERTONES.iter().enumerate() {
        let turn = TAU * pitch * (ix + 1) as f64 / RATE;
        let shape: Vec<_> = (0..2 * edge)
            .map(|ix| {
                let hill = (TAU / 2. * (ix as f64 + 0.5) / edge as f64).sin().powi(2);
                let size = if ix < edge { -hill } else { hill } * loudness;
                let (sin, cos) = (turn * (ix as f64 - edge as f64)).sin_cos();
                ((size * cos) as f32, (size * sin) as f32)
            })
            .collect();
        for (start, moment) in starts.iter_mut().zip(moments.clone()) {
            // Before the recording, there is nothing to compare to.
            if let Some(first) = moment.checked_sub(edge) {
                *start += against(sound, first, &shape);
            }
        }
    }
    starts
}

/// How much of the sound after this moment is this note, from 0 to 1.
fn alike(sound: &[f32], moment: usize, pitch: f64) -> f32 {
    let count = around(0.12);
    let mut power = 0.;
    for ix in 0..OVERTONES.len() {
        let turn = TAU * pitch * (ix + 1) as f64 / RATE;
        let shape: Vec<_> = (0..count)
            .map(|ix| {
                let size = (-(ix as f64) / RATE / FADE).exp();
                let (sin, cos) = (turn * ix as f64).sin_cos();
                ((size * cos) as f32, (size * sin) as f32)
            })
            .collect();
        let own: f32 = shape.iter().map(|(cos, sin)| cos * cos + sin * sin).sum();
        power += against(sound, moment, &shape).powi(2) / (own / 2.);
    }
    let heard = sound.iter().skip(moment).take(count);
    let all: f32 = heard.map(|sample| sample * sample).sum();
    (power / all.max(1e-12)).sqrt()
}

/// How much of this shape is in the sound from this moment on, no matter how far its waves moved.
fn against(sound: &[f32], first: usize, shape: &[(f32, f32)]) -> f32 {
    let heard = sound.get(first..).unwrap_or_default();
    let (mut a, mut b) = (0., 0.);
    for (heard, (cos, sin)) in heard.iter().zip(shape) {
        a += heard * cos;
        b += heard * sin;
    }
    a.hypot(b)
}

/// How many moments this many seconds are.
fn around(seconds: f64) -> usize {
    (seconds * RATE).round() as usize
}

/// When it began to rise to this top, in seconds. Echoes make the top later, but not this.
fn rise(starts: &[f32], top: usize) -> f64 {
    let line = starts[top] * 0.3;
    let Some(before) = starts[..top].iter().rposition(|start| *start < line) else {
        return top as f64 / RATE;
    };
    let (low, high) = (starts[before], starts[before + 1]);
    (before as f64 + f64::from((line - low) / (high - low))) / RATE
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A room in which the sound arrives after so many seconds, with echoes and noise.
    fn room(arrives: f64, loudness: f32, echo: f32, noise: f32) -> Vec<f32> {
        let mut seed = 7_u32;
        let count = ((EARLY + NOTES[1].0 + LISTEN + MORE) * RATE) as usize;
        (0..count)
            .map(|ix| {
                let time = ix as f64 / RATE - arrives;
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let random = (seed >> 8) as f32 / (1 << 23) as f32 - 1.;
                let echoes = [(0.0047, 1.), (0.0113, 0.8), (0.027, 0.5), (0.06, 0.3)];
                let back = echoes.map(|(late, part)| Chime::On.at(time - late) * part * echo);
                (Chime::On.at(time) + back.iter().sum::<f32>()) * loudness + random * noise
            })
            .collect()
    }

    #[test]
    fn the_sound_is_found_in_a_room() {
        for (loudness, echo, noise) in [
            (0.3, 0., 0.001),
            (0.05, 0.6, 0.01),
            (0.04, 0.9, 0.02),
            (0.05, 1.2, 0.02),
        ] {
            for arrives in [0.0213, 0.12345, 0.18507, 0.5] {
                let sound = room(arrives, loudness, echo, noise);
                let found = find(&sound).expect("it can be heard");
                let off = (found - arrives).abs() * 1000.;
                assert!(off < 2., "{off} ms off at {loudness}, {echo}, {noise}");
            }
        }
    }

    #[test]
    fn a_microphone_that_lost_something_still_tells_the_right_time() {
        let sound = |time: f64| Chime::On.at(time - 6.) * 0.1;
        let (rate, count) = (48_000_u32, 512);
        let mut recording = Recording::default();
        for piece in 0..900_u32 {
            // Three times, a few pieces do not arrive before the sound.
            if [100, 101, 230, 231, 232, 400].contains(&piece) {
                continue;
            }
            let time = f64::from(piece * count) / f64::from(rate);
            let samples = (0..count).map(|ix| sound(time + f64::from(ix) / f64::from(rate)));
            let begins = StreamInstant::new(50, 0);
            let time = begins.add(Duration::from_secs_f64(time)).unwrap();
            recording.add(time, rate, samples);
        }
        let begins = StreamInstant::new(55, 870_000_000);
        let length = NOTES[1].0 + LISTEN;
        assert!(recording.reaches(begins, length));
        let part = recording.part(begins, length).expect("nothing was lost");
        let found = find(&part.after(begins, length).unwrap()).unwrap();
        // It is always found a bit too early, which is the same for all speakers.
        assert!((found - 0.13).abs() < 0.002, "{found}");
        // Here, some of it is.
        let begins = StreamInstant::new(54, 0);
        assert!(recording.part(begins, 1.).is_none());
    }

    #[test]
    fn noise_is_not_mistaken_for_it() {
        assert_eq!(find(&room(5., 1., 0., 0.2)), None);
        assert_eq!(find(&vec![0.; 12_000]), None);
    }

    #[test]
    fn one_note_is_not_mistaken_for_the_chime() {
        for pitch in [293.7, 440.] {
            let note = |ix: usize| {
                let time = ix as f64 / RATE - 0.3;
                let size = if time < 0. { 0. } else { (-time / FADE).exp() };
                ((TAU * pitch * time).sin() * size) as f32
            };
            assert_eq!(find(&(0..12_000).map(note).collect::<Vec<_>>()), None);
        }
    }

    #[test]
    fn the_chimes_are_whole() {
        for chime in [Chime::On, Chime::Off] {
            let loudest = (0..2000)
                .map(|ix| chime.at(f64::from(ix) / 1000.).abs())
                .fold(0., f32::max);
            assert!((0.5..=1.).contains(&loudest), "{loudest}");
            assert!((0.9..1.5).contains(&chime.length()));
            assert!(chime.at(0.).abs() < 0.02 && chime.at(chime.length() - 0.001).abs() < 0.001);
            assert_eq!(chime.at(-1.), 0.);
            assert_eq!(chime.at(100.), 0.);
        }
    }

    #[test]
    fn the_time_of_the_microphone_is_taken_away() {
        // The microphone takes 40 ms, and the second one is 30 ms slower than it says.
        let measured = [Some(0.062), Some(0.193), None];
        let own = level(&measured, &[22., 123., 185.]);
        assert_eq!(own, [Some(22.), Some(153.), None]);
        assert_eq!(level(&[None, None], &[1., 2.]), [None, None]);
    }
}
