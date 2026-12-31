//! Plays sound on the computer's audio device, and goes silent at once when it is paused.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use librespot_playback::{
    NUM_CHANNELS, SAMPLE_RATE,
    audio_backend::{Sink, SinkError, SinkResult},
    convert::Converter,
    decoder::AudioPacket,
    mixer::VolumeGetter,
};
use rodio::{
    OutputStream, OutputStreamBuilder, Source,
    cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
    },
};

use super::{
    equalizer::{self, Equalizer},
    meter::Meter,
};

const CHANNELS: usize = NUM_CHANNELS as usize;
/// How many samples wait to be played, half a second. That much may go wrong without a gap.
const AHEAD: usize = SAMPLE_RATE as usize * CHANNELS / 2;
/// How much louder or quieter each moment is at a pause or a new volume. Changing within one would
/// click.
const FADE: f32 = 1. / (SAMPLE_RATE as f32 * 0.008);
/// The device asks for sound every few milliseconds, unless it is gone.
const FADE_PATIENCE: Duration = Duration::from_millis(60);
const END_PATIENCE: Duration = Duration::from_secs(1);
/// How many samples the device takes at once, about a millisecond.
const PIECE: usize = 64 * CHANNELS;

/// The sound between the player and the device. Clones are the same one.
#[derive(Clone)]
pub struct Line(Arc<Mutex<Waiting>>);

struct Waiting {
    /// As loud as they are in the song.
    samples: VecDeque<f32>,
    equalizer: Equalizer,
    volume: Box<dyn VolumeGetter + Send>,
    /// The volume right now, which follows the chosen one without a click.
    loudness: f32,
    /// Whether the device is to play them.
    flows: bool,
    /// How loud it is while fading, from 0 to 1.
    level: f32,
    /// Whether the player is stopped, and these samples are what a pause kept from being heard.
    kept: bool,
    /// Whether the song is over, so that the rest of it has to be heard.
    ended: bool,
    /// How much of the song was left to play at the last pause.
    behind: Duration,
}

impl Line {
    /// The volume is applied at the very end, so that changing it is heard at once.
    pub fn new(volume: Box<dyn VolumeGetter + Send>) -> Self {
        Self(Arc::new(Mutex::new(Waiting {
            samples: VecDeque::new(),
            equalizer: Equalizer::new(),
            volume,
            loudness: 0.,
            flows: false,
            level: 0.,
            kept: false,
            ended: false,
            behind: Duration::ZERO,
        })))
    }

    /// The song came to its end, so what is left of it still plays.
    pub fn end(&self) {
        self.lock().ended = true;
    }

    /// What a pause kept is not going to be played, as something else comes next.
    pub fn forget(&self) {
        let mut waiting = self.lock();
        waiting.behind = Duration::ZERO;
        if waiting.kept {
            waiting.samples.clear();
        }
    }

    /// How far what is heard is behind the player's position after a pause.
    pub fn behind(&self) -> Duration {
        self.lock().behind
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Fills the piece with what is heard next, which is silence if there is nothing.
    fn play(&self, piece: &mut [f32]) {
        let mut waiting = self.lock();
        let waiting = &mut *waiting;
        waiting.equalizer.follow(equalizer::chosen());
        let volume = waiting.volume.attenuation_factor() as f32;
        for moment in piece.as_chunks_mut::<CHANNELS>().0 {
            let change = if waiting.flows { FADE } else { -FADE };
            waiting.level = (waiting.level + change).clamp(0., 1.);
            waiting.loudness += (volume - waiting.loudness).clamp(-FADE, FADE);
            let (level, loudness) = (waiting.level, waiting.loudness);
            if level == 0. {
                // What is not heard stays for later.
                *moment = [0.; CHANNELS];
                continue;
            }
            *moment = std::array::from_fn(|_| waiting.samples.pop_front().unwrap_or(0.));
            waiting.equalizer.shape(moment);
            *moment = moment.map(|sample| sample * level * loudness);
            waiting.equalizer.hold(moment);
        }
    }

    /// Waits until this is the case, but not forever.
    fn wait(&self, patience: Duration, done: impl Fn(&Waiting) -> bool) {
        let start = Instant::now();
        while !done(&self.lock()) && start.elapsed() < patience {
            thread::sleep(Duration::from_millis(2));
        }
    }
}

/// The device's end of the line.
struct Tap {
    line: Line,
    piece: [f32; PIECE],
    next: usize,
}

impl Iterator for Tap {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.next == PIECE {
            self.line.play(&mut self.piece);
            self.next = 0;
        }
        self.next += 1;
        Some(self.piece[self.next - 1])
    }
}

impl Source for Tap {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> rodio::ChannelCount {
        NUM_CHANNELS.into()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        SAMPLE_RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// The player's end of the line.
pub struct Output {
    line: Line,
    meter: Meter,
    /// Only open while playing. So each start picks up the current device, and a paused player lets
    /// the computer sleep.
    device: Option<OutputStream>,
}

impl Output {
    pub fn new(line: Line, meter: Meter) -> Self {
        Self {
            line,
            meter,
            device: None,
        }
    }

    /// Lets the sound flow, beginning with what the last pause kept.
    fn flow(&mut self) {
        let mut waiting = self.line.lock();
        waiting.loudness = waiting.volume.attenuation_factor() as f32;
        waiting.level = if waiting.samples.is_empty() { 1. } else { 0. };
        waiting.flows = true;
        waiting.kept = false;
        waiting.ended = false;
        let kept: Vec<f64> = waiting.samples.iter().map(|&s| f64::from(s)).collect();
        drop(waiting);
        self.meter.add(Instant::now(), &kept);
    }

    /// Goes silent and keeps what was not heard, unless the song is over.
    fn halt(&mut self) {
        self.line.lock().flows = false;
        self.line.wait(FADE_PATIENCE, |waiting| {
            waiting.level == 0. || waiting.ended
        });
        let mut waiting = self.line.lock();
        if waiting.ended {
            waiting.flows = true;
            drop(waiting);
            self.line
                .wait(END_PATIENCE, |waiting| waiting.samples.is_empty());
            waiting = self.line.lock();
            waiting.flows = false;
            waiting.samples.clear();
        }
        waiting.kept = true;
        let left = waiting.samples.len() / CHANNELS;
        waiting.behind = Duration::from_secs_f64(left as f64 / f64::from(SAMPLE_RATE));
        drop(waiting);
        self.meter.cut(Instant::now());
    }
}

impl Sink for Output {
    fn start(&mut self) -> SinkResult<()> {
        if self.device.is_none() {
            self.device = Some(open(self.line.clone())?);
            self.flow();
        }
        Ok(())
    }

    fn stop(&mut self) -> SinkResult<()> {
        if self.device.is_some() {
            self.halt();
            self.device = None;
        }
        Ok(())
    }

    fn write(&mut self, packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        if self.device.is_none() {
            return Err(SinkError::NotConnected("the output is not open".into()));
        }
        let samples = packet
            .samples()
            .map_err(|error| SinkError::OnWrite(error.to_string()))?;
        self.meter.add(Instant::now(), samples);
        let mut waiting = self.line.lock();
        waiting.ended = false;
        waiting.samples.extend(converter.f64_to_f32(samples));
        drop(waiting);
        while self.line.lock().samples.len() > AHEAD {
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
}

/// Opens the current device and has it play the line.
fn open(line: Line) -> SinkResult<OutputStream> {
    let refused = |error: String| SinkError::ConnectionRefused(error);
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| refused("there is no audio device".into()))?;
    let usual = device
        .default_output_config()
        .map_err(|error| refused(error.to_string()))?;
    // Preferably without converting anything, then at the device's rate, then however it likes.
    let config = device
        .supported_output_configs()
        .map_err(|error| refused(error.to_string()))?
        .find(|config| config.channels() == u16::from(NUM_CHANNELS))
        .and_then(|config| {
            config
                .try_with_sample_rate(cpal::SampleRate(SAMPLE_RATE))
                .or_else(|| config.try_with_sample_rate(usual.sample_rate()))
        })
        .unwrap_or(usual);
    let mut stream = OutputStreamBuilder::default()
        .with_device(device.clone())
        .with_config(&config.config())
        .with_sample_format(cpal::SampleFormat::F32)
        .open_stream()
        .or_else(|error| {
            log::warn!("Falling back to the audio device's own format: {error}");
            OutputStreamBuilder::from_device(device)?.open_stream_or_fallback()
        })
        .map_err(|error| refused(error.to_string()))?;
    stream.log_on_drop(false);
    stream.mixer().add(Tap {
        line,
        piece: [0.; PIECE],
        next: PIECE,
    });
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Volume(Arc<Mutex<f64>>);

    impl VolumeGetter for Volume {
        fn attenuation_factor(&self) -> f64 {
            *self.0.lock().unwrap()
        }
    }

    /// An output without a device, with this many moments of sound waiting.
    fn output(moments: usize) -> (Output, Line, Arc<Mutex<f64>>) {
        let volume = Arc::new(Mutex::new(1.));
        let line = Line::new(Box::new(Volume(volume.clone())));
        let output = Output::new(line.clone(), Meter::default());
        let mut waiting = line.lock();
        waiting.samples = (0..moments * CHANNELS).map(|_| 0.5).collect();
        waiting.level = 1.;
        waiting.loudness = 1.;
        waiting.flows = true;
        drop(waiting);
        (output, line, volume)
    }

    fn heard(line: &Line, moments: usize) -> Vec<f32> {
        let mut piece = vec![9.; moments * CHANNELS];
        line.play(&mut piece);
        piece
    }

    /// Plays like a device while the output does something.
    fn playing(line: &Line, act: impl FnOnce()) {
        let over = std::sync::atomic::AtomicBool::new(false);
        thread::scope(|scope| {
            scope.spawn(|| {
                while !over.load(std::sync::atomic::Ordering::Relaxed) {
                    heard(line, 64);
                    thread::sleep(Duration::from_millis(1));
                }
            });
            act();
            over.store(true, std::sync::atomic::Ordering::Relaxed);
        });
    }

    #[test]
    fn a_pause_is_silent_soon_and_keeps_the_rest() {
        let (mut output, line, _) = output(20_000);
        playing(&line, || output.halt());
        let left = line.lock().samples.len();
        assert!(left > 19_000 * CHANNELS, "{left}");
        assert_eq!(heard(&line, 100), [0.; 200]);
        assert_eq!(line.lock().samples.len(), left);
        let behind = left as f64 / CHANNELS as f64 / 44_100.;
        assert!((line.behind().as_secs_f64() - behind).abs() < 1e-6);

        output.flow();
        let sound = heard(&line, 1000);
        assert!(sound[0] < 0.01);
        assert_eq!(sound[1999], 0.5);
        assert_eq!(line.lock().samples.len(), left - 2000);
    }

    #[test]
    fn fading_makes_no_jumps() {
        let (_output, line, _) = output(2000);
        line.lock().flows = false;
        let sound = heard(&line, 1000);
        assert!(sound.windows(3).all(|s| (s[0] - s[2]).abs() < 0.002));
        assert_eq!(sound[1999], 0.);
    }

    #[test]
    fn a_song_that_is_over_plays_to_its_end() {
        let (mut output, line, _) = output(3000);
        line.end();
        playing(&line, || output.halt());
        assert!(line.lock().samples.is_empty());
        assert_eq!(line.behind(), Duration::ZERO);
    }

    #[test]
    fn only_what_a_pause_kept_is_forgotten() {
        let (mut output, line, _) = output(20_000);
        line.forget();
        assert_eq!(line.lock().samples.len(), 40_000);
        playing(&line, || output.halt());
        line.forget();
        assert!(line.lock().samples.is_empty());
        assert_eq!(line.behind(), Duration::ZERO);
    }

    #[test]
    fn a_new_volume_is_heard_at_once_without_a_jump() {
        let (_output, line, volume) = output(20_000);
        *volume.lock().unwrap() = 0.;
        // Everything that waits was there before, and still goes silent within 10 milliseconds.
        let sound = heard(&line, 441);
        assert!(sound.windows(3).all(|s| (s[0] - s[2]).abs() < 0.002));
        assert_eq!(sound[881], 0.);
        *volume.lock().unwrap() = 0.5;
        assert_eq!(heard(&line, 441)[881], 0.25);
    }

    #[test]
    fn the_rest_follows_the_volume() {
        let (mut output, line, volume) = output(20_000);
        playing(&line, || output.halt());
        *volume.lock().unwrap() = 0.5;
        output.flow();
        assert_eq!(heard(&line, 1000)[1999], 0.25);
    }
}
