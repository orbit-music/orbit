use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{Context, Image, SharedString, Task};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{clock::Clock, left_off::LeftOff};
use crate::{
    spotify::{
        self, Event, Events, Meter, Obstacle, PlayOptions, Player, Repeat, Resume, Sound, Source,
        Spot, UpNext, YouTubePlayers,
    },
    ui::picture,
};

/// How often the time shown moves on while music plays.
const TICK: Duration = Duration::from_millis(250);
/// Every skip loads a track, so a held key or frantic clicking must not start one after another.
const SKIP_INTERVAL: Duration = Duration::from_millis(250);
/// How long music gets to begin before asking for it again is allowed.
const START_PATIENCE: Duration = Duration::from_secs(5);
/// How long the pointer rests on a song before it counts as interest.
const POINTING: Duration = Duration::from_millis(250);
/// Most tracks begin sooner than this, so saying that they load would only flicker.
const LOADING_SHOWN_AFTER: Duration = Duration::from_millis(400);
/// How many of the next songs the player tells about.
const MOST_UPCOMING: usize = 100;
/// Going back restarts a song that is further along than this, in seconds.
const RESTART_AFTER: f32 = 3.;

/// What the person wanted to hear before music could play.
enum Wish {
    /// Whatever the play button plays.
    Anything,
    Source(Source),
}

/// What is playing and how.
///
/// Spotify's player decides what happens; this mirrors its [`Event`]s for the interface and
/// passes the person's wishes on.
pub struct Playback {
    /// Present while someone is signed in.
    player: Option<Player>,
    /// Why there is no player although someone is signed in.
    obstacle: Option<Obstacle>,
    /// What to play once the setup is done.
    wish: Option<Wish>,
    /// The wish is new, and nobody said yet what has to happen first.
    asks: bool,
    /// How much of the setup is done, from 0 to 1, while that goes on.
    preparing: Option<f32>,
    track: Option<Track>,
    playing: bool,
    clock: Clock,
    /// Where the person is dragging to on the seek bar.
    scrubbing: Option<f32>,
    shuffled: bool,
    repeat: Repeat,
    /// From 0 to 1, and remembered while muted.
    volume: f32,
    muted: bool,
    sound: Sound,
    /// Music was asked for and has not begun. Until it does, the player reports settings that
    /// are about to be replaced by the ones here.
    starting: bool,
    last_start: Option<Instant>,
    last_skip: Option<Instant>,
    /// Since when the track is on its way.
    loading: Option<Instant>,
    /// The songs after the current one.
    up_next: UpNext,
    /// What was asked to play last, unless only Spotify knows its songs.
    songs: Option<Arc<[String]>>,
    /// The track is from last time. The player knows nothing of it until it plays.
    resting: bool,
    /// What the player says comes next while something else is shown.
    heard: Option<UpNext>,
    /// Who listens.
    username: String,
    /// Where they left off, until there is a player.
    left: Option<LeftOff>,
    /// The liked songs, if they are not the same as on Spotify.
    liked_songs: Option<Arc<[String]>>,
    /// The person has no liked songs yet, so there is nothing to begin with.
    likes_nothing: bool,
    /// Why the music stopped although there was more to play.
    problem: Option<&'static str>,
    /// The song under the pointer, which is prepared if the pointer stays.
    pointing: Option<(SharedString, Task<()>)>,
    listener: Task<()>,
    ticker: Task<()>,
}

/// How the person likes to listen, which outlasts what is playing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Habits {
    pub volume: f32,
    pub shuffled: bool,
    pub repeat: Repeat,
}

impl Default for Habits {
    fn default() -> Self {
        Self {
            volume: 0.6,
            shuffled: false,
            repeat: Repeat::Off,
        }
    }
}

/// What shows of playback in different places, apart from the time, which passes all along.
#[derive(Clone, PartialEq)]
pub struct Situation {
    track: Option<(SharedString, SharedString, SharedString)>,
    has_cover: bool,
    playing: bool,
    starting: bool,
    loading: bool,
    connected: bool,
    obstacle: Option<Obstacle>,
    needs_setup: bool,
    preparing: Option<f32>,
    problem: Option<&'static str>,
    shuffled: bool,
    repeat: Repeat,
    volume: f32,
    muted: bool,
}

pub struct Track {
    uri: SharedString,
    pub title: SharedString,
    pub artist: SharedString,
    /// Length in seconds.
    pub duration: f32,
    pub cover: Option<Arc<Image>>,
}

impl Track {
    pub fn uri(&self) -> &SharedString {
        &self.uri
    }
}

impl Playback {
    pub fn new(habits: Habits, sound: Sound) -> Self {
        Self {
            player: None,
            obstacle: None,
            wish: None,
            asks: false,
            preparing: None,
            track: None,
            playing: false,
            clock: Clock::default(),
            scrubbing: None,
            shuffled: habits.shuffled,
            repeat: habits.repeat,
            volume: habits.volume.clamp(0., 1.),
            muted: false,
            sound,
            starting: false,
            last_start: None,
            last_skip: None,
            loading: None,
            up_next: UpNext::default(),
            songs: None,
            resting: false,
            heard: None,
            username: String::new(),
            left: None,
            liked_songs: None,
            likes_nothing: false,
            problem: None,
            pointing: None,
            listener: Task::ready(()),
            ticker: Task::ready(()),
        }
    }

    /// Plays through `player` from now on.
    pub fn connect(&mut self, player: Player, mut events: Events, cx: &mut Context<Self>) {
        self.player = Some(player);
        self.obstacle = None;
        if let Some(left) = self.left.take() {
            self.rest(left);
        }
        self.listener = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let handled = this.update(cx, |this, cx| {
                    this.handle(event, cx);
                    this.update_ticker(cx);
                    cx.notify();
                });
                if handled.is_err() {
                    break;
                }
            }
        });
        match self.wish.take() {
            Some(Wish::Anything) => self.toggle_play(),
            Some(Wish::Source(source)) => self.start(source),
            None => {}
        }
        cx.notify();
    }

    /// Goes on with a new connection to Spotify, without a break in the music.
    pub fn reconnect(&self, players: &YouTubePlayers) {
        self.command(|player| players.take_over(player));
    }

    /// Stops the music, which cannot play again until this is out of the way.
    pub fn obstruct(&mut self, obstacle: Obstacle, cx: &mut Context<Self>) {
        self.disconnect(cx);
        self.obstacle = Some(obstacle);
    }

    /// Stops the music and gives the player up.
    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.left = self.left_off().or(self.left.take());
        self.resting = false;
        self.heard = None;
        self.songs = None;
        self.player = None;
        self.obstacle = None;
        self.wish = None;
        self.listener = Task::ready(());
        self.up_next = UpNext::default();
        self.handle(Event::Stopped, cx);
        self.update_ticker(cx);
        cx.notify();
    }

    /// Finds out where this person left off, which shows once there is a player. What played before
    /// the app was closed only counts if they want that.
    pub fn recall(&mut self, username: String, after_closing: bool) {
        if self
            .left
            .as_ref()
            .is_none_or(|left| left.username != username)
        {
            self.left = after_closing.then(|| LeftOff::load(&username)).flatten();
        }
        self.username = username;
    }

    pub fn forget_left_off(&mut self) {
        self.left = None;
        LeftOff::forget();
    }

    /// Where the person is in the music, to go on there next time.
    pub fn left_off(&self) -> Option<LeftOff> {
        let track = self.track.as_ref()?;
        let (songs, _) = self.list()?;
        Some(LeftOff {
            username: self.username.clone(),
            track: spotify::Track {
                uri: track.uri.to_string(),
                title: track.title.to_string(),
                artist: track.artist.to_string(),
                duration: track.duration,
            },
            position: self.clock.position().clamp(0., track.duration),
            songs: songs.to_vec(),
            queued: self.up_next.queued.clone(),
            upcoming: self.up_next.upcoming.clone(),
        })
    }

    /// Shows what played last time, without playing it.
    fn rest(&mut self, left: LeftOff) {
        self.command(|player| player.prepare(&left.track.uri));
        self.track = Some(left.track.into());
        self.clock = Clock::stopped(left.position);
        self.songs = Some(left.songs.into());
        self.up_next = UpNext {
            queued: left.queued,
            upcoming: left.upcoming,
        };
        self.resting = true;
    }

    /// The songs that the current one is from, and which of them it is.
    fn list(&self) -> Option<(Arc<[String]>, usize)> {
        let current = &self.track.as_ref()?.uri;
        let upcoming = &self.up_next.upcoming;
        let next = upcoming.first();
        let is_followed = |songs: &[String], ix: usize| {
            let after = songs.get(ix + 1).or(songs.first());
            next.is_none_or(|next| after == Some(next))
        };
        // Something else may play by now, such as a song from the queue.
        let known = self.songs.as_ref().and_then(|songs| {
            let mut places = (0..songs.len()).filter(|&ix| **current == *songs[ix]);
            let place = if self.shuffled {
                places
                    .next()
                    .filter(|_| next.is_none_or(|next| songs.contains(next)))
            } else {
                places.find(|&ix| is_followed(songs, ix))
            };
            Some((songs.clone(), place?))
        });
        known.or_else(|| {
            let songs = [current.to_string()].into_iter();
            Some((songs.chain(upcoming.iter().cloned()).collect(), 0))
        })
    }

    /// The track that is shown without its cover because the player did not load it.
    pub fn missing_cover(&self) -> Option<SharedString> {
        let track = self.track.as_ref().filter(|_| self.resting)?;
        track.cover.is_none().then(|| track.uri.clone())
    }

    pub fn show_cover(&mut self, uri: &str, image: Vec<u8>, cx: &mut Context<Self>) {
        let uri = uri.to_owned();
        self.handle(Event::Cover { uri, image }, cx);
        cx.notify();
    }

    pub fn is_connected(&self) -> bool {
        self.player.is_some()
    }

    /// Whether pressing play does something, if only to begin the setup.
    pub fn can_play(&self) -> bool {
        self.is_connected() || self.needs_setup()
    }

    /// Whether the play button does something: go on, or begin with the liked songs.
    pub fn can_toggle_play(&self) -> bool {
        self.needs_setup() || self.is_connected() && (self.track.is_some() || !self.likes_nothing)
    }

    /// Whether only a download is missing.
    pub fn needs_setup(&self) -> bool {
        self.obstacle == Some(Obstacle::NeedsDownloader)
    }

    /// Whether something should play that has to wait for the setup.
    pub fn has_wish(&self) -> bool {
        self.wish.is_some()
    }

    /// Whether the person should hear what has to happen first. That is once for every wish.
    pub fn take_question(&mut self) -> bool {
        std::mem::take(&mut self.asks) && self.wish.is_some()
    }

    pub fn ask_again(&mut self, cx: &mut Context<Self>) {
        self.asks = true;
        cx.notify();
    }

    fn wish_for(&mut self, wish: Wish) {
        self.wish = self.needs_setup().then_some(wish);
        self.asks = self.wish.is_some();
    }

    pub fn preparing(&self) -> Option<f32> {
        self.preparing
    }

    pub fn set_preparing(&mut self, share: Option<f32>, cx: &mut Context<Self>) {
        self.preparing = share;
        cx.notify();
    }

    pub fn forget_wish(&mut self) {
        self.wish = None;
    }

    pub fn obstacle(&self) -> Option<Obstacle> {
        self.obstacle
    }

    pub fn situation(&self) -> Situation {
        let track = self.track.as_ref();
        let names = |track: &Track| {
            let Track {
                uri, title, artist, ..
            } = track;
            (uri.clone(), title.clone(), artist.clone())
        };
        Situation {
            track: track.map(names),
            has_cover: track.is_some_and(|track| track.cover.is_some()),
            playing: self.playing,
            starting: self.starting,
            loading: self.is_loading(),
            connected: self.is_connected(),
            obstacle: self.obstacle,
            needs_setup: self.needs_setup(),
            preparing: self.preparing,
            problem: self.problem,
            shuffled: self.shuffled,
            repeat: self.repeat,
            volume: self.volume,
            muted: self.muted,
        }
    }

    /// Shows how loud the music is, if there may be any.
    pub fn meter(&self) -> Option<&Meter> {
        self.player.as_ref().map(Player::meter)
    }

    pub fn track(&self) -> Option<&Track> {
        self.track.as_ref()
    }

    /// Whether this is the current track, playing or not.
    pub fn is_current(&self, uri: &str) -> bool {
        self.track.as_ref().is_some_and(|track| track.uri == uri)
    }

    /// Seconds into the current track, or where it is being dragged to.
    pub fn position(&self) -> f32 {
        self.scrubbing
            .unwrap_or_else(|| self.clock.position())
            .clamp(0., self.duration())
    }

    /// Seconds into the current track, wherever the person is dragging to.
    pub fn progress(&self) -> f32 {
        self.clock.position().clamp(0., self.duration())
    }

    /// The current track's length in seconds.
    pub fn duration(&self) -> f32 {
        self.track.as_ref().map_or(0., |track| track.duration)
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Whether it plays and does not have to load first.
    pub fn is_moving(&self) -> bool {
        self.playing && self.loading.is_none()
    }

    pub fn is_starting(&self) -> bool {
        self.starting
    }

    /// Whether the track takes a while to begin.
    pub fn is_loading(&self) -> bool {
        self.loading
            .is_some_and(|since| since.elapsed() >= LOADING_SHOWN_AFTER)
    }

    pub fn problem(&self) -> Option<&'static str> {
        self.problem
    }

    /// The pointer came to this song or left it. A song it rests on gets a head start.
    pub fn point_at(&mut self, uri: &SharedString, there: bool, cx: &mut Context<Self>) {
        if there {
            let uri = uri.clone();
            let wait = cx.spawn({
                let uri = uri.clone();
                async move |this, cx| {
                    cx.background_executor().timer(POINTING).await;
                    let _ = this.update(cx, |this, _| this.command(|player| player.prepare(&uri)));
                }
            });
            self.pointing = Some((uri, wait));
        } else {
            // The pointer may have come to the next song before it left this one.
            self.pointing.take_if(|(pointed, _)| pointed == uri);
        }
    }

    pub fn is_shuffled(&self) -> bool {
        self.shuffled
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn habits(&self) -> Habits {
        Habits {
            volume: self.volume,
            shuffled: self.shuffled,
            repeat: self.repeat,
        }
    }

    pub fn sound(&self) -> Sound {
        self.sound
    }

    pub fn set_sound(&mut self, sound: Sound) {
        if self.sound != sound {
            self.sound = sound;
            self.command(|player| player.set_sound(sound));
        }
    }

    /// The volume you would hear: 0 while muted.
    pub fn audible_volume(&self) -> f32 {
        if self.muted { 0. } else { self.volume }
    }

    /// Pauses or resumes, or starts the liked songs if nothing is playing.
    pub fn toggle_play(&mut self) {
        if !self.can_toggle_play() {
            return;
        }
        let Some(player) = &self.player else {
            return self.wish_for(Wish::Anything);
        };
        if self.resting {
            self.go_on(self.clock.position());
        } else if self.track.is_some() {
            player.toggle_play();
        } else if !self.starting || is_due(self.last_start, START_PATIENCE) {
            match self.liked_songs.clone() {
                Some(songs) => self.play_all(songs),
                None => self.start(Source::LikedSongs),
            }
        }
    }

    /// Plays, unless it does already or is about to.
    pub fn resume(&mut self) {
        if !self.playing && self.loading.is_none() {
            self.toggle_play();
        }
    }

    /// Pauses, and returns whether something played.
    pub fn pause(&mut self) -> bool {
        let plays = self.playing || self.loading.is_some();
        if plays {
            self.toggle_play();
        }
        plays
    }

    /// Sets the liked songs, if they are not the same as on Spotify.
    pub fn set_liked_songs(&mut self, songs: Option<Arc<[String]>>) {
        self.liked_songs = songs;
    }

    /// Says whether it is known that the person has no liked songs.
    pub fn set_likes_nothing(&mut self, likes_nothing: bool) {
        self.likes_nothing = likes_nothing;
    }

    /// Plays all of these, beginning anywhere if they are shuffled.
    pub fn play_all(&mut self, uris: Arc<[String]>) {
        if uris.is_empty() {
            return;
        }
        let first = if self.shuffled {
            (Uuid::new_v4().as_u128() % uris.len() as u128) as usize
        } else {
            0
        };
        self.play(Source::Songs { uris, first });
    }

    /// Plays something else from now on.
    pub fn play(&mut self, source: Source) {
        if is_due(self.last_start, SKIP_INTERVAL) {
            self.start(source);
        }
    }

    /// Plays these songs from `first` on, or pauses and resumes that one if it is the current one.
    pub fn play_or_pause(&mut self, uris: Arc<[String]>, first: usize) {
        if self.is_current(&uris[first]) {
            // Clicking again out of impatience must not pause it.
            if self.loading.is_none() {
                self.toggle_play();
            }
        } else {
            self.play(Source::Songs { uris, first });
        }
    }

    pub fn up_next(&self) -> &UpNext {
        &self.up_next
    }

    /// Puts songs in the queue, right after the current one or behind the others there. If there
    /// is no current one, they play now.
    pub fn enqueue(&mut self, uris: Vec<String>, right_after: bool) {
        if uris.is_empty() {
            return;
        }
        if self.track.is_none() && !self.starting {
            self.play(Source::Songs {
                uris: uris.into(),
                first: 0,
            });
            return;
        }
        let mut queued = self.up_next.queued.clone();
        let at = if right_after { 0 } else { queued.len() };
        queued.splice(at..at, uris);
        self.set_queued(queued);
    }

    /// Takes a song out of the queue and returns it.
    pub fn unqueue(&mut self, ix: usize) -> Option<String> {
        let mut queued = self.up_next.queued.clone();
        let song = (ix < queued.len()).then(|| queued.remove(ix));
        if song.is_some() {
            self.set_queued(queued);
        }
        song
    }

    /// Puts songs back in the queue where they were.
    pub fn requeue(&mut self, songs: Vec<String>, ix: usize) {
        let mut queued = self.up_next.queued.clone();
        // It got shorter if some of it played in the meantime.
        let ix = ix.min(queued.len());
        queued.splice(ix..ix, songs);
        self.set_queued(queued);
    }

    /// Takes those of the songs out of the queue again that were just added and did not play yet.
    pub fn take_back(&mut self, songs: &[String], right_after: bool) {
        let mut queued = self.up_next.queued.clone();
        for song in songs.iter().rev() {
            let mut places = queued.iter();
            let place = if right_after {
                places.position(|other| other == song)
            } else {
                places.rposition(|other| other == song)
            };
            if let Some(ix) = place {
                queued.remove(ix);
            }
        }
        if queued != self.up_next.queued {
            self.set_queued(queued);
        }
    }

    /// Moves a song in the queue to the place of another.
    pub fn reorder_queue(&mut self, from: usize, to: usize) {
        let mut queued = self.up_next.queued.clone();
        if from != to && from.max(to) < queued.len() {
            let song = queued.remove(from);
            queued.insert(to, song);
            self.set_queued(queued);
        }
    }

    /// Empties the queue and returns what was in it.
    pub fn clear_queue(&mut self) -> Vec<String> {
        let queued = self.up_next.queued.clone();
        self.set_queued(Vec::new());
        queued
    }

    /// It shows at once. The player confirms it when it has done the same.
    fn set_queued(&mut self, queued: Vec<String>) {
        if !self.resting {
            self.command(|player| player.set_queued(&self.up_next.queued, queued.clone()));
        }
        self.up_next.queued = queued;
    }

    /// Plays one of the songs to come right away.
    pub fn jump(&mut self, spot: Spot) {
        let known = match spot {
            Spot::Queued(ix) => ix < self.up_next.queued.len(),
            Spot::Upcoming(ix) => ix < self.up_next.upcoming.len(),
        };
        if known && self.resting {
            self.leave_for(spot);
        } else if known {
            let options = self.options();
            self.skip(|this, player| player.jump(spot, &this.up_next, options));
        }
    }

    fn options(&self) -> PlayOptions {
        PlayOptions {
            shuffled: self.shuffled,
            repeat: self.repeat,
            volume: self.audible_volume(),
        }
    }

    /// Plays the track from last time from this position on, in seconds.
    fn go_on(&mut self, position: f32) {
        if let Some((uris, first)) = self.list() {
            let upcoming = self.up_next.upcoming.clone();
            self.begin(Source::Songs { uris, first }, Resume { position, upcoming });
        }
    }

    /// Plays one of the songs to come instead of the track from last time.
    fn leave_for(&mut self, spot: Spot) {
        let mut upcoming = self.up_next.upcoming.clone();
        let (uris, first) = match spot {
            Spot::Queued(ix) => {
                let song = self.up_next.queued.drain(..=ix).next_back();
                let songs = song.into_iter().chain(upcoming.iter().cloned());
                (songs.collect(), 0)
            }
            Spot::Upcoming(ix) => {
                let songs = Arc::from(&*upcoming);
                upcoming.drain(..=ix);
                (songs, ix)
            }
        };
        let position = 0.;
        self.begin(Source::Songs { uris, first }, Resume { position, upcoming });
    }

    fn start(&mut self, source: Source) {
        self.begin(source, Resume::default());
    }

    fn begin(&mut self, source: Source, resume: Resume) {
        let Some(player) = &self.player else {
            return self.wish_for(Wish::Source(source));
        };
        self.songs = match &source {
            Source::Songs { uris, .. } => Some(uris.clone()),
            _ => None,
        };
        player.play(source, self.options(), resume);
        if std::mem::take(&mut self.resting) {
            // It does not have the queue from last time yet.
            self.heard = None;
            if !self.up_next.queued.is_empty() {
                player.set_queued(&[], self.up_next.queued.clone());
            }
        }
        self.starting = true;
        self.problem = None;
        self.last_start = Some(Instant::now());
    }

    pub fn next(&mut self) {
        if self.resting {
            let spot = match self.up_next.queued.is_empty() {
                true => Spot::Upcoming(0),
                false => Spot::Queued(0),
            };
            return self.jump(spot);
        }
        self.skip(|_, player| player.next());
    }

    pub fn previous(&mut self) {
        if self.resting {
            return match self.list() {
                Some((uris, at)) if at > 0 && self.position() <= RESTART_AFTER => {
                    let first = at - 1;
                    self.start(Source::Songs { uris, first });
                }
                _ => self.go_on(0.),
            };
        }
        self.skip(|_, player| player.previous());
    }

    fn skip(&mut self, skip: impl FnOnce(&Self, &Player)) {
        if is_due(self.last_skip, SKIP_INTERVAL) {
            self.last_skip = Some(Instant::now());
            self.command(|player| skip(self, player));
        }
    }

    /// Shows another position without going there yet, while the person drags.
    pub fn scrub(&mut self, position: f32) {
        if self.track.is_some() {
            self.scrubbing = Some(position);
        }
    }

    pub fn seek(&mut self, position: f32) {
        self.scrubbing = None;
        if self.track.is_some() {
            self.clock = self.clock.moved_to(position);
            if !self.resting {
                self.command(|player| player.seek(position));
            }
        }
    }

    pub fn toggle_shuffle(&mut self) {
        let list = self.list().filter(|_| self.resting);
        self.shuffled = !self.shuffled;
        if let Some((songs, at)) = list {
            self.up_next.upcoming = if self.shuffled {
                let others = songs.iter().enumerate().filter(|(ix, _)| *ix != at);
                let mut others: Vec<_> = others.map(|(_, song)| song.clone()).collect();
                others.sort_by_cached_key(|_| Uuid::new_v4());
                others.truncate(MOST_UPCOMING);
                others
            } else {
                let rest = songs[at + 1..].iter();
                rest.take(MOST_UPCOMING).cloned().collect()
            };
            self.songs = Some(songs);
        } else if self.track.is_some() {
            self.command(|player| player.set_shuffled(self.shuffled));
        }
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        if self.track.is_some() && !self.resting {
            self.command(|player| player.set_repeat(self.repeat));
        }
    }

    /// Changes the volume without telling other devices yet, while the person drags.
    pub fn preview_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0., 1.);
        self.muted = false;
        self.command(|player| player.preview_volume(self.volume));
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.preview_volume(volume);
        self.send_volume();
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.send_volume();
    }

    fn send_volume(&self) {
        self.command(|player| player.set_volume(self.audible_volume()));
    }

    fn command(&self, command: impl FnOnce(&Player)) {
        if let Some(player) = &self.player {
            command(player);
        }
    }

    fn handle(&mut self, event: Event, cx: &mut Context<Self>) {
        let old_cover = self.track.as_ref().and_then(|track| track.cover.clone());
        self.apply(event);
        // Decoded images stay in memory until they are let go of.
        if let Some(old) = old_cover
            && self.track.as_ref().and_then(|track| track.cover.as_ref()) != Some(&old)
        {
            old.remove_asset(cx);
        }
    }

    fn apply(&mut self, event: Event) {
        if self.resting {
            match event {
                // Someone started music here from another device.
                Event::Track(_) | Event::Loading { .. } | Event::Playing { .. } => {
                    self.resting = false;
                    self.up_next = self.heard.take().unwrap_or_default();
                }
                Event::UpNext(up_next) => {
                    self.heard = Some(up_next);
                    return;
                }
                Event::Paused { .. } | Event::Moved { .. } | Event::Stopped => return,
                _ => {}
            }
        }
        match event {
            Event::Track(track) => {
                self.starting = false;
                self.problem = None;
                // The same track comes by again when it repeats.
                if self.track.as_ref().is_none_or(|old| old.uri != track.uri) {
                    self.scrubbing = None;
                    self.track = Some(track.into());
                }
            }
            Event::Cover { uri, image } => {
                if let Some(track) = &mut self.track
                    && track.uri == uri
                    && track.cover.is_none()
                {
                    track.cover = picture(image);
                }
            }
            Event::Loading { position } => {
                self.loading.get_or_insert_with(Instant::now);
                self.clock = Clock::stopped(position);
            }
            Event::UpNext(up_next) => self.up_next = up_next,
            Event::Problem(problem) => self.problem = Some(problem),
            Event::Playing { position } => {
                self.playing = true;
                self.loading = None;
                self.clock = Clock::running(position);
            }
            Event::Paused { position } => {
                self.playing = false;
                self.loading = None;
                self.clock = Clock::stopped(position);
            }
            Event::Moved { position } => self.clock = self.clock.moved_to(position),
            Event::Stopped => {
                self.track = None;
                self.playing = false;
                self.starting = false;
                self.loading = None;
                self.scrubbing = None;
                self.up_next.upcoming.clear();
                self.clock = Clock::default();
            }
            Event::Volume(_) | Event::Shuffled(_) | Event::Repeat(_) if self.starting => {}
            // Muting is the app's own idea; to Spotify the volume is just 0.
            Event::Volume(volume) if self.muted && volume == 0. => {}
            Event::Volume(volume) => {
                self.volume = volume;
                self.muted = false;
            }
            Event::Shuffled(shuffled) => self.shuffled = shuffled,
            Event::Repeat(repeat) => self.repeat = repeat,
        }
    }

    /// Refreshes the time shown while it moves.
    fn update_ticker(&mut self, cx: &mut Context<Self>) {
        self.ticker = if self.playing || self.loading.is_some() {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        } else {
            Task::ready(())
        };
    }
}

fn is_due(last: Option<Instant>, interval: Duration) -> bool {
    last.is_none_or(|last| last.elapsed() >= interval)
}

impl From<spotify::Track> for Track {
    fn from(track: spotify::Track) -> Self {
        Self {
            uri: track.uri.into(),
            title: track.title.into(),
            artist: track.artist.into(),
            duration: track.duration,
            cover: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(uri: &str) -> Event {
        Event::Track(spotify::Track {
            uri: uri.into(),
            title: "Title".into(),
            artist: "Artist".into(),
            duration: 200.,
        })
    }

    fn playback() -> Playback {
        let sound = Sound {
            quality: spotify::SoundQuality::High,
            even_volume: false,
        };
        Playback::new(Habits::default(), sound)
    }

    fn after(events: impl IntoIterator<Item = Event>) -> Playback {
        let mut playback = playback();
        for event in events {
            playback.apply(event);
        }
        playback
    }

    #[test]
    fn the_queue_can_be_rearranged() {
        let mut playback = after([track("a")]);
        let queued = |playback: &Playback| playback.up_next().queued.join("");
        playback.enqueue(vec!["b".into(), "c".into()], false);
        playback.enqueue(vec!["d".into()], false);
        playback.enqueue(vec!["x".into()], true);
        assert_eq!(queued(&playback), "xbcd");
        playback.reorder_queue(0, 2);
        assert_eq!(queued(&playback), "bcxd");
        playback.reorder_queue(3, 0);
        assert_eq!(queued(&playback), "dbcx");
        playback.reorder_queue(3, 4);
        playback.unqueue(1);
        playback.unqueue(9);
        assert_eq!(queued(&playback), "dcx");
        playback.enqueue(vec!["y".into(), "c".into()], false);
        playback.take_back(&["y".into(), "c".into()], false);
        playback.enqueue(vec!["c".into()], true);
        playback.take_back(&["c".into()], true);
        assert_eq!(queued(&playback), "dcx");
        let song = playback.unqueue(1).unwrap();
        playback.requeue(vec![song], 1);
        let all = playback.clear_queue();
        assert_eq!(queued(&playback), "");
        playback.requeue(all, 5);
        assert_eq!(queued(&playback), "dcx");
    }

    fn owned(songs: &str) -> Vec<String> {
        songs.chars().map(String::from).collect()
    }

    /// Someone listened to `songs`, and came back later.
    fn back(songs: &str, now: &str, queued: &str, upcoming: &str) -> Playback {
        let up_next = UpNext {
            queued: owned(queued),
            upcoming: owned(upcoming),
        };
        let mut before = after([
            track(now),
            Event::UpNext(up_next),
            Event::Playing { position: 42. },
        ]);
        before.songs = Some(owned(songs).into());
        let mut back = playback();
        back.rest(before.left_off().unwrap());
        back
    }

    #[test]
    fn the_music_waits_where_it_was_left() {
        let playback = back("abcd", "b", "q", "cd");
        assert!(playback.is_current("b") && !playback.is_playing());
        assert!((42.0..43.).contains(&playback.position()));
        assert_eq!(playback.up_next().queued, ["q"]);
        let (songs, at) = playback.list().unwrap();
        assert_eq!((songs.join("").as_str(), at), ("abcd", 1));
        // Leaving again without playing anything changes nothing.
        assert_eq!(playback.left_off().unwrap().songs, owned("abcd"));
    }

    #[test]
    fn songs_from_elsewhere_go_on_with_what_comes_next() {
        // The first is from the queue, and the other is in the list twice.
        let list = |playback: Playback| {
            let (songs, at) = playback.list().unwrap();
            (songs.join(""), at)
        };
        assert_eq!(list(back("abcd", "x", "", "cd")), ("xcd".into(), 0));
        assert_eq!(list(back("abac", "a", "", "c")), ("abac".into(), 2));
        assert_eq!(list(back("abc", "c", "", "")), ("abc".into(), 2));
    }

    #[test]
    fn shuffling_what_waits_changes_what_comes_next() {
        let mut playback = back("abcd", "b", "", "cd");
        playback.toggle_shuffle();
        let mut next = playback.up_next().upcoming.clone();
        next.sort();
        assert_eq!(next, ["a", "c", "d"]);
        playback.toggle_shuffle();
        assert_eq!(playback.up_next().upcoming, ["c", "d"]);
    }

    #[test]
    fn what_waits_only_goes_once_something_plays() {
        let mut playback = back("ab", "a", "", "b");
        let other = UpNext {
            queued: Vec::new(),
            upcoming: vec!["y".into()],
        };
        playback.apply(Event::UpNext(other));
        playback.apply(Event::Stopped);
        assert!(playback.is_current("a"));
        assert_eq!(playback.up_next().upcoming, ["b"]);
        playback.apply(track("x"));
        assert!(playback.is_current("x"));
        assert_eq!(playback.up_next().upcoming, ["y"]);
    }

    #[test]
    fn queued_songs_outlast_the_music() {
        let up_next = UpNext {
            queued: vec!["q".into()],
            upcoming: vec!["b".into()],
        };
        let playback = after([track("a"), Event::UpNext(up_next), Event::Stopped]);
        assert_eq!(playback.up_next().queued, ["q"]);
        assert!(playback.up_next().upcoming.is_empty());
    }

    #[test]
    fn skips_in_quick_succession_count_once() {
        let mut playback = playback();
        playback.next();
        let first = playback.last_skip;
        playback.previous();
        assert_eq!(playback.last_skip, first);

        let earlier = Instant::now().checked_sub(SKIP_INTERVAL);
        playback.last_skip = earlier;
        playback.next();
        assert_ne!(playback.last_skip, earlier);
    }

    const JPEG: [u8; 3] = [0xff, 0xd8, 0xff];

    #[test]
    fn time_follows_the_player_and_stays_within_the_track() {
        let mut playback = after([track("a"), Event::Playing { position: 30. }]);
        assert!(playback.is_playing());
        assert!((30.0..31.).contains(&playback.position()));

        playback.apply(Event::Paused { position: 42. });
        assert!(!playback.is_playing());
        assert_eq!(playback.position(), 42.);

        playback.apply(Event::Moved { position: 500. });
        assert_eq!(playback.position(), 200.);
    }

    #[test]
    fn dragging_only_shows_a_position_until_it_is_let_go() {
        let mut playback = after([track("a"), Event::Paused { position: 10. }]);
        playback.scrub(100.);
        playback.apply(Event::Moved { position: 11. });
        assert_eq!(playback.position(), 100.);
        playback.seek(120.);
        assert_eq!(playback.position(), 120.);
    }

    #[test]
    fn a_cover_only_goes_to_its_own_track() {
        let cover = |uri: &str| Event::Cover {
            uri: uri.into(),
            image: JPEG.into(),
        };
        let mut playback = after([track("a"), track("b"), cover("a")]);
        assert!(playback.track().unwrap().cover.is_none());
        playback.apply(cover("b"));
        playback.apply(track("b"));
        assert!(playback.track().unwrap().cover.is_some());
    }

    #[test]
    fn nothing_is_left_once_the_music_moves_elsewhere() {
        let playback = after([track("a"), Event::Playing { position: 30. }, Event::Stopped]);
        assert!(playback.track().is_none());
        assert!(!playback.is_playing());
        assert_eq!((playback.position(), playback.duration()), (0., 0.));
    }

    #[test]
    fn settings_chosen_before_playing_are_kept() {
        let mut playback = after([]);
        playback.toggle_shuffle();
        playback.starting = true;
        playback.apply(Event::Shuffled(false));
        playback.apply(Event::Volume(0.1));
        assert!(playback.is_shuffled());
        assert_eq!(playback.audible_volume(), 0.6);

        playback.apply(track("a"));
        playback.apply(Event::Shuffled(false));
        assert!(!playback.is_shuffled());
    }

    #[test]
    fn a_track_only_counts_as_loading_if_it_takes_a_while() {
        let mut playback = after([track("a"), Event::Loading { position: 0. }]);
        assert!(!playback.is_loading());
        playback.loading = Instant::now().checked_sub(LOADING_SHOWN_AFTER);
        assert!(playback.is_loading());
        playback.apply(Event::Playing { position: 0. });
        assert!(!playback.is_loading());
    }

    #[test]
    fn a_problem_is_shown_until_something_plays() {
        let mut playback = after([track("a"), Event::Stopped, Event::Problem("why")]);
        assert_eq!(playback.problem(), Some("why"));
        playback.apply(track("b"));
        assert_eq!(playback.problem(), None);
    }

    #[test]
    fn play_does_nothing_without_a_song_or_liked_songs() {
        let mut playback = after([]);
        playback.obstacle = Some(Obstacle::NeedsDownloader);
        playback.set_likes_nothing(true);
        assert!(playback.can_toggle_play(), "it begins the setup");
        playback.obstacle = None;
        assert!(!playback.can_toggle_play());
        playback.toggle_play();
        assert!(!playback.is_starting());
    }

    #[test]
    fn muting_keeps_the_volume_and_changing_it_unmutes() {
        let mut playback = playback();
        playback.toggle_mute();
        playback.apply(Event::Volume(0.));
        assert_eq!(playback.audible_volume(), 0.);
        playback.toggle_mute();
        assert_eq!(playback.audible_volume(), 0.6);

        playback.toggle_mute();
        playback.apply(Event::Volume(0.3));
        assert_eq!(playback.audible_volume(), 0.3);
        playback.toggle_mute();
        playback.set_volume(0.5);
        assert_eq!(playback.audible_volume(), 0.5);
    }
}
