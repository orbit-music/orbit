//! Orbit Link: plays on several speakers at once, all in time.
//!
//! Sound takes a while to get out of a speaker, and longer through Bluetooth. Each speaker also has
//! a clock of its own, a bit faster or slower than the others. So all of them read from the same
//! timeline: each one plays what is to be heard once its sound arrives, and is sped up or slowed
//! down by a tiny bit whenever it gets ahead or behind.
//!
//! The delay of a Bluetooth speaker is another one each time that it is opened. So linked speakers stay
//! open from when they were calibrated until they are not linked any more, and get silence meanwhile.

use std::{
    f32::consts::PI,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use librespot_playback::{
    NUM_CHANNELS, SAMPLE_RATE,
    audio_backend::{SinkError, SinkResult},
};
use rodio::cpal::{
    self, Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig, StreamError,
    StreamInstant,
    traits::{DeviceTrait, StreamTrait},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{calibration::Chime, outputs, volume};

const CHANNELS: usize = NUM_CHANNELS as usize;
const RATE: f64 = SAMPLE_RATE as f64;
/// How many moments are taken from the music at once.
const PIECE: usize = 64;
/// How many moments are kept, about three seconds. The fastest speaker is this far behind the
/// slowest one at most.
const KEPT: usize = 1 << 17;
/// The longest delay that is made up for, in seconds.
const LONGEST_DELAY: f64 = 1.5;
/// Further off than this, in seconds, a speaker jumps to where it belongs. That happens after it missed
/// a piece of sound, which was heard anyway.
const TOO_FAR: f64 = 0.006;
/// How many times in a row it has to be. Some computers are not exact about the time.
const TOO_OFTEN: u32 = 3;
/// How much of what it is off by a speaker makes up for in each second.
const PULL: f64 = 0.5;
/// How quickly the difference between the clocks is learned.
const LEARN: f64 = 0.06;
/// More would be heard as another pitch.
const MOST_CHANGE: f64 = 0.01;
/// How many moments a jump takes, so that it does not click.
const JUMP: u32 = 400;
/// How much louder or quieter each moment can be than the one before it, so that it does not click.
const FADE: f32 = 1. / (SAMPLE_RATE as f32 * 0.008);
const GOODBYE_LOUDNESS: f32 = 0.5;
/// Loud enough for speakers to stay awake, and too quiet to be heard.
const AWAKE: f32 = 0.0015;
/// How long to wait for all speakers to begin.
const PATIENCE: Duration = Duration::from_millis(1500);
/// How often to look for speakers that came back.
const LOOK: Duration = Duration::from_millis(500);

/// A speaker that plays together with others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Speaker {
    pub name: String,
    /// What it plays.
    pub side: Side,
    /// How much sooner it plays than the calibration found, in milliseconds. Below 0 is later.
    pub sooner: f32,
    /// How loud it is next to the others, from 0 to 100, if Orbit cannot change the volume of the speaker
    /// itself.
    pub volume: u8,
}

impl Default for Speaker {
    fn default() -> Self {
        Self {
            name: String::new(),
            side: Side::Both,
            sooner: 0.,
            volume: 100,
        }
    }
}

impl Speaker {
    fn gain(&self) -> f32 {
        volume::gain(f32::from(self.volume) / 100.)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Both,
    Left,
    Right,
}

/// Where the music comes from. Fills the piece with what is next.
pub type Music = Box<dyn FnMut(&mut [f32]) + Send>;

/// The speakers that are linked right now.
static LINKED: Mutex<Option<Arc<Group>>> = Mutex::new(None);

pub fn linked() -> Option<Arc<Group>> {
    lock(&LINKED).clone()
}

/// Has music play on these from now on, or on one device again.
pub fn set_linked(group: Option<Arc<Group>>) {
    *lock(&LINKED) = group;
    outputs::pick_again();
}

/// Links none any more, if some were.
pub fn set_linked_off() {
    if linked().is_some() {
        set_linked(None);
    }
}

/// A speaker of a group.
#[derive(Clone, Debug)]
pub struct Member {
    pub name: String,
    pub is_connected: bool,
    /// Whether it was gone since the last calibration, which makes its delay another one.
    pub came_back: bool,
}

/// Speakers that play together, for as long as this is kept.
pub struct Group {
    room: Arc<Mutex<Room>>,
    /// The streams are on a thread of their own, which ends when this does.
    _streams: mpsc::Sender<()>,
}

impl Group {
    /// Opens these speakers, which are silent at first. Fails if none of them can be opened.
    pub fn open(speakers: &[Speaker]) -> SinkResult<Self> {
        let room = Arc::new(Mutex::new(Room::new(speakers)));
        let (streams, closed) = mpsc::channel();
        let (opened, is_open) = mpsc::channel();
        thread::Builder::new()
            .name("orbit-link".into())
            .spawn({
                let room = room.clone();
                move || {
                    let mut open: Vec<_> = (0..lock(&room).seats.len()).map(|_| None).collect();
                    join(&room, &mut open);
                    let begun = Instant::now();
                    while !lock(&room).is_ready() && begun.elapsed() < PATIENCE {
                        thread::sleep(Duration::from_millis(2));
                    }
                    lock(&room).begin();
                    let _ = opened.send(());
                    // Nothing is ever sent, so this ends when the group is dropped.
                    while closed.recv_timeout(LOOK) == Err(mpsc::RecvTimeoutError::Timeout) {
                        join(&room, &mut open);
                    }
                }
            })
            .map_err(|error| SinkError::ConnectionRefused(error.to_string()))?;
        let _ = is_open.recv();
        let group = Self {
            room,
            _streams: streams,
        };
        if group.is_gone() {
            return Err(SinkError::ConnectionRefused(
                "none of the linked speakers could be opened".into(),
            ));
        }
        Ok(group)
    }

    /// Has them play this instead of what they play now.
    pub fn play(self: &Arc<Self>, music: Music) -> Concert {
        let mut room = lock(&self.room);
        room.concerts += 1;
        room.music = Some(music);
        Concert {
            group: self.clone(),
            number: room.concerts,
        }
    }

    /// Whether none of them is left.
    pub fn is_gone(&self) -> bool {
        lock(&self.room).seats.iter().all(|seat| seat.is_gone())
    }

    pub fn members(&self) -> Vec<Member> {
        let member = |seat: &Seat| Member {
            name: seat.name.clone(),
            is_connected: !seat.is_gone(),
            came_back: seat.came_back,
        };
        lock(&self.room).seats.iter().map(member).collect()
    }

    /// Changes sides, how much sooner they play, and how loud they are.
    pub fn adjust(&self, speakers: &[Speaker]) {
        for seat in &mut lock(&self.room).seats {
            if let Some(speaker) = speakers.iter().find(|speaker| speaker.name == seat.name) {
                seat.side = speaker.side;
                seat.set_volume(speaker);
                seat.set_delay(seat.measured, f64::from(speaker.sooner) / 1000.);
            }
        }
    }

    /// The sound of each of them takes this long, in milliseconds. Nothing changes for those without
    /// a delay, as they were not heard.
    pub fn set_delays(&self, delays: &[Option<f32>]) {
        for (seat, delay) in lock(&self.room).seats.iter_mut().zip(delays) {
            seat.came_back = false;
            if let Some(delay) = delay {
                seat.set_delay(f64::from(*delay) / 1000., seat.sooner);
            }
        }
    }

    /// Keeps them from falling asleep in silence, as they would miss the beginning of the next sound. It
    /// goes on until this is dropped.
    pub fn keep_awake(&self) -> Awake {
        lock(&self.room).is_kept_awake = true;
        Awake(self.room.clone())
    }

    /// Has all of them play the chime for the end in time, and keeps them open until that is over.
    pub fn say_goodbye(self: Arc<Self>) {
        let mut room = lock(&self.room);
        let slowest = room.slowest();
        let begins = room.now + 0.1 + slowest;
        for seat in &mut room.seats {
            seat.ring = Some((begins - seat.delay, Chime::Off, GOODBYE_LOUDNESS));
        }
        drop(room);
        let length = Duration::from_secs_f64(0.3 + slowest + Chime::Off.length());
        let waits = thread::Builder::new().name("orbit-goodbye".into());
        let waiting = waits.spawn(move || {
            thread::sleep(length);
            drop(self);
        });
        if let Err(error) = waiting {
            log::warn!("Could not play the last chime: {error}");
        }
    }

    /// Has one of them play a chime, this loud. Returns when that begins.
    pub fn ring(&self, seat: usize, chime: Chime, loudness: f32) -> Option<StreamInstant> {
        let mut room = lock(&self.room);
        let begins = room.now + 0.1;
        room.seats.get_mut(seat)?.ring = Some((begins, chime, loudness));
        room.clock?.add(Duration::from_secs_f64(begins))
    }
}

/// Speakers do not fall asleep for as long as this is kept.
pub struct Awake(Arc<Mutex<Room>>);

impl Drop for Awake {
    fn drop(&mut self) {
        lock(&self.0).is_kept_awake = false;
    }
}

/// Music that plays on linked speakers, for as long as this is kept. What the fast ones held back for
/// the slow ones still plays after that.
pub struct Concert {
    group: Arc<Group>,
    number: u64,
}

impl Concert {
    pub fn is_gone(&self) -> bool {
        self.group.is_gone()
    }

    /// Whether it plays on the speakers that are linked now.
    pub fn is_on(&self, group: &Arc<Group>) -> bool {
        Arc::ptr_eq(&self.group, group)
    }
}

impl Drop for Concert {
    fn drop(&mut self) {
        let mut room = lock(&self.group.room);
        if room.concerts == self.number {
            room.music = None;
        }
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something between -1 and 1 that is another one each time.
fn noise(at: i64) -> f32 {
    let mixed = (at as u32).wrapping_mul(0x9E37_79B9);
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85EB_CA6B);
    (mixed ^ (mixed >> 13)) as i32 as f32 / i32::MAX as f32
}

/// Opens those that are not open, if they are connected. One that comes back has another delay than
/// before, but nobody knows which until the next calibration.
fn join(room: &Arc<Mutex<Room>>, open: &mut [Option<Stream>]) {
    let missing: Vec<_> = {
        let room = lock(room);
        let seats = room.seats.iter().enumerate();
        seats
            .filter(|(_, seat)| seat.is_gone())
            .map(|(ix, seat)| (ix, seat.name.clone(), seat.has_failed))
            .collect()
    };
    if missing.is_empty() {
        return;
    }
    let connected = outputs::outputs();
    for (ix, name, has_failed) in missing {
        open[ix] = None;
        let is_connected = connected.contains(&name);
        // One that cannot be opened is only tried again once it was gone.
        if !is_connected || has_failed {
            lock(room).seats[ix].has_failed &= is_connected;
            continue;
        }
        let is_gone = Arc::new(AtomicBool::new(false));
        let fill = {
            let room = room.clone();
            move |sound: &mut [[f32; CHANNELS]], heard: StreamInstant, rate: u32| {
                lock(&room).fill(ix, sound, heard, rate);
            }
        };
        let stream = outputs::find_exactly(&name)
            .ok_or_else(|| "it is not connected".into())
            .and_then(|device| play(&device, fill, is_gone.clone()));
        let seat = &mut lock(room).seats[ix];
        match stream {
            Ok(stream) => {
                open[ix] = Some(stream);
                seat.came_back = seat.is_gone.is_some();
                seat.is_gone = Some(is_gone);
                seat.at = None;
            }
            Err(error) => {
                log::warn!("Could not play on {name}: {error}");
                seat.has_failed = true;
            }
        }
    }
}

/// Opens a device. It asks for sound together with when that leaves the computer, and at which rate
/// it plays.
pub fn play(
    device: &Device,
    fill: impl FnMut(&mut [[f32; CHANNELS]], StreamInstant, u32) + Send + 'static,
    is_gone: Arc<AtomicBool>,
) -> Result<Stream, Box<dyn std::error::Error>> {
    let usual = device.default_output_config()?;
    let config = usual.config();
    let stream = match usual.sample_format() {
        SampleFormat::I16 => play_as::<i16>(device, &config, fill, is_gone),
        SampleFormat::I32 => play_as::<i32>(device, &config, fill, is_gone),
        _ => play_as::<f32>(device, &config, fill, is_gone),
    }?;
    stream.play()?;
    Ok(stream)
}

fn play_as<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    mut fill: impl FnMut(&mut [[f32; CHANNELS]], StreamInstant, u32) + Send + 'static,
    is_gone: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError> {
    let (channels, rate) = (usize::from(config.channels), config.sample_rate.0);
    let mut sound = Vec::new();
    device.build_output_stream(
        config,
        move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            sound.resize(out.len() / channels, [0.; CHANNELS]);
            fill(&mut sound, info.timestamp().playback, rate);
            for (out, sound) in out.chunks_exact_mut(channels).zip(&sound) {
                if channels == 1 {
                    out[0] = T::from_sample((sound[0] + sound[1]) / 2.);
                    continue;
                }
                for (ix, out) in out.iter_mut().enumerate() {
                    *out = T::from_sample(sound.get(ix).copied().unwrap_or(0.));
                }
            }
        },
        move |error| {
            log::warn!("A linked speaker has a problem: {error}");
            if matches!(error, StreamError::DeviceNotAvailable) {
                is_gone.store(true, Ordering::Relaxed);
            }
        },
        None,
    )
}

/// How many seconds after the other one this is, which may be less than none.
pub fn between(earlier: StreamInstant, later: StreamInstant) -> f64 {
    match later.duration_since(&earlier) {
        Some(time) => time.as_secs_f64(),
        None => -(earlier.duration_since(&later)).map_or(0., |time| time.as_secs_f64()),
    }
}

/// What all speakers of a group share.
struct Room {
    /// Without any, it is silent.
    music: Option<Music>,
    /// How often something else was to be played.
    concerts: u64,
    /// The number of the last moment that is not silent.
    last: i64,
    /// The latest moments of the music, each at its number, over and over.
    kept: Vec<[f32; CHANNELS]>,
    /// How many moments of the music there were so far.
    made: i64,
    /// All times are in seconds after this one.
    clock: Option<StreamInstant>,
    /// The latest time that a speaker asked for sound.
    now: f64,
    /// When the first moment is heard.
    start: Option<f64>,
    seats: Vec<Seat>,
    /// Whether there is a bit of noise in place of silence.
    is_kept_awake: bool,
    sinc: Sinc,
}

/// One speaker's place on the timeline.
struct Seat {
    name: String,
    side: Side,
    /// Whether the speaker has a volume of its own. Then it is not made quieter here as well.
    has_volume: bool,
    gain: f32,
    /// How loud it is right now, which follows that without a click.
    loudness: f32,
    /// How long its sound takes, and how much sooner than that it is to play, in seconds.
    measured: f64,
    sooner: f64,
    /// Both together.
    delay: f64,
    /// Whether it was unplugged. Missing until it is open.
    is_gone: Option<Arc<AtomicBool>>,
    /// Whether it was opened again since the last calibration.
    came_back: bool,
    /// Whether it could not be opened.
    has_failed: bool,
    /// A chime, when it begins, and how loud it is.
    ring: Option<(f64, Chime, f32)>,
    has_asked: bool,
    /// The moment that it plays next, which can be between two.
    at: Option<f64>,
    /// Where it was before it jumped, and how many moments of the jump are left.
    before: (f64, u32),
    /// Whether it goes to where it belongs at once.
    jumps: bool,
    /// How many times in a row it was too far off.
    too_far: u32,
    /// How much faster than the others its clock seems to need it.
    drift: f64,
    speed: f64,
    /// How far behind it is, in seconds.
    off: f64,
}

impl Seat {
    fn new(speaker: &Speaker, measured: f64) -> Self {
        let mut seat = Self {
            name: speaker.name.clone(),
            side: speaker.side,
            has_volume: false,
            gain: speaker.gain(),
            loudness: speaker.gain(),
            measured,
            sooner: 0.,
            delay: 0.,
            is_gone: None,
            came_back: false,
            has_failed: false,
            ring: None,
            has_asked: false,
            at: None,
            before: (0., 0),
            jumps: false,
            too_far: 0,
            drift: 0.,
            speed: 1.,
            off: 0.,
        };
        seat.set_delay(measured, f64::from(speaker.sooner) / 1000.);
        seat
    }

    fn is_gone(&self) -> bool {
        (self.is_gone.as_ref()).is_none_or(|is_gone| is_gone.load(Ordering::Relaxed))
    }

    fn set_volume(&mut self, speaker: &Speaker) {
        self.gain = if self.has_volume { 1. } else { speaker.gain() };
    }

    fn set_delay(&mut self, measured: f64, sooner: f64) {
        self.measured = measured;
        self.sooner = sooner;
        let delay = (measured + sooner).clamp(0., LONGEST_DELAY);
        // It would take long to get there by playing faster or slower.
        self.jumps |= self.delay != delay;
        self.delay = delay;
    }

    /// Finds out how fast to play this many seconds, to be at the moment `due` and stay there.
    fn follow(&mut self, due: f64, seconds: f64) -> f64 {
        let at = *self.at.get_or_insert(due);
        self.off = (due - at) / RATE;
        self.too_far = if self.off.abs() > TOO_FAR {
            self.too_far + 1
        } else {
            0
        };
        if self.jumps || self.too_far == TOO_OFTEN {
            self.jumps = false;
            self.too_far = 0;
            self.before = (at, JUMP);
            self.at = Some(due);
            self.off = 0.;
            self.speed = 1. + self.drift;
            return due;
        }
        let most = MOST_CHANGE;
        self.drift = (self.drift + self.off * LEARN * seconds).clamp(-most, most);
        self.speed = 1. + (self.drift + self.off * PULL).clamp(-most, most);
        at
    }
}

impl Room {
    fn new(speakers: &[Speaker]) -> Self {
        let seat = |speaker: &Speaker| {
            let reported = f64::from(outputs::reported_delay(&speaker.name)) / 1000.;
            let mut seat = Seat::new(speaker, reported);
            seat.has_volume = outputs::own_volume(&speaker.name).is_some();
            seat.set_volume(speaker);
            seat.loudness = seat.gain;
            seat
        };
        Self {
            music: None,
            concerts: 0,
            last: i64::MIN / 2,
            kept: vec![[0.; CHANNELS]; KEPT],
            made: 0,
            clock: None,
            now: 0.,
            start: None,
            seats: speakers.iter().map(seat).collect(),
            is_kept_awake: false,
            sinc: Sinc::new(),
        }
    }

    fn is_ready(&self) -> bool {
        let mut seats = self.seats.iter();
        seats.all(|seat| seat.has_asked || seat.is_gone())
    }

    /// The music starts as soon as the slowest speaker can be heard.
    fn begin(&mut self) {
        self.start = Some(self.now + self.slowest());
    }

    /// The longest delay of them.
    fn slowest(&self) -> f64 {
        self.seats.iter().map(|seat| seat.delay).fold(0., f64::max)
    }

    fn fill(
        &mut self,
        seat: usize,
        sound: &mut [[f32; CHANNELS]],
        heard: StreamInstant,
        rate: u32,
    ) {
        let clock = *self.clock.get_or_insert(heard);
        self.fill_at(seat, sound, between(clock, heard), rate);
    }

    /// Fills in what this speaker plays from this time on.
    fn fill_at(&mut self, seat: usize, sound: &mut [[f32; CHANNELS]], time: f64, rate: u32) {
        self.now = self.now.max(time);
        self.seats[seat].has_asked = true;
        let Some(start) = self.start else {
            sound.fill([0.; CHANNELS]);
            return;
        };
        let seconds = sound.len() as f64 / f64::from(rate);
        let own = &mut self.seats[seat];
        if let Some((begins, chime, loudness)) = own.ring {
            for (ix, sound) in sound.iter_mut().enumerate() {
                let time = time + ix as f64 / f64::from(rate) - begins;
                *sound = [chime.at(time) * loudness; CHANNELS];
            }
            if time > begins + chime.length() {
                own.ring = None;
            }
            own.at = None;
            return;
        }
        let mut at = own.follow((time + own.delay - start) * RATE, seconds);
        let (step, side) = (RATE / f64::from(rate) * own.speed, own.side);
        let (gain, mut loudness) = (own.gain, own.loudness);
        let (mut old, mut left) = own.before;
        for sound in sound {
            loudness += (gain - loudness).clamp(-FADE, FADE);
            self.make((at.max(old) as i64) + Sinc::REACH as i64 + 1);
            if left == 0 && at > (self.last + Sinc::TAPS as i64) as f64 {
                // Nothing plays, which is most of the time while the music is paused.
                *sound = if self.is_kept_awake {
                    [noise(at as i64) * AWAKE; CHANNELS]
                } else {
                    [0.; CHANNELS]
                };
                at += step;
                continue;
            }
            let mut moment = self.sinc.at(&self.kept, self.made, at);
            if left > 0 {
                let rest = left as f32 / JUMP as f32;
                let before = self.sinc.at(&self.kept, self.made, old);
                moment = std::array::from_fn(|ix| moment[ix] * (1. - rest) + before[ix] * rest);
                old += step;
                left -= 1;
            }
            let moment = match side {
                Side::Both => moment,
                Side::Left => [moment[0]; CHANNELS],
                Side::Right => [moment[1]; CHANNELS],
            };
            *sound = moment.map(|sample| sample * loudness);
            at += step;
        }
        let own = &mut self.seats[seat];
        own.at = Some(at);
        own.loudness = loudness;
        own.before = if left > 0 { (old, left) } else { (f64::MIN, 0) };
    }

    /// Takes as much music as is needed for this many moments.
    fn make(&mut self, moments: i64) {
        while self.made < moments {
            let mut piece = [0.; PIECE * CHANNELS];
            if let Some(music) = &mut self.music {
                music(&mut piece);
                self.last = self.made + PIECE as i64;
            }
            for moment in piece.as_chunks::<CHANNELS>().0 {
                self.kept[self.made as usize % KEPT] = *moment;
                self.made += 1;
            }
        }
    }
}

/// Finds what is between two moments, without changing how anything sounds.
struct Sinc(Vec<[f32; Self::TAPS]>);

impl Sinc {
    const TAPS: usize = 32;
    const REACH: usize = Self::TAPS / 2;
    /// How many places between two moments are prepared.
    const PLACES: usize = 512;

    fn new() -> Self {
        let table = (0..=Self::PLACES).map(|place| {
            let between = place as f32 / Self::PLACES as f32;
            let mut taps: [f32; Self::TAPS] = std::array::from_fn(|tap| {
                let away = tap as f32 - (Self::REACH - 1) as f32 - between;
                let wave = if away.abs() < 1e-6 {
                    1.
                } else {
                    (PI * away).sin() / (PI * away)
                };
                // The Blackman window.
                let part = (away / Self::REACH as f32).clamp(-1., 1.);
                wave * (0.42 + 0.5 * (PI * part).cos() + 0.08 * (2. * PI * part).cos())
            });
            let sum: f32 = taps.iter().sum();
            taps.iter_mut().for_each(|tap| *tap /= sum);
            taps
        });
        Self(table.collect())
    }

    fn at(&self, kept: &[[f32; CHANNELS]], made: i64, at: f64) -> [f32; CHANNELS] {
        let whole = at.floor();
        let first = whole as i64 - (Self::REACH as i64 - 1);
        if first < 0 || first + Self::TAPS as i64 > made || first <= made - kept.len() as i64 {
            return [0.; CHANNELS];
        }
        let place = (at - whole) as f32 * Self::PLACES as f32;
        let (ix, part) = (place as usize, place.fract());
        let (near, far) = (&self.0[ix], &self.0[(ix + 1).min(Self::PLACES)]);
        let mut moment = [0.; CHANNELS];
        for tap in 0..Self::TAPS {
            let weight = near[tap] + (far[tap] - near[tap]) * part;
            let kept = kept[(first as usize + tap) % kept.len()];
            moment[0] += kept[0] * weight;
            moment[1] += kept[1] * weight;
        }
        moment
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(seats: impl Iterator<Item = (Side, f64)>) -> Room {
        let mut room = Room::new(&[]);
        for (side, delay) in seats {
            let speaker = Speaker {
                side,
                ..Default::default()
            };
            room.seats.push(Seat::new(&speaker, delay));
        }
        room
    }

    /// Plays a tone on speakers with these delays, in seconds, and clocks that are off by this much.
    /// Returns what is heard of each, one moment for each moment of the timeline, for so long.
    fn listen(speakers: &[(f64, f64, u32)], seconds: f64) -> Vec<Vec<f32>> {
        let mut made = 0;
        let mut room = room(speakers.iter().map(|(delay, ..)| (Side::Both, *delay)));
        room.music = Some(Box::new(move |piece| {
            for moment in piece.as_chunks_mut::<CHANNELS>().0 {
                *moment = [tone(made as f64), 0.25];
                made += 1;
            }
        }));
        let mut next = vec![0_f64; speakers.len()];
        let mut heard = vec![Vec::new(); speakers.len()];
        loop {
            let first = (0..next.len()).min_by(|a, b| next[*a].total_cmp(&next[*b]));
            let (ix, time) = first.map(|ix| (ix, next[ix])).unwrap();
            if time > seconds {
                return heard;
            }
            if time > 0.1 && room.start.is_none() {
                room.begin();
            }
            let (delay, clock, rate) = speakers[ix];
            let mut sound = [[0.; CHANNELS]; 480];
            room.fill_at(ix, &mut sound, time, rate);
            let step = 1. / (f64::from(rate) * (1. + clock));
            for (count, moment) in sound.iter().enumerate() {
                let at = (time + count as f64 * step + delay) * 1000.;
                // One moment for each millisecond is enough to compare.
                if (at - step * 1000.).floor() < at.floor() {
                    heard[ix].resize(at as usize + 1, 0.);
                    heard[ix][at as usize] = moment[0];
                }
            }
            next[ix] += sound.len() as f64 * step;
        }
    }

    /// So slow that being late by a millisecond makes a small but clear difference.
    fn tone(moment: f64) -> f32 {
        (moment / RATE * 20. * std::f64::consts::TAU).sin() as f32
    }

    #[test]
    fn speakers_are_heard_at_the_same_time() {
        let speakers = [
            (0.022, 0.00001, 48_000),
            (0.123, -0.0005, 44_100),
            (0.4, 0.0003, 44_100),
        ];
        let heard = listen(&speakers, 40.);
        for other in &heard[1..] {
            for ms in 20_000..39_000 {
                // A tenth of a millisecond is 0.0126, and what is compared is up to 0.03 apart.
                let off = (heard[0][ms] - other[ms]).abs();
                assert!(off < 0.03, "off by {off} after {ms} ms");
            }
        }
    }

    #[test]
    fn sound_between_moments_is_exact() {
        let kept: Vec<_> = (0..KEPT)
            .map(|ix| [(ix as f32 * 0.9).sin(), (ix as f32 * 0.05).cos()])
            .collect();
        let sinc = Sinc::new();
        for step in 0..1000 {
            let at = 100. + f64::from(step) * 1.0317;
            let [high, low] = sinc.at(&kept, KEPT as i64 - 1, at);
            assert!((high - (at as f32 * 0.9).sin()).abs() < 0.002, "{at}");
            assert!((low - (at as f32 * 0.05).cos()).abs() < 0.002, "{at}");
        }
    }

    #[test]
    fn each_side_plays_its_own() {
        let sides = [Side::Both, Side::Left, Side::Right];
        let mut room = room(sides.map(|side| (side, 0.)).into_iter());
        room.music = Some(Box::new(|piece| {
            for moment in piece.as_chunks_mut::<CHANNELS>().0 {
                *moment = [0.5, -0.5];
            }
        }));
        room.begin();
        let expected = [[0.5, -0.5], [0.5, 0.5], [-0.5, -0.5]];
        for (seat, expected) in expected.iter().enumerate() {
            let mut sound = [[0.; CHANNELS]; 480];
            room.fill_at(seat, &mut sound, 0.1, SAMPLE_RATE);
            let last = sound[479];
            assert!((last[0] - expected[0]).abs() < 0.001 && (last[1] - expected[1]).abs() < 0.001);
        }
    }

    #[test]
    fn each_speaker_is_as_loud_as_chosen() {
        let mut room = room([(Side::Both, 0.), (Side::Both, 0.)].into_iter());
        room.music = Some(Box::new(|piece| piece.fill(0.5)));
        room.begin();
        let half = Speaker {
            volume: 50,
            ..Default::default()
        };
        room.seats[1].gain = half.gain();
        let mut sounds = [0, 1].map(|seat| {
            let mut sound = [[0.; CHANNELS]; 960];
            room.fill_at(seat, &mut sound, 0.1, SAMPLE_RATE);
            sound
        });
        assert!((sounds[0][959][0] - 0.5).abs() < 0.001);
        assert!((sounds[1][959][0] - 0.5 * volume::gain(0.5)).abs() < 0.001);
        // It gets there without a click.
        let steps = sounds[1][100..].windows(2);
        assert!(
            steps
                .map(|two| (two[1][0] - two[0][0]).abs())
                .fold(0., f32::max)
                < 0.01
        );
        room.seats[1].gain = 0.;
        room.fill_at(1, &mut sounds[1], 0.12, SAMPLE_RATE);
        assert_eq!(sounds[1][959], [0.; CHANNELS]);
    }

    #[test]
    fn only_speakers_that_are_kept_awake_get_noise() {
        let mut room = room([(Side::Both, 0.)].into_iter());
        room.start = Some(0.);
        let mut sound = vec![[1.; CHANNELS]; 1000];
        room.fill_at(0, &mut sound, 0., 48_000);
        assert!(sound.iter().all(|moment| *moment == [0.; CHANNELS]));
        room.is_kept_awake = true;
        room.fill_at(0, &mut sound, 0.5, 48_000);
        let loudest = sound.iter().map(|it| it[0].abs()).fold(0., f32::max);
        assert!(loudest > AWAKE / 2. && loudest <= AWAKE, "{loudest}");
        let sum: f32 = sound.iter().map(|it| it[0]).sum();
        assert!((sum / 1000.).abs() < AWAKE / 10., "{sum}");
    }

    #[test]
    fn a_chime_is_heard_everywhere_at_once() {
        let delays = [0.01, 0.2];
        let mut room = room(delays.map(|delay| (Side::Both, delay)).into_iter());
        for seat in &mut room.seats {
            seat.ring = Some((1. - seat.delay, Chime::Off, 0.5));
        }
        room.start = Some(0.);
        let mut heard = Vec::new();
        for (seat, delay) in delays.into_iter().enumerate() {
            let mut sound = vec![[0.; CHANNELS]; 2 * 48_000];
            room.fill_at(seat, &mut sound, 0.5 - delay, 48_000);
            assert_eq!(sound[23_000], [0.; CHANNELS]);
            heard.push(sound);
        }
        let pairs = heard[0].iter().zip(&heard[1]);
        assert!(pairs.clone().all(|(a, b)| (a[0] - b[0]).abs() < 0.01));
        assert!(pairs.clone().any(|(a, _)| a[0].abs() > 0.3));
    }

    #[test]
    fn a_speaker_that_missed_something_catches_up_at_once() {
        let mut seat = Seat::new(&Speaker::default(), 0.);
        assert_eq!(seat.follow(1000., 0.01), 1000.);
        let due = 1000. + 0.012 * RATE;
        // The first times could be a mistake.
        assert_eq!(seat.follow(due, 0.01), 1000.);
        assert_eq!(seat.follow(due, 0.01), 1000.);
        assert_eq!(seat.follow(due, 0.01), due);
        assert_eq!(seat.before, (1000., JUMP));
        // A little off, it only changes its speed.
        let due = due + 0.002 * RATE;
        assert!(seat.follow(due, 0.01) < due && seat.speed > 1.);
    }

    #[test]
    fn music_that_ends_is_heard_everywhere_first() {
        let mut room = room([(Side::Both, 0.01), (Side::Both, 0.3)].into_iter());
        room.music = Some(Box::new(|piece| piece.fill(0.5)));
        room.begin();
        let mut loud = [0; 2];
        for step in 0..100 {
            if step == 50 {
                room.music = None;
            }
            for (seat, loud) in loud.iter_mut().enumerate() {
                let mut sound = [[0.; CHANNELS]; 441];
                room.fill_at(seat, &mut sound, f64::from(step) * 0.01, SAMPLE_RATE);
                *loud += sound.iter().filter(|moment| moment[0] > 0.25).count();
            }
        }
        // Half a second minus the first piece of silence, on both of them.
        assert!(
            loud[1] > 20_000 && loud[0].abs_diff(loud[1]) < 50,
            "{loud:?}"
        );
    }
}
