use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{Context, Image, SharedString, Task};
use serde::{Deserialize, Serialize};

use super::clock::Clock;
use crate::{
    spotify::{
        self, Event, Events, Meter, Obstacle, PlayOptions, Player, Repeat, Sound, Source, Spot,
        UpNext,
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

/// What is playing and how.
///
/// Spotify's player decides what happens; this mirrors its [`Event`]s for the interface and
/// passes the person's wishes on.
pub struct Playback {
    /// Present while someone is signed in.
    player: Option<Player>,
    /// Someone is about to be signed in.
    connecting: bool,
    /// Why there is no player although someone is signed in.
    obstacle: Option<Obstacle>,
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
            connecting: false,
            obstacle: None,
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
        cx.notify();
    }

    /// Stops the music, which cannot play again until this is out of the way.
    pub fn obstruct(&mut self, obstacle: Obstacle, cx: &mut Context<Self>) {
        self.disconnect(cx);
        self.obstacle = Some(obstacle);
    }

    /// Stops the music and gives the player up.
    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.player = None;
        self.obstacle = None;
        self.listener = Task::ready(());
        self.up_next = UpNext::default();
        self.handle(Event::Stopped, cx);
        self.update_ticker(cx);
        cx.notify();
    }

    /// Says whether a player may be on its way.
    pub fn set_connecting(&mut self, connecting: bool, cx: &mut Context<Self>) {
        if self.connecting != connecting {
            self.connecting = connecting;
            cx.notify();
        }
    }

    pub fn is_connecting(&self) -> bool {
        self.connecting
    }

    pub fn is_connected(&self) -> bool {
        self.player.is_some()
    }

    pub fn obstacle(&self) -> Option<Obstacle> {
        self.obstacle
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

    /// The current track's length in seconds.
    pub fn duration(&self) -> f32 {
        self.track.as_ref().map_or(0., |track| track.duration)
    }

    pub fn is_playing(&self) -> bool {
        self.playing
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
        let Some(player) = &self.player else { return };
        if self.track.is_some() {
            player.toggle_play();
        } else if !self.starting || is_due(self.last_start, START_PATIENCE) {
            self.start(Source::LikedSongs);
        }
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

    /// Takes a song out of the queue.
    pub fn unqueue(&mut self, ix: usize) {
        let mut queued = self.up_next.queued.clone();
        if ix < queued.len() {
            queued.remove(ix);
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

    pub fn clear_queue(&mut self) {
        self.set_queued(Vec::new());
    }

    /// It shows at once. The player confirms it when it has done the same.
    fn set_queued(&mut self, queued: Vec<String>) {
        self.command(|player| player.set_queued(&self.up_next.queued, queued.clone()));
        self.up_next.queued = queued;
    }

    /// Plays one of the songs to come right away.
    pub fn jump(&mut self, spot: Spot) {
        let known = match spot {
            Spot::Queued(ix) => ix < self.up_next.queued.len(),
            Spot::Upcoming(ix) => ix < self.up_next.upcoming.len(),
        };
        if known {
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

    fn start(&mut self, source: Source) {
        let Some(player) = &self.player else { return };
        player.play(source, self.options());
        self.starting = true;
        self.problem = None;
        self.last_start = Some(Instant::now());
    }

    pub fn next(&mut self) {
        self.skip(|_, player| player.next());
    }

    pub fn previous(&mut self) {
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
            self.command(|player| player.seek(position));
        }
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffled = !self.shuffled;
        if self.track.is_some() {
            self.command(|player| player.set_shuffled(self.shuffled));
        }
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        if self.track.is_some() {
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
        playback.clear_queue();
        assert_eq!(queued(&playback), "");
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
