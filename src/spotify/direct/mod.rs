//! Playing songs from the person's Spotify library with audio from YouTube.
//!
//! Spotify only lets other apps play music for Premium accounts. For the others, Spotify still
//! says what there is to play, and this keeps the queue that Spotify's servers otherwise would.

mod queue;
mod speaker;

use std::{
    collections::HashSet,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::{Duration, Instant},
};

use librespot_core::{Session, SpotifyUri};
use librespot_metadata::audio::{AudioItem, UniqueFields};
use librespot_playback::mixer::Mixer;
use tokio::{sync::mpsc, task::JoinHandle};

use self::{
    queue::Queue,
    speaker::{Report, Speaker},
};
use super::{
    Error, Event, Events, Library, PlayOptions, Repeat, Resume, Source, Spot,
    meter::Meter,
    player::{milliseconds, seconds, send_cover, to_volume, track},
};
use crate::youtube::{self, Audio, Wanted};

/// Going back restarts a song that has played for longer than this.
const RESTART_AFTER: u32 = 3000;
/// Something bigger is wrong when this many songs in a row do not play.
const MOST_FAILURES: u32 = 3;
/// How many of the next songs to get early. More would mean many that nobody hears.
const AHEAD: usize = 3;
/// How long to only get what was asked for once YouTube has had enough.
const RESTRAINT: Duration = Duration::from_secs(10 * 60);

enum Command {
    Play(Source, PlayOptions, Resume),
    Toggle,
    Next,
    Previous,
    Seek(u32),
    Shuffled(bool),
    Repeat(Repeat),
    Prepare(String),
    /// Replaces everything that was put in the queue.
    Enqueue(Vec<String>),
    Jump(Spot),
    /// The connection to Spotify is a new one.
    Reconnect(Session, Library),
}

/// Plays until this is dropped.
pub struct DirectPlayer {
    commands: mpsc::UnboundedSender<Command>,
    mixer: Arc<dyn Mixer>,
    pub(super) meter: Meter,
}

impl DirectPlayer {
    pub fn new(session: Session, library: Library, mixer: Arc<dyn Mixer>) -> (Self, Events) {
        let (commands, received) = mpsc::unbounded_channel();
        let (events, receiver) = mpsc::unbounded_channel();
        let meter = Meter::default();
        let director = Director {
            session,
            library,
            speaker: Speaker::new(mixer.get_soft_volume(), meter.clone()),
            events,
            queue: Queue::new(Vec::new().into(), None, false, Repeat::Off),
            coming: None,
            ahead: None,
            pointed: None,
            prepared: HashSet::new(),
            restrained_until: None,
            audio: None,
            is_whole: false,
            from: 0,
            paused: false,
            failures: 0,
        };
        tokio::spawn(director.run(received));
        let player = Self {
            commands,
            mixer,
            meter,
        };
        (player, receiver)
    }

    pub fn play(&self, source: Source, options: PlayOptions, resume: Resume) {
        self.set_volume(options.volume);
        self.send(Command::Play(source, options, resume));
    }

    pub fn toggle_play(&self) {
        self.send(Command::Toggle);
    }

    pub fn next(&self) {
        self.send(Command::Next);
    }

    pub fn previous(&self) {
        self.send(Command::Previous);
    }

    pub fn seek(&self, seconds: f32) {
        self.send(Command::Seek(milliseconds(seconds)));
    }

    pub fn set_shuffled(&self, shuffled: bool) {
        self.send(Command::Shuffled(shuffled));
    }

    pub fn set_repeat(&self, repeat: Repeat) {
        self.send(Command::Repeat(repeat));
    }

    /// Gets a song that is likely to be played soon.
    pub fn prepare(&self, uri: &str) {
        self.send(Command::Prepare(uri.to_owned()));
    }

    pub fn set_queued(&self, uris: Vec<String>) {
        self.send(Command::Enqueue(uris));
    }

    pub fn jump(&self, spot: Spot) {
        self.send(Command::Jump(spot));
    }

    /// Asks Spotify over this connection from now on. The music goes on, as it is from YouTube.
    pub fn reconnect(&self, session: Session, library: Library) {
        self.send(Command::Reconnect(session, library));
    }

    pub fn set_volume(&self, volume: f32) {
        self.mixer.set_volume(to_volume(volume));
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_err() {
            log::warn!("The player is gone");
        }
    }
}

/// What was waited for.
enum Arrival {
    /// The songs of what was asked for, which one to begin with, and which come next if they are
    /// shuffled.
    Songs(Arc<[String]>, Option<usize>, PlayOptions, Vec<String>),
    Audio(Audio),
}

enum Problem {
    Spotify(Error),
    YouTube(youtube::Error),
}

/// A song on its way to the disk.
struct Fetch {
    uri: String,
    work: Work<Audio>,
    /// There once it could be played, which is before all of it is.
    audio: Option<Audio>,
}

impl Fetch {
    /// Waits until the song can be played.
    async fn begin(&mut self) -> Result<Audio, Problem> {
        if let Some(audio) = &self.audio {
            return Ok(audio.clone());
        }
        let audio = (&mut self.work).await?;
        Ok(self.audio.insert(audio).clone())
    }
}

/// Waits until the song is on the disk, or forever if there is none.
async fn finish(fetch: &mut Option<Fetch>) -> Result<(), Problem> {
    let Some(fetch) = fetch else {
        return std::future::pending().await;
    };
    let audio = fetch.begin().await?;
    audio.finished().await.map_err(Problem::YouTube)
}

/// Decides what plays.
struct Director {
    session: Session,
    library: Library,
    speaker: Speaker,
    events: mpsc::UnboundedSender<Event>,
    queue: Queue,
    /// What has to arrive before anything can play.
    coming: Option<Work<Arrival>>,
    /// One of the next songs, got early so that it starts without a wait.
    ahead: Option<Fetch>,
    /// The song the person points at.
    pointed: Option<Fetch>,
    /// Songs that were got early, or that could not be. They are on disk, not in memory.
    prepared: HashSet<String>,
    /// Nothing is got early until then.
    restrained_until: Option<Instant>,
    /// The current song's, for playing it again.
    audio: Option<Audio>,
    /// Whether nothing of it is on its way any more.
    is_whole: bool,
    /// Where the current song begins once its audio is there, in milliseconds.
    from: u32,
    paused: bool,
    failures: u32,
}

impl Director {
    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => self.follow(command),
                    None => break,
                },
                arrival = async { self.coming.as_mut().expect("checked below").await },
                    if self.coming.is_some() =>
                {
                    self.coming = None;
                    self.receive(arrival);
                }
                result = async { self.audio.as_ref().expect("checked below").finished().await },
                    if self.audio.is_some() && !self.is_whole =>
                {
                    if let Err(problem) = result {
                        log::warn!("Only a part of the song arrived: {problem}");
                    }
                    self.is_whole = true;
                    self.look_ahead();
                }
                result = finish(&mut self.ahead) => {
                    let fetch = self.ahead.take();
                    self.prepared(fetch, result);
                }
                result = finish(&mut self.pointed) => {
                    let fetch = self.pointed.take();
                    self.prepared(fetch, result);
                }
                report = self.speaker.report() => self.hear(report),
            }
        }
    }

    fn follow(&mut self, command: Command) {
        match command {
            Command::Play(source, options, resume) => {
                self.speaker.stop();
                // Skipping or a problem must not bring back what played before.
                self.queue
                    .replace(Queue::new(Vec::new().into(), None, false, Repeat::Off));
                self.audio = None;
                self.from = milliseconds(resume.position);
                self.paused = false;
                self.failures = 0;
                let library = self.library.clone();
                self.coming = Some(Work::spawn(async move {
                    let (songs, first) = match source {
                        Source::Songs { uris, first } => (uris, Some(first)),
                        Source::LikedSongs => {
                            let liked = library.liked_songs(None).uri;
                            (library.songs_of(liked).await?.into(), None)
                        }
                        Source::Collection(uri) => (library.songs_of(uri).await?.into(), None),
                    };
                    Ok(Arrival::Songs(songs, first, options, resume.upcoming))
                }));
            }
            Command::Toggle => {
                self.paused = !self.paused;
                match (&self.audio, self.paused) {
                    // Remembered for when the audio arrives.
                    (None, true) => {
                        // The last song may still be heard.
                        self.speaker.stop();
                        self.send(Event::Paused {
                            position: seconds(self.from),
                        });
                    }
                    (None, false) => self.send(Event::Loading {
                        position: seconds(self.from),
                    }),
                    (Some(_), true) => self.speaker.pause(),
                    (Some(_), false) => self.speaker.resume(),
                }
            }
            // The songs are still on their way.
            Command::Next | Command::Previous if self.queue.current().is_none() => {}
            Command::Next => {
                self.failures = 0;
                self.advance();
            }
            Command::Previous => {
                if self.speaker.position() > RESTART_AFTER && self.audio.is_some() {
                    self.speaker.seek(0);
                } else {
                    self.failures = 0;
                    self.queue.go_back();
                    self.load(0);
                }
            }
            Command::Seek(position) if self.audio.is_some() => self.speaker.seek(position),
            Command::Seek(position) => {
                self.from = position;
                self.send(Event::Loading {
                    position: seconds(position),
                });
            }
            Command::Shuffled(shuffled) => {
                self.queue.set_shuffled(shuffled);
                self.tell_what_is_next();
                self.look_ahead();
            }
            Command::Repeat(repeat) => {
                self.queue.repeat = repeat;
                self.tell_what_is_next();
                self.look_ahead();
            }
            Command::Enqueue(uris) => {
                self.queue.queued = uris.into();
                // Otherwise the songs are still on their way.
                if self.queue.current().is_some() {
                    self.tell_what_is_next();
                    self.look_ahead();
                }
            }
            Command::Jump(spot) => {
                if self.queue.current().is_some() && self.queue.jump(spot) {
                    self.failures = 0;
                    self.load(0);
                }
            }
            Command::Reconnect(session, library) => {
                self.session = session;
                self.library = library;
            }
            Command::Prepare(uri) => {
                let under_way = [&self.ahead, &self.pointed];
                let under_way = under_way
                    .into_iter()
                    .flatten()
                    .any(|fetch| fetch.uri == uri);
                if !under_way
                    && !self.is_restrained()
                    && !self.prepared.contains(&uri)
                    && self.queue.current() != Some(&uri)
                {
                    self.pointed = Some(self.fetch(uri));
                }
            }
        }
    }

    fn receive(&mut self, arrival: Result<Arrival, Problem>) {
        match arrival {
            Ok(Arrival::Songs(songs, first, options, upcoming)) => {
                let mut songs = Queue::new(songs, first, options.shuffled, options.repeat);
                if options.shuffled {
                    songs.arrange(&upcoming);
                }
                self.queue.replace(songs);
                self.load(self.from);
            }
            Ok(Arrival::Audio(audio)) => {
                self.speaker.play(audio.clone(), self.from, self.paused);
                self.audio = Some(audio);
                self.is_whole = false;
            }
            Err(Problem::Spotify(error)) => {
                let nothing = self.queue.current().is_none();
                let hopeless = nothing.then_some("Couldn't get these songs from Spotify");
                self.fail(&error.to_string(), hopeless);
            }
            Err(Problem::YouTube(error)) => {
                let hopeless = match error {
                    youtube::Error::Refused => Some("YouTube is blocking this for now. Try later"),
                    youtube::Error::NoDownloader => {
                        Some("Open Orbit again to set up playing from YouTube")
                    }
                    _ => None,
                };
                self.fail(&error.to_string(), hopeless);
            }
        }
    }

    fn hear(&mut self, report: Report) {
        match report {
            Report::Playing(position) => {
                self.failures = 0;
                self.send(Event::Playing {
                    position: seconds(position),
                });
            }
            Report::Paused(position) => self.send(Event::Paused {
                position: seconds(position),
            }),
            Report::Lost(position) => {
                self.paused = true;
                self.send(Event::Paused {
                    position: seconds(position),
                });
            }
            Report::Moved(position) => self.send(Event::Moved {
                position: seconds(position),
            }),
            Report::Waiting(position) => self.send(Event::Loading {
                position: seconds(position),
            }),
            Report::Ended => match (&self.audio, self.queue.repeat) {
                (Some(audio), Repeat::One) => self.speaker.play(audio.clone(), 0, false),
                _ => self.go_on(),
            },
            Report::Failed(problem) => {
                if let Some(uri) = self.queue.current() {
                    youtube::forget(key(uri));
                }
                self.fail(&problem, None);
            }
        }
    }

    /// Goes on with the next song, unless that is hopeless for the given reason.
    fn fail(&mut self, problem: &str, hopeless: Option<&'static str>) {
        log::error!("Could not play a song: {problem}");
        self.failures += 1;
        let many = self.failures >= MOST_FAILURES;
        if let Some(reason) = hopeless.or(many.then_some(t!("Several songs in a row didn't work")))
        {
            self.stop();
            self.send(Event::Problem(reason));
        } else {
            self.advance();
        }
    }

    fn advance(&mut self) {
        self.speaker.stop();
        self.go_on();
    }

    /// Goes on with the next song. If the last one came to its end, what is left of it is still
    /// heard.
    fn go_on(&mut self) {
        if self.queue.advance() {
            self.get(0);
        } else {
            self.stop();
        }
    }

    fn stop(&mut self) {
        self.speaker.finish();
        self.coming = None;
        self.ahead = None;
        self.pointed = None;
        self.audio = None;
        self.send(Event::Stopped);
    }

    fn tell_what_is_next(&self) {
        let up_next = self.queue.up_next();
        self.speaker.set_has_next(up_next.has_songs());
        self.send(Event::UpNext(up_next));
    }

    /// Stops, gets the current song, and plays it from there on once it arrives, in milliseconds.
    fn load(&mut self, from: u32) {
        self.speaker.stop();
        self.get(from);
    }

    fn get(&mut self, from: u32) {
        let Some(uri) = self.queue.current().map(str::to_owned) else {
            return self.stop();
        };
        self.tell_what_is_next();
        self.audio = None;
        self.from = from;
        self.paused = false;
        let under_way = self.take_fetch(&uri);
        let (session, events) = (self.session.clone(), self.events.clone());
        self.coming = Some(Work::spawn(async move {
            let item = describe(&session, &uri).await?;
            let wanted = wanted(&item);
            send_cover(&item, &events, &session);
            // Shown right away, since the audio takes a moment.
            let _ = events.send(Event::Track(track(item)));
            let position = seconds(from);
            let _ = events.send(Event::Loading { position });
            let audio = match under_way {
                Some(mut fetch) => fetch.begin().await?,
                None => youtube::audio(key(&uri), &wanted)
                    .await
                    .map_err(Problem::YouTube)?,
            };
            Ok(Arrival::Audio(audio))
        }));
    }

    /// The song's audio if it is on its way already. What else is and no longer matters is stopped.
    fn take_fetch(&mut self, uri: &str) -> Option<Fetch> {
        let ahead = self.ahead.take_if(|fetch| fetch.uri == uri);
        let pointed = self.pointed.take().filter(|fetch| fetch.uri == uri);
        let queue = &self.queue;
        self.ahead
            .take_if(|fetch| queue.upcoming(AHEAD).all(|next| next != fetch.uri));
        ahead.or(pointed)
    }

    /// Gets the next songs early, one at a time.
    fn look_ahead(&mut self) {
        // Until all of the current song is there, it matters more.
        if self.audio.is_none()
            || !self.is_whole
            || self.is_restrained()
            || self.queue.repeat == Repeat::One
        {
            return;
        }
        let under_way = self.ahead.as_ref().map(|fetch| fetch.uri.as_str());
        if under_way.is_some_and(|uri| self.queue.upcoming(AHEAD).any(|next| next == uri)) {
            return;
        }
        let pointed = self.pointed.as_ref().map(|fetch| fetch.uri.as_str());
        let next = self
            .queue
            .upcoming(AHEAD)
            .find(|uri| !self.prepared.contains(*uri) && pointed != Some(uri))
            .map(str::to_owned);
        self.ahead = next.map(|uri| self.fetch(uri));
    }

    fn fetch(&self, uri: String) -> Fetch {
        let session = self.session.clone();
        let work = Work::spawn({
            let uri = uri.clone();
            async move {
                if let Some(audio) = youtube::saved(key(&uri)).await {
                    return Ok(audio);
                }
                let item = describe(&session, &uri).await?;
                youtube::audio(key(&uri), &wanted(&item))
                    .await
                    .map_err(Problem::YouTube)
            }
        });
        Fetch {
            uri,
            work,
            audio: None,
        }
    }

    fn prepared(&mut self, fetch: Option<Fetch>, result: Result<(), Problem>) {
        if let Err(Problem::YouTube(youtube::Error::Refused)) = result {
            log::warn!("YouTube refused a song, so none are prepared for a while");
            self.restrained_until = Some(Instant::now() + RESTRAINT);
        }
        // A failure is not tried again until the song's turn comes.
        self.prepared.extend(fetch.map(|fetch| fetch.uri));
        self.look_ahead();
    }

    fn is_restrained(&self) -> bool {
        self.restrained_until
            .is_some_and(|until| Instant::now() < until)
    }

    fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }
}

async fn describe(session: &Session, uri: &str) -> Result<AudioItem, Problem> {
    let uri = SpotifyUri::from_uri(uri).map_err(Error::from)?;
    let item = AudioItem::get_file(session, uri).await;
    Ok(item.map_err(Error::from)?)
}

/// What the song's audio is saved under.
fn key(uri: &str) -> &str {
    uri.rsplit(':').next().unwrap_or_default()
}

fn wanted(item: &AudioItem) -> Wanted {
    let (artists, album) = match &item.unique_fields {
        UniqueFields::Track { artists, album, .. } => (
            artists.iter().map(|artist| artist.name.clone()).collect(),
            album.clone(),
        ),
        other => (vec![other.artists_display()], String::new()),
    };
    Wanted {
        title: item.name.clone(),
        artists,
        album,
        duration: item.duration_ms as f32 / 1000.,
    }
}

impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        Self::Spotify(error)
    }
}

/// Something going on in the background, stopped if this is dropped.
struct Work<T>(JoinHandle<Result<T, Problem>>);

impl<T: Send + 'static> Work<T> {
    fn spawn(work: impl Future<Output = Result<T, Problem>> + Send + 'static) -> Self {
        Self(tokio::spawn(work))
    }
}

impl<T> Future for Work<T> {
    type Output = Result<T, Problem>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(cx).map(|result| {
            result.unwrap_or_else(|error| Err(Error::Unavailable(error.to_string()).into()))
        })
    }
}

impl<T> Drop for Work<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
