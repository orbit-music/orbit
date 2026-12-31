//! Decodes audio and plays it, on a thread of its own.

use std::{
    io::{Cursor, ErrorKind},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
};

use librespot_playback::{
    NUM_CHANNELS, SAMPLE_RATE, audio_backend::Sink, convert::Converter, decoder::AudioPacket,
    mixer::VolumeGetter,
};
use symphonia::{
    core::{
        audio::SampleBuffer,
        codecs::{Decoder as _, DecoderOptions},
        errors::Error as DecodeError,
        formats::{FormatOptions, FormatReader as _, SeekMode, SeekTo},
        io::MediaSourceStream,
        units::{Time, TimeBase},
    },
    default::{codecs::AacDecoder, formats::IsoMp4Reader},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::spotify::{
    meter::Meter,
    output::{Line, Output},
};

enum Order {
    Play {
        audio: Arc<[u8]>,
        from: u32,
        paused: bool,
    },
    Pause,
    Resume,
    Seek(u32),
    /// If the song is over, what is left of it is still heard.
    Finish,
    Stop,
}

/// What became of the audio. Positions are in milliseconds.
#[derive(Debug, PartialEq)]
pub enum Report {
    Playing(u32),
    Paused(u32),
    Moved(u32),
    Ended,
    Failed(String),
}

/// Plays one song at a time. The thread ends when this is dropped.
pub struct Speaker {
    orders: Sender<(u64, Order)>,
    line: Line,
    position: Arc<AtomicU32>,
    /// Counts songs, to tell reports about an earlier one apart.
    song: u64,
    reports: UnboundedReceiver<(u64, Report)>,
}

impl Speaker {
    pub fn new(volume: Box<dyn VolumeGetter + Send>, meter: Meter) -> Self {
        let (orders, received) = mpsc::channel();
        let (sender, reports) = unbounded_channel();
        let position = Arc::new(AtomicU32::new(0));
        let shared = position.clone();
        let line = Line::new(volume, meter);
        let its_line = line.clone();
        thread::Builder::new()
            .name("speaker".into())
            .spawn(move || {
                Playing {
                    output: Output::new(its_line.clone()),
                    line: its_line,
                    converter: Converter::new(None),
                    song: 0,
                    decoder: None,
                    running: false,
                    position: shared,
                    reports: sender,
                }
                .run(received)
            })
            .expect("the system can start threads");
        Self {
            orders,
            line,
            position,
            song: 0,
            reports,
        }
    }

    /// Begins at the position `from`, in milliseconds.
    pub fn play(&mut self, audio: Arc<[u8]>, from: u32, paused: bool) {
        self.song += 1;
        self.position.store(from, Ordering::Relaxed);
        self.order(Order::Play {
            audio,
            from,
            paused,
        });
    }

    pub fn pause(&self) {
        self.order(Order::Pause);
    }

    pub fn resume(&self) {
        self.order(Order::Resume);
    }

    pub fn seek(&self, position: u32) {
        self.order(Order::Seek(position));
    }

    /// Whether another song comes after this one, which the end of this one fades into.
    pub fn set_has_next(&self, has_next: bool) {
        self.line.set_has_next(has_next);
    }

    /// Lets go of the audio device. A song that came to its end is heard to that first.
    pub fn finish(&mut self) {
        self.song += 1;
        self.order(Order::Finish);
    }

    /// Goes silent and lets go of the audio device.
    pub fn stop(&mut self) {
        self.song += 1;
        self.line.hush();
        self.order(Order::Stop);
    }

    pub fn position(&self) -> u32 {
        self.position.load(Ordering::Relaxed)
    }

    /// The next report about the song that was started last.
    pub async fn report(&mut self) -> Report {
        loop {
            match self.reports.recv().await {
                Some((song, report)) if song == self.song => return report,
                Some(_) => {}
                None => std::future::pending().await,
            }
        }
    }

    fn order(&self, order: Order) {
        if self.orders.send((self.song, order)).is_err() {
            log::error!("The speaker thread is gone");
        }
    }
}

/// The thread's side.
struct Playing {
    output: Output,
    line: Line,
    converter: Converter,
    song: u64,
    decoder: Option<Decoder>,
    running: bool,
    position: Arc<AtomicU32>,
    reports: UnboundedSender<(u64, Report)>,
}

impl Playing {
    fn run(mut self, orders: Receiver<(u64, Order)>) {
        loop {
            let order = if self.running {
                match orders.try_recv() {
                    Ok(order) => Some(order),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => break,
                }
            } else {
                match orders.recv() {
                    Ok(order) => Some(order),
                    Err(_) => break,
                }
            };
            let result = match order {
                Some((song, order)) => {
                    self.song = song;
                    self.follow(order)
                }
                None => self.play_some(),
            };
            if let Err(problem) = result {
                self.halt();
                self.decoder = None;
                self.report(Report::Failed(problem));
            }
        }
        self.halt();
    }

    fn follow(&mut self, order: Order) -> Result<(), String> {
        match order {
            Order::Play {
                audio,
                from,
                paused,
            } => {
                let (decoder, position) = Decoder::begin(audio, from)?;
                self.line.next_song();
                self.line.go_on(decoder.length(), position);
                self.decoder = Some(decoder);
                self.position.store(position, Ordering::Relaxed);
                if paused {
                    self.halt();
                    self.report(Report::Paused(position));
                } else {
                    self.start()?;
                }
            }
            Order::Pause => {
                if self.running {
                    self.halt();
                    // The rest of what was decoded is heard after the pause.
                    let behind = self.line.behind().as_millis() as u32;
                    let heard = self.position().saturating_sub(behind);
                    self.position.store(heard, Ordering::Relaxed);
                }
                if self.decoder.is_some() {
                    self.report(Report::Paused(self.position()));
                }
            }
            Order::Resume => {
                if self.decoder.is_some() {
                    self.start()?;
                }
            }
            Order::Seek(position) => {
                if let Some(decoder) = &mut self.decoder {
                    let position = decoder.seek(position)?;
                    self.line.cut();
                    self.line.go_on(decoder.length(), position);
                    self.position.store(position, Ordering::Relaxed);
                    self.report(Report::Moved(position));
                }
            }
            Order::Finish => {
                self.decoder = None;
                self.halt();
                self.line.cut();
            }
            Order::Stop => {
                self.decoder = None;
                self.line.cut();
                self.halt();
            }
        }
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.output.start().map_err(|error| error.to_string())?;
        self.running = true;
        self.report(Report::Playing(self.position()));
        Ok(())
    }

    fn halt(&mut self) {
        self.running = false;
        if let Err(error) = self.output.stop() {
            log::warn!("Could not close the audio output: {error}");
        }
    }

    /// Returns once the output has room for more.
    fn play_some(&mut self) -> Result<(), String> {
        let Some(decoder) = &mut self.decoder else {
            self.running = false;
            return Ok(());
        };
        let Some((position, samples)) = decoder.next()? else {
            // The output stays open, since most often another song follows.
            self.line.end();
            self.decoder = None;
            self.running = false;
            self.report(Report::Ended);
            return Ok(());
        };
        self.position.store(position, Ordering::Relaxed);
        self.output
            .write(AudioPacket::Samples(samples), &mut self.converter)
            .map_err(|error| error.to_string())
    }

    fn position(&self) -> u32 {
        self.position.load(Ordering::Relaxed)
    }

    fn report(&self, report: Report) {
        let _ = self.reports.send((self.song, report));
    }
}

/// Reads AAC in an MP4 file as stereo at the rate the output plays.
struct Decoder {
    file: IsoMp4Reader,
    decoder: AacDecoder,
    track: u32,
    time_base: TimeBase,
}

impl Decoder {
    /// Goes to this position, or to the start if there is no such place. Returns which it is.
    fn begin(audio: Arc<[u8]>, from: u32) -> Result<(Self, u32), String> {
        let mut decoder = Self::new(audio.clone())?;
        if from == 0 {
            return Ok((decoder, 0));
        }
        match decoder.seek(from) {
            Ok(position) => Ok((decoder, position)),
            Err(_) => Ok((Self::new(audio)?, 0)),
        }
    }

    fn new(audio: Arc<[u8]>) -> Result<Self, String> {
        let source = MediaSourceStream::new(Box::new(Cursor::new(audio)), Default::default());
        let file = IsoMp4Reader::try_new(source, &FormatOptions::default())
            .map_err(|error| error.to_string())?;
        let track = file.default_track().ok_or("the file has no audio")?;
        let details = &track.codec_params;
        let rate = details.sample_rate.unwrap_or(SAMPLE_RATE);
        if rate != SAMPLE_RATE {
            return Err(format!("audio at {rate} Hz is not supported"));
        }
        Ok(Self {
            decoder: AacDecoder::try_new(details, &DecoderOptions::default())
                .map_err(|error| error.to_string())?,
            track: track.id,
            time_base: details.time_base.unwrap_or(TimeBase::new(1, rate)),
            file,
        })
    }

    /// The next samples and their position, or nothing at the end.
    fn next(&mut self) -> Result<Option<(u32, Vec<f64>)>, String> {
        loop {
            let packet = match self.file.next_packet() {
                Ok(packet) if packet.track_id() == self.track => packet,
                Ok(_) => continue,
                Err(DecodeError::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => {
                    return Ok(None);
                }
                Err(error) => return Err(error.to_string()),
            };
            let audio = match self.decoder.decode(&packet) {
                Ok(audio) => audio,
                // Damaged pieces are short enough to leave out.
                Err(DecodeError::DecodeError(problem)) => {
                    log::warn!("Skipped damaged audio: {problem}");
                    continue;
                }
                Err(error) => return Err(error.to_string()),
            };
            let channels = audio.spec().channels.count();
            let mut samples = SampleBuffer::<f64>::new(audio.capacity() as u64, *audio.spec());
            samples.copy_interleaved_ref(audio);
            let samples = match channels {
                1 => samples.samples().iter().flat_map(|&s| [s, s]).collect(),
                _ if channels == usize::from(NUM_CHANNELS) => samples.samples().to_vec(),
                _ => return Err(format!("{channels} channels are not supported")),
            };
            return Ok(Some((self.milliseconds(packet.ts()), samples)));
        }
    }

    /// In milliseconds. Without one, songs just do not fade into each other.
    fn length(&self) -> u32 {
        let details = self.file.default_track().map(|track| &track.codec_params);
        let length = details.and_then(|details| details.n_frames);
        length.map_or(u32::MAX, |length| self.milliseconds(length))
    }

    /// Returns where it ended up.
    fn seek(&mut self, position: u32) -> Result<u32, String> {
        let to = SeekTo::Time {
            time: Time::from(f64::from(position) / 1000.),
            track_id: Some(self.track),
        };
        let reached = self
            .file
            .seek(SeekMode::Accurate, to)
            .map_err(|error| error.to_string())?;
        self.decoder.reset();
        Ok(self.milliseconds(reached.actual_ts))
    }

    fn milliseconds(&self, time: u64) -> u32 {
        let time = self.time_base.calc_time(time);
        (time.seconds * 1000) as u32 + (time.frac * 1000.) as u32
    }
}
