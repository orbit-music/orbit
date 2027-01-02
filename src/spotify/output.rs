//! Plays sound on an audio device, and goes silent at once when it is paused.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use librespot_playback::{
    NUM_CHANNELS, SAMPLE_RATE,
    audio_backend::{Sink, SinkError, SinkResult},
    convert::Converter,
    decoder::AudioPacket,
    mixer::VolumeGetter,
    player::{PlayerEvent, PlayerEventChannel},
};
use rodio::{
    OutputStream, OutputStreamBuilder, Source,
    cpal::{self, StreamError, traits::DeviceTrait},
};

use super::{
    crossfade::{self, Songs},
    equalizer::{self, Equalizer},
    link::{self, Concert},
    meter::Meter,
    outputs::{self, CAN_PICK_OUTPUT},
};

const CHANNELS: usize = NUM_CHANNELS as usize;
/// How many samples wait to be played, half a second. That much may go wrong without a gap.
const AHEAD: usize = SAMPLE_RATE as usize * CHANNELS / 2;
/// How many moments before it is needed the end of a song starts to gather for a crossfade.
const MARGIN: usize = 2 * SAMPLE_RATE as usize;
/// How much louder or quieter each moment is at a pause or a new volume. Changing within one would
/// click.
const FADE: f32 = 1. / (SAMPLE_RATE as f32 * 0.008);
/// The device asks for sound every few milliseconds, unless it is gone.
const FADE_PATIENCE: Duration = Duration::from_millis(60);
const END_PATIENCE: Duration = Duration::from_secs(1);
/// How many samples the device takes at once, about a millisecond.
const PIECE: usize = 64 * CHANNELS;
/// How often to look whether the music belongs elsewhere by now.
const LOOK: Duration = Duration::from_millis(500);

/// The sound between the player and the device. Clones are the same one.
#[derive(Clone)]
pub struct Line(Arc<Mutex<Waiting>>);

struct Waiting {
    /// As loud as they are in the songs.
    songs: Songs,
    /// The end of what was cut off, so that it does not click.
    parting: VecDeque<f32>,
    /// How loud what follows a cut is, from 0 to 1, so that it does not click either.
    arrival: f32,
    equalizer: Equalizer,
    volume: Box<dyn VolumeGetter + Send>,
    /// Which device plays this. Others get silence.
    listener: u64,
    /// Shows what is here when it is heard.
    meter: Meter,
    /// The volume right now, which follows the chosen one without a click.
    loudness: f32,
    /// Whether the device is to play them.
    flows: bool,
    /// How loud it is while fading, from 0 to 1.
    level: f32,
    turn: Turn,
    /// Whether another song comes after this one.
    has_next: bool,
    /// The length of the song, in moments.
    length: usize,
    /// How much of the song did not arrive here yet, in moments.
    to_come: usize,
    /// How much of the song was left to play at the last pause.
    behind: Duration,
    /// How many of the player's events were followed.
    followed: u64,
}

/// Where the player is between two songs.
#[derive(Clone, Copy, PartialEq)]
enum Turn {
    /// In the middle of one.
    None,
    /// It came to its end, so what is left of it still plays.
    Ended,
    /// The next one is on its way.
    Next,
}

impl Line {
    /// The volume is applied at the very end, so that changing it is heard at once.
    pub fn new(volume: Box<dyn VolumeGetter + Send>, meter: Meter) -> Self {
        Self(Arc::new(Mutex::new(Waiting {
            songs: Songs::default(),
            parting: VecDeque::new(),
            arrival: 1.,
            equalizer: Equalizer::new(),
            volume,
            listener: 0,
            meter,
            loudness: 0.,
            flows: false,
            level: 0.,
            turn: Turn::None,
            has_next: false,
            length: 0,
            to_come: usize::MAX,
            behind: Duration::ZERO,
            followed: 0,
        })))
    }

    /// The song came to its end, so what is left of it still plays.
    pub fn end(&self) {
        self.lock().turn = Turn::Ended;
    }

    /// Another song comes. The one before it plays on if it came to its end, and otherwise stops.
    pub fn next_song(&self) {
        self.lock().next_song();
    }

    /// Nothing of what waits is going to be played, as the song goes on elsewhere or stops.
    pub fn cut(&self) {
        self.lock().cut();
    }

    /// Stops what is left of a song that is over, as the person does not want to hear anything.
    pub fn hush(&self) {
        let mut waiting = self.lock();
        if waiting.turn != Turn::None {
            waiting.cut();
        }
    }

    /// The song has this length and goes on from this position, both in milliseconds.
    pub fn go_on(&self, length: u32, position: u32) {
        let mut waiting = self.lock();
        waiting.length = moments(length);
        waiting.go_on(position);
    }

    /// Without another song after it, a song plays to its very end.
    pub fn set_has_next(&self, has_next: bool) {
        self.lock().has_next = has_next;
    }

    /// How far what is heard is behind the player's position after a pause.
    pub fn behind(&self) -> Duration {
        self.lock().behind
    }

    /// How far what is heard is behind the player's position now.
    pub fn waiting(&self) -> Duration {
        self.lock().waiting()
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
            let crossing = waiting.songs.is_crossing() || !waiting.parting.is_empty();
            *moment = waiting.arriving();
            for sample in moment.iter_mut() {
                *sample += waiting.parting.pop_front().unwrap_or(0.);
            }
            waiting.equalizer.shape(moment);
            *moment = moment.map(|sample| sample * level * loudness);
            waiting.equalizer.hold(moment, crossing);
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

impl Waiting {
    fn next_song(&mut self) {
        match self.turn {
            Turn::Ended => {
                self.turn = Turn::Next;
                self.behind = Duration::ZERO;
            }
            Turn::None | Turn::Next => self.cut(),
        }
        self.to_come = usize::MAX;
    }

    fn cut(&mut self) {
        let mut parting = VecDeque::new();
        if self.flows && self.level > 0. {
            let mut left = 1.;
            while left > 0. && !(self.songs.is_empty() && self.parting.is_empty()) {
                for sample in self.arriving() {
                    let other = self.parting.pop_front().unwrap_or(0.);
                    parting.push_back((sample + other) * left);
                }
                left -= FADE;
            }
        }
        self.parting = parting;
        self.arrival = 0.;
        self.songs = Songs::default();
        self.turn = Turn::None;
        self.behind = Duration::ZERO;
        self.meter.cut(Instant::now());
    }

    /// The next moment of the songs.
    fn arriving(&mut self) -> [f32; CHANNELS] {
        if !self.songs.is_empty() {
            self.arrival = (self.arrival + FADE).min(1.);
        }
        self.songs.next().map(|sample| sample * self.arrival)
    }

    fn go_on(&mut self, position: u32) {
        self.to_come = self.length.saturating_sub(moments(position));
    }

    fn waiting(&self) -> Duration {
        let left = self.songs.samples.len() / CHANNELS;
        Duration::from_secs_f64(left as f64 / f64::from(SAMPLE_RATE))
    }

    /// How many samples may wait. Only the end of a song is gathered for a `crossfade` of this many
    /// moments, so that everything else stays quick.
    fn room(&self, crossfade: usize) -> usize {
        if self.has_next && self.to_come <= crossfade + MARGIN {
            AHEAD + crossfade * CHANNELS
        } else {
            AHEAD
        }
    }

    /// Returns how many may wait before there is room for more.
    fn add(&mut self, samples: &[f64], converted: Vec<f32>) -> usize {
        if self.turn != Turn::None {
            self.turn = Turn::None;
            let crossing = self.songs.turn(AHEAD);
            self.meter.cross(crossing, crossing);
        }
        self.meter.add(Instant::now(), samples);
        self.to_come = self.to_come.saturating_sub(samples.len() / CHANNELS);
        // With a shorter crossfade than before, too many may wait already. They are not waited for,
        // as the player would not notice a pause meanwhile.
        let before = self.songs.samples.len();
        self.songs.samples.extend(converted);
        self.room(crossfade::chosen()).max(before)
    }
}

fn moments(milliseconds: u32) -> usize {
    (u64::from(milliseconds) * u64::from(SAMPLE_RATE) / 1000) as usize
}

/// Has the line follow what Spotify's player does.
///
/// The player's thread and another one both do this. The first keeps it in step with the samples,
/// and the second hears of changes while there are none. Each event only counts once.
pub struct Follower {
    line: Line,
    count: u64,
}

impl Follower {
    pub fn new(line: Line) -> Self {
        Self { line, count: 0 }
    }

    pub fn follow(&mut self, event: &PlayerEvent) {
        if !matches!(
            event,
            PlayerEvent::PlayRequestIdChanged { .. }
                | PlayerEvent::EndOfTrack { .. }
                | PlayerEvent::Unavailable { .. }
                | PlayerEvent::TrackChanged { .. }
                | PlayerEvent::Seeked { .. }
                | PlayerEvent::Playing { .. }
                | PlayerEvent::Paused { .. }
        ) {
            return;
        }
        self.count += 1;
        let mut waiting = self.line.lock();
        if waiting.followed >= self.count {
            return;
        }
        waiting.followed = self.count;
        match event {
            PlayerEvent::PlayRequestIdChanged { .. } => waiting.next_song(),
            PlayerEvent::EndOfTrack { .. } => waiting.turn = Turn::Ended,
            // The one after it is tried instead.
            PlayerEvent::Unavailable { .. } if waiting.turn == Turn::Next => {
                waiting.turn = Turn::Ended;
            }
            PlayerEvent::TrackChanged { audio_item } => {
                waiting.length = moments(audio_item.duration_ms);
            }
            PlayerEvent::Seeked { position_ms, .. } => {
                waiting.cut();
                waiting.go_on(*position_ms);
            }
            PlayerEvent::Playing { position_ms, .. } | PlayerEvent::Paused { position_ms, .. } => {
                waiting.go_on(*position_ms);
            }
            _ => {}
        }
    }
}

/// Where the player's events arrive for the output, once there are any.
pub type Inbox = Arc<Mutex<Option<PlayerEventChannel>>>;

/// The device's end of the line.
struct Tap {
    line: Line,
    /// Which device it is.
    listener: u64,
    piece: [f32; PIECE],
    next: usize,
}

impl Tap {
    fn new(line: Line, listener: u64) -> Self {
        Self {
            line,
            listener,
            piece: [0.; PIECE],
            next: PIECE,
        }
    }

    fn fill(&self, piece: &mut [f32]) {
        if self.line.lock().listener == self.listener {
            self.line.play(piece);
        } else {
            piece.fill(0.);
        }
    }
}

impl Iterator for Tap {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.next == PIECE {
            let mut piece = self.piece;
            self.fill(&mut piece);
            self.piece = piece;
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
    /// Only Spotify's player has one. The other one tells the line itself.
    events: Option<(Inbox, Follower)>,
    /// Only open while playing. So each start picks up the current device, and a paused player lets
    /// the computer sleep.
    device: Option<Device>,
}

struct Device {
    streams: Streams,
    /// Which one it is for the line.
    listener: u64,
    /// How often another one was picked before.
    picks: u64,
    /// When it was made sure last that the music belongs here.
    looked: Instant,
    /// Where the music belonged then, if not here.
    other: Option<String>,
}

enum Streams {
    One {
        _stream: OutputStream,
        /// Missing if only the computer knows.
        name: Option<String>,
        /// Whether it was unplugged.
        is_gone: Arc<AtomicBool>,
    },
    Linked(Concert),
}

impl Output {
    pub fn new(line: Line) -> Self {
        Self {
            line,
            events: None,
            device: None,
        }
    }

    /// Follows the events that arrive here before it takes the samples after them.
    pub fn following(line: Line, inbox: Inbox) -> Self {
        Self {
            events: Some((inbox, Follower::new(line.clone()))),
            ..Self::new(line)
        }
    }

    fn catch_up(&mut self) {
        if let Some((inbox, follower)) = &mut self.events
            && let Some(events) = &mut *inbox.lock().unwrap_or_else(PoisonError::into_inner)
        {
            while let Ok(event) = events.try_recv() {
                follower.follow(&event);
            }
        }
    }

    /// Lets the sound flow, beginning with what the last pause kept.
    fn flow(&mut self) {
        let mut waiting = self.line.lock();
        waiting.loudness = waiting.volume.attenuation_factor() as f32;
        waiting.level = if waiting.songs.is_empty() { 1. } else { 0. };
        waiting.flows = true;
        let mut kept = Vec::new();
        let mut songs = waiting.songs.clone();
        while !songs.is_empty() {
            kept.extend(songs.next().map(f64::from));
        }
        waiting.meter.add(Instant::now(), &kept);
        let (alone, fade) = waiting.songs.still_alone();
        waiting.meter.cross(alone, fade);
    }

    /// Goes silent and keeps what was not heard. A song that is over is heard to its end first,
    /// unless it gets hushed.
    fn halt(&mut self) {
        // Nothing is heard any more once the device is gone.
        let device = self.device.as_ref();
        let is_heard = || device.is_none_or(|device| !device.is_gone());
        let left = {
            let waiting = self.line.lock();
            (is_heard() && waiting.turn != Turn::None).then(|| waiting.waiting())
        };
        if let Some(left) = left {
            self.line.wait(left + END_PATIENCE, |waiting| {
                waiting.songs.is_empty() || !is_heard()
            });
        }
        self.line.lock().flows = false;
        if is_heard() {
            self.line.wait(FADE_PATIENCE, |waiting| waiting.level == 0.);
        }
        let mut waiting = self.line.lock();
        if waiting.turn != Turn::None {
            waiting.cut();
        }
        waiting.parting.clear();
        waiting.behind = waiting.waiting();
        waiting.meter.cut(Instant::now());
    }

    /// Moves the music if it belongs to another device by now. Fails if this one was unplugged, so
    /// that the music pauses instead of being heard by everyone, or if the person wants it to pause
    /// at any change that they did not make here.
    fn look_after_device(&mut self) -> SinkResult<()> {
        let Some(device) = &mut self.device else {
            return Err(SinkError::NotConnected("the output is not open".into()));
        };
        let gone = || SinkError::NotConnected("the speakers or headphones were unplugged".into());
        if device.is_gone() {
            return Err(gone());
        }
        let picks = outputs::picks();
        let is_picked = picks != device.picks;
        if !CAN_PICK_OUTPUT || !is_picked && device.looked.elapsed() < LOOK {
            return Ok(());
        }
        device.looked = Instant::now();
        let linked = link::linked();
        match (&device.streams, &linked) {
            (Streams::Linked(concert), Some(group)) if concert.is_on(group) => {
                device.picks = picks;
                return Ok(());
            }
            (
                Streams::One {
                    name: Some(name), ..
                },
                None,
            ) if !is_picked && outputs::is_picked(name) => {
                return Ok(());
            }
            (Streams::One { name, .. }, None) => {
                device.picks = picks;
                let place = outputs::place();
                if place.is_none() || place == *name {
                    device.other = None;
                    return Ok(());
                }
                // The computer may only have chosen another one because this one is about to be gone.
                if !is_picked {
                    if device.other != place {
                        device.other = place;
                        return Ok(());
                    }
                    if let Some(name) = name
                        && !outputs::outputs().contains(name)
                    {
                        return Err(gone());
                    }
                    if outputs::pauses_on_change() {
                        return Err(SinkError::NotConnected(
                            "the computer plays sound on another device now".into(),
                        ));
                    }
                }
            }
            _ => {}
        }
        // The old one plays until the new one is ready.
        let new = open(self.line.clone(), device.listener + 1)?;
        self.line.lock().flows = false;
        self.line.wait(FADE_PATIENCE, |waiting| waiting.level == 0.);
        let mut waiting = self.line.lock();
        waiting.listener = new.listener;
        waiting.level = 0.;
        waiting.flows = true;
        drop(waiting);
        self.device = Some(new);
        Ok(())
    }
}

impl Device {
    fn is_gone(&self) -> bool {
        match &self.streams {
            Streams::One { is_gone, .. } => is_gone.load(Ordering::Relaxed),
            Streams::Linked(concert) => concert.is_gone(),
        }
    }
}

impl Sink for Output {
    fn start(&mut self) -> SinkResult<()> {
        self.catch_up();
        if self.device.is_none() {
            let listener = self.line.lock().listener;
            self.device = Some(open(self.line.clone(), listener)?);
            self.flow();
        }
        Ok(())
    }

    fn stop(&mut self) -> SinkResult<()> {
        self.catch_up();
        if self.device.is_some() {
            self.halt();
            // Linked speakers still play what they held back, but nothing new.
            self.line.lock().listener += 1;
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
        self.catch_up();
        let room = (self.line.lock()).add(samples, converter.f64_to_f32(samples));
        loop {
            self.look_after_device()?;
            if self.line.lock().songs.samples.len() <= room {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Opens where music belongs, and has it play the line.
fn open(line: Line, listener: u64) -> SinkResult<Device> {
    let picks = outputs::picks();
    // Once all linked speakers are gone, they are not waited for.
    let linked = link::linked().filter(|group| !group.is_gone());
    let streams = if let Some(group) = linked {
        let tap = Tap::new(line, listener);
        Streams::Linked(group.play(Box::new(move |piece| tap.fill(piece))))
    } else {
        link::set_linked_off();
        open_one(line, outputs::place(), listener)?
    };
    Ok(Device {
        streams,
        listener,
        picks,
        looked: Instant::now(),
        other: None,
    })
}

/// Opens the device with this name, or the computer's own choice.
fn open_one(line: Line, name: Option<String>, listener: u64) -> SinkResult<Streams> {
    let refused = |error: String| SinkError::ConnectionRefused(error);
    let device =
        outputs::find(name.as_deref()).ok_or_else(|| refused("there is no audio device".into()))?;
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
    let is_gone = Arc::new(AtomicBool::new(false));
    let on_error = {
        let is_gone = is_gone.clone();
        move |error| {
            log::warn!("The audio device has a problem: {error}");
            if matches!(error, StreamError::DeviceNotAvailable) {
                is_gone.store(true, Ordering::Relaxed);
            }
        }
    };
    let mut stream = OutputStreamBuilder::default()
        .with_device(device.clone())
        .with_config(&config.config())
        .with_sample_format(cpal::SampleFormat::F32)
        .with_error_callback(on_error.clone())
        .open_stream()
        .or_else(|error| {
            log::warn!("Falling back to the audio device's own format: {error}");
            OutputStreamBuilder::from_device(device)?
                .with_error_callback(on_error)
                .open_stream_or_fallback()
        })
        .map_err(|error| refused(error.to_string()))?;
    stream.log_on_drop(false);
    stream.mixer().add(Tap::new(line, listener));
    Ok(Streams::One {
        _stream: stream,
        name,
        is_gone,
    })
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
        let line = Line::new(Box::new(Volume(volume.clone())), Meter::default());
        let output = Output::new(line.clone());
        let mut waiting = line.lock();
        waiting.songs.samples = (0..moments * CHANNELS).map(|_| 0.5).collect();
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
        let left = line.lock().songs.samples.len();
        assert!(left > 19_000 * CHANNELS, "{left}");
        assert_eq!(heard(&line, 100), [0.; 200]);
        assert_eq!(line.lock().songs.samples.len(), left);
        let behind = left as f64 / CHANNELS as f64 / 44_100.;
        assert!((line.behind().as_secs_f64() - behind).abs() < 1e-6);

        output.flow();
        let sound = heard(&line, 1000);
        assert!(sound[0] < 0.01);
        assert_eq!(sound[1999], 0.5);
        assert_eq!(line.lock().songs.samples.len(), left - 2000);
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
        assert!(line.lock().songs.samples.is_empty());
        assert_eq!(line.behind(), Duration::ZERO);
    }

    #[test]
    fn what_is_cut_is_not_heard_after_a_pause() {
        let (mut output, line, _) = output(20_000);
        playing(&line, || output.halt());
        line.next_song();
        assert!(line.lock().songs.is_empty());
        assert!(line.lock().parting.is_empty());
        assert_eq!(line.behind(), Duration::ZERO);
    }

    #[test]
    fn skipping_is_heard_at_once_without_a_jump() {
        let (_output, line, _) = output(20_000);
        heard(&line, 10);
        line.next_song();
        line.lock().add(&[0.; 2000], vec![0.; 2000]);
        let sound = heard(&line, 1000);
        assert!(sound[0] > 0.49);
        assert!(sound.windows(3).all(|s| (s[0] - s[2]).abs() < 0.002));
        assert_eq!(sound[800..], [0.; 1200]);
        assert!(line.lock().songs.is_empty());
    }

    #[test]
    fn the_middle_of_a_song_begins_without_a_jump() {
        let (_output, line, _) = output(20_000);
        line.cut();
        // It takes a bit to arrive.
        let mut sound = heard(&line, 1000);
        assert_eq!(sound[1000..], vec![0.; 1000]);
        line.lock().add(&[0.5; 4000], vec![0.5; 4000]);
        sound.extend(heard(&line, 1000));
        assert!(sound.windows(3).all(|s| (s[0] - s[2]).abs() < 0.002));
        assert_eq!(sound[3999], 0.5);
    }

    #[test]
    fn large_pieces_do_not_pile_up() {
        let (_output, line, _) = output(0);
        let piece = 10_000;
        for _ in 0..20 {
            let room = line.lock().add(&vec![0.; piece], vec![0.; piece]);
            assert_eq!(room, AHEAD);
            let left = line.lock().songs.samples.len().saturating_sub(room);
            heard(&line, left.div_ceil(CHANNELS));
        }
        // Too many that wait already become no more.
        line.lock().songs.samples.resize(3 * AHEAD, 0.);
        assert_eq!(line.lock().add(&[0.; 4], vec![0.; 4]), 3 * AHEAD);
    }

    #[test]
    fn a_song_that_ended_is_heard_together_with_the_next_one() {
        let (_output, line, _) = output(AHEAD / CHANNELS + 44_100);
        line.end();
        line.next_song();
        line.lock().add(&vec![0.; 4000], vec![0.; 4000]);
        assert_eq!(heard(&line, 22_050), vec![0.5; 44_100]);
        assert_eq!(line.lock().songs.samples.len(), 4000);
        let sound = heard(&line, 44_100);
        assert!(sound.is_sorted_by(|a, b| a >= b));
        assert!(sound[88_199] < 0.001);
        assert!(line.lock().songs.is_empty());
    }

    #[test]
    fn a_pause_between_two_songs_is_quick_and_keeps_both() {
        let (mut output, line, _) = output(AHEAD / CHANNELS + 88_200);
        line.end();
        line.next_song();
        line.lock().add(&vec![0.; 40_000], vec![0.; 40_000]);
        heard(&line, 44_100);
        playing(&line, || output.halt());
        assert!(line.lock().songs.is_crossing());
        assert_eq!(heard(&line, 100), [0.; 200]);
        // It is about half a second into the new song.
        assert!(
            line.behind() < Duration::from_millis(1),
            "{:?}",
            line.behind()
        );
        output.flow();
        assert!(heard(&line, 1000)[1999] > 0.4);
    }

    #[test]
    fn a_song_that_is_over_can_be_hushed() {
        let (_output, line, _) = output(100_000);
        line.hush();
        assert_eq!(line.lock().songs.samples.len(), 200_000);
        line.end();
        line.hush();
        assert_eq!(heard(&line, 1000)[1000..], [0.; 1000]);
    }

    #[test]
    fn only_the_end_of_a_song_is_gathered() {
        let (_output, line, _) = output(0);
        let crossfade = 6 * 44_100;
        line.go_on(200_000, 100_000);
        line.set_has_next(true);
        assert_eq!(line.lock().room(crossfade), AHEAD);
        line.go_on(200_000, 193_000);
        assert_eq!(line.lock().room(crossfade), AHEAD + crossfade * CHANNELS);
        assert_eq!(line.lock().room(0), AHEAD);
        line.set_has_next(false);
        assert_eq!(line.lock().room(crossfade), AHEAD);
    }

    #[test]
    fn each_event_only_counts_once() {
        let (_output, line, _) = output(100_000);
        let changed = |play_request_id| PlayerEvent::PlayRequestIdChanged { play_request_id };
        let (mut first, mut second) = (Follower::new(line.clone()), Follower::new(line.clone()));
        first.follow(&changed(1));
        assert!(line.lock().songs.is_empty());
        // The new song's samples stay when the other one hears of it.
        line.lock().add(&[0.; 4], vec![0.; 4]);
        second.follow(&changed(1));
        assert_eq!(line.lock().songs.samples.len(), 4);
        second.follow(&changed(2));
        assert!(line.lock().songs.is_empty());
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
