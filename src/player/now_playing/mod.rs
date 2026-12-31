//! Shows the song where the system shows what plays, and listens to the keyboard's media keys.

#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod system;
#[cfg(not(target_os = "macos"))]
#[path = "other.rs"]
mod system;

use std::time::Instant;

use gpui_kit::{Context, Entity, Image, SharedString, Task, Window};
use tokio::sync::mpsc;

use self::system::Controls;
use super::Playback;

/// The system counts along by itself. It only hears about the position again when it is this many
/// seconds off, such as after a jump.
const TOLERANCE: f32 = 1.;

/// What the person asked for outside of the app's window.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Request {
    Toggle,
    Play,
    Pause,
    Next,
    Previous,
    /// Goes to this position in seconds.
    Seek(f32),
    /// Goes this many seconds ahead, or back.
    #[cfg(not(target_os = "macos"))]
    SeekBy(f32),
    #[cfg(not(target_os = "macos"))]
    Volume(f32),
    /// Shows the app's window.
    #[cfg(not(target_os = "macos"))]
    Raise,
    #[cfg(not(target_os = "macos"))]
    Quit,
}

type Requests = mpsc::UnboundedSender<Request>;

/// What the system shows about a song.
struct Song<'a> {
    title: &'a str,
    artist: &'a str,
    /// Length in seconds.
    duration: f32,
    cover: Option<&'a Image>,
}

/// How a song plays.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Progress {
    playing: bool,
    /// It plays and does not have to load first.
    moving: bool,
    /// In seconds.
    position: f32,
}

/// What the system was told last.
#[derive(Clone, Debug)]
struct Told {
    uri: SharedString,
    cover: Option<u64>,
    progress: Progress,
    at: Instant,
}

impl Told {
    fn is_same_song(&self, now: &Self) -> bool {
        (&self.uri, self.cover) == (&now.uri, now.cover)
    }

    /// Whether the system still shows the right thing.
    fn is_right(&self, now: &Self) -> bool {
        let passed = now.at.duration_since(self.at).as_secs_f32();
        let expected = self.progress.position + if self.progress.moving { passed } else { 0. };
        let state = |told: &Self| (told.progress.playing, told.progress.moving);
        self.is_same_song(now)
            && state(self) == state(now)
            && (expected - now.progress.position).abs() < TOLERANCE
    }
}

pub struct NowPlaying {
    playback: Entity<Playback>,
    /// Missing if the system has no such thing.
    controls: Option<Controls>,
    told: Option<Told>,
    _requests: Task<()>,
}

impl NowPlaying {
    pub fn new(playback: Entity<Playback>, window: &Window, cx: &mut Context<Self>) -> Self {
        let (sender, mut requests) = mpsc::unbounded_channel();
        let controls = Controls::new(sender, window)
            .inspect_err(|error| log::warn!("Could not listen to the media keys: {error}"))
            .ok();
        #[cfg(not(target_os = "macos"))]
        let window = window.window_handle();
        let listening = cx.spawn(async move |this, cx| {
            while let Some(request) = requests.recv().await {
                #[cfg(not(target_os = "macos"))]
                if request == Request::Raise {
                    let _ = window.update(cx, |_, window, _| window.activate_window());
                }
                if this
                    .update(cx, |this, cx| this.answer(request, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        cx.observe(&playback, |this, _, cx| this.follow(cx))
            .detach();
        let mut this = Self {
            playback,
            controls,
            told: None,
            _requests: listening,
        };
        this.follow(cx);
        this
    }

    fn answer(&mut self, request: Request, cx: &mut Context<Self>) {
        #[cfg(not(target_os = "macos"))]
        if request == Request::Quit {
            return cx.quit();
        }
        self.playback.update(cx, |playback, cx| {
            match request {
                Request::Toggle => playback.toggle_play(),
                Request::Play => playback.resume(),
                Request::Pause => {
                    playback.pause();
                }
                Request::Next => playback.next(),
                Request::Previous => playback.previous(),
                Request::Seek(position) => {
                    playback.seek(position.clamp(0., playback.duration()));
                }
                #[cfg(not(target_os = "macos"))]
                Request::SeekBy(seconds) => {
                    let position = playback.progress() + seconds;
                    playback.seek(position.clamp(0., playback.duration()));
                }
                #[cfg(not(target_os = "macos"))]
                Request::Volume(volume) => playback.set_volume(volume),
                #[cfg(not(target_os = "macos"))]
                Request::Raise | Request::Quit => {}
            }
            cx.notify();
        });
    }

    /// Tells the system what changed. Playback changes several times a second, mostly in ways that
    /// the system knows about.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(controls) = &mut self.controls else {
            return;
        };
        let playback = self.playback.read(cx);
        #[cfg(not(target_os = "macos"))]
        controls.show_volume(playback.audible_volume());
        let Some(track) = playback.track() else {
            if self.told.take().is_some() {
                controls.clear();
            }
            return;
        };
        let now = Told {
            uri: track.uri().clone(),
            cover: track.cover.as_ref().map(|cover| cover.id),
            progress: Progress {
                playing: playback.is_playing(),
                moving: playback.is_moving(),
                position: playback.progress(),
            },
            at: Instant::now(),
        };
        if self.told.as_ref().is_some_and(|told| told.is_right(&now)) {
            return;
        }
        if !self
            .told
            .as_ref()
            .is_some_and(|told| told.is_same_song(&now))
        {
            controls.show_song(&Song {
                title: &track.title,
                artist: &track.artist,
                duration: track.duration,
                cover: track.cover.as_deref(),
            });
        }
        controls.show_progress(now.progress);
        self.told = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_system_only_hears_what_it_does_not_know() {
        let start = Instant::now();
        let told = |playing: bool, position: f32, after: u64| Told {
            uri: "song".into(),
            cover: None,
            progress: Progress {
                playing,
                moving: playing,
                position,
            },
            at: start + Duration::from_secs(after),
        };
        let playing = told(true, 10., 0);
        assert!(playing.is_right(&told(true, 40., 30)));
        // It jumped ahead, started over, or was paused.
        assert!(!playing.is_right(&told(true, 60., 30)));
        assert!(!playing.is_right(&told(true, 0., 30)));
        assert!(!playing.is_right(&told(false, 40., 30)));
        let paused = told(false, 10., 0);
        assert!(paused.is_right(&told(false, 10., 30)));

        let mut other = told(true, 40., 30);
        other.cover = Some(1);
        assert!(!playing.is_right(&other) && !playing.is_same_song(&other));
        other = told(true, 40., 30);
        other.uri = "other".into();
        assert!(!playing.is_right(&other));
    }
}
