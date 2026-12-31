//! Playing music, and hearing about what plays.

use std::{sync::Arc, time::Duration};

use librespot_connect::{
    LoadContextOptions, LoadRequest, LoadRequestOptions, Options, PlayingTrack, Spirc,
};
use librespot_core::{Session, SpotifyUri};
use librespot_metadata::audio::{AudioItem, item::CoverImage};
use librespot_playback::{
    config::Bitrate,
    mixer::Mixer,
    player::{Player as Engine, PlayerEvent, PlayerEventChannel},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::{
    Spot, UpNext,
    connection::fetch_image,
    direct::DirectPlayer,
    meter::Meter,
    output::{self, Line},
    up_next::Follower,
};

/// Enough for cover art to be sharp in the player bar on a high-density display.
const COVER_WIDTH: i32 = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    Off,
    All,
    One,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayOptions {
    pub shuffled: bool,
    pub repeat: Repeat,
    /// From 0 to 1.
    pub volume: f32,
}

/// How music sounds, apart from its volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    pub quality: SoundQuality,
    /// Plays quiet and loud songs equally loud.
    pub even_volume: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SoundQuality {
    Low,
    Normal,
    High,
}

impl From<SoundQuality> for Bitrate {
    fn from(quality: SoundQuality) -> Self {
        match quality {
            SoundQuality::Low => Bitrate::Bitrate96,
            SoundQuality::Normal => Bitrate::Bitrate160,
            SoundQuality::High => Bitrate::Bitrate320,
        }
    }
}

/// What to play.
#[derive(Clone, Debug)]
pub enum Source {
    LikedSongs,
    /// Everything in the playlist, album or artist with this URI.
    Collection(Arc<str>),
    /// These songs, beginning with the one at `first`.
    ///
    /// Collections cannot begin at any song: librespot only looks at their first page for it.
    Songs {
        uris: Arc<[String]>,
        first: usize,
    },
}

/// Goes on where the person left off.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resume {
    /// Where in the first song to begin, in seconds.
    pub position: f32,
    /// The songs that come after it if they are shuffled. Spotify cannot be told, and shuffles
    /// them anew.
    pub upcoming: Vec<String>,
}

/// Plays music until it is dropped.
///
/// Commands return at once. What comes of them arrives as [`Events`].
pub enum Player {
    /// With Premium.
    Connect(ConnectPlayer),
    /// Without, using audio from YouTube.
    Direct(DirectPlayer),
}

/// Calls the same method of whichever player it is.
macro_rules! either {
    ($player:expr, $inner:ident => $call:expr) => {
        match $player {
            Player::Connect($inner) => $call,
            Player::Direct($inner) => $call,
        }
    };
}

impl Player {
    /// Starts playing, taking over from any other device.
    pub fn play(&self, source: Source, options: PlayOptions, resume: Resume) {
        either!(self, player => player.play(source, options, resume))
    }

    /// Shows how loud the music is.
    pub fn meter(&self) -> &Meter {
        either!(self, player => &player.meter)
    }

    pub fn toggle_play(&self) {
        either!(self, player => player.toggle_play())
    }

    pub fn next(&self) {
        either!(self, player => player.next())
    }

    /// Goes back a track, or to the start of this one if it has been playing for a bit.
    pub fn previous(&self) {
        either!(self, player => player.previous())
    }

    pub fn seek(&self, seconds: f32) {
        either!(self, player => player.seek(seconds))
    }

    pub fn set_shuffled(&self, shuffled: bool) {
        either!(self, player => player.set_shuffled(shuffled))
    }

    pub fn set_repeat(&self, repeat: Repeat) {
        either!(self, player => player.set_repeat(repeat))
    }

    /// Replaces what the person put in the queue, which was `old`.
    pub fn set_queued(&self, old: &[String], new: Vec<String>) {
        match self {
            Self::Connect(player) => player.set_queued(old, &new),
            Self::Direct(player) => player.set_queued(new),
        }
    }

    /// Plays one of the songs to come right away.
    pub fn jump(&self, spot: Spot, up_next: &UpNext, options: PlayOptions) {
        match self {
            Self::Connect(player) => player.jump(spot, up_next, options),
            Self::Direct(player) => player.jump(spot),
        }
    }

    /// Changes the sound from the next track on. YouTube only has one.
    pub fn set_sound(&self, sound: Sound) {
        if let Self::Connect(player) = self {
            player.set_sound(sound);
        }
    }

    /// Says that a song is likely to be played soon. Spotify's own player starts quickly anyway.
    pub fn prepare(&self, uri: &str) {
        if let Self::Direct(player) = self {
            player.prepare(uri);
        }
    }

    /// Changes only what is heard. Cheap enough for every step of a drag.
    pub fn preview_volume(&self, volume: f32) {
        match self {
            Self::Connect(player) => player.preview_volume(volume),
            Self::Direct(player) => player.set_volume(volume),
        }
    }

    /// Changes the volume and tells the person's other devices.
    pub fn set_volume(&self, volume: f32) {
        either!(self, player => player.set_volume(volume))
    }
}

/// Controls this app's Spotify device. The device disappears when this is dropped.
///
/// Whatever the person does from another device arrives as [`Events`] too.
pub struct ConnectPlayer {
    device: Spirc,
    engine: Arc<Engine>,
    mixer: Arc<dyn Mixer>,
    pub(super) meter: Meter,
    line: Line,
    username: String,
}

impl ConnectPlayer {
    pub(super) fn new(
        device: Spirc,
        engine: Arc<Engine>,
        mixer: Arc<dyn Mixer>,
        meter: Meter,
        line: Line,
        username: String,
    ) -> Self {
        Self {
            device,
            engine,
            mixer,
            meter,
            line,
            username,
        }
    }

    /// Starts playing, taking over from any other device.
    pub fn play(&self, source: Source, options: PlayOptions, resume: Resume) {
        let mut request = LoadRequestOptions {
            start_playing: true,
            seek_to: milliseconds(resume.position),
            context_options: Some(LoadContextOptions::Options(Options {
                shuffle: options.shuffled,
                repeat: options.repeat != Repeat::Off,
                repeat_track: options.repeat == Repeat::One,
            })),
            ..Default::default()
        };
        let request = match source {
            Source::LikedSongs => LoadRequest::from_context_uri(
                format!("spotify:user:{}:collection", self.username),
                request,
            ),
            Source::Collection(uri) => LoadRequest::from_context_uri(uri.to_string(), request),
            Source::Songs { uris, first } => {
                request.playing_track = Some(PlayingTrack::Index(first as u32));
                LoadRequest::from_tracks(uris.to_vec(), request)
            }
        };
        self.send(self.device.activate());
        self.set_volume(options.volume);
        self.send(self.device.load(request));
    }

    pub fn toggle_play(&self) {
        // Between two songs, the player has nothing to pause.
        self.line.hush();
        self.send(self.device.play_pause());
    }

    pub fn next(&self) {
        self.line.hush();
        self.send(self.device.next());
    }

    /// Goes back a track, or to the start of this one if it has been playing for a bit.
    pub fn previous(&self) {
        self.line.hush();
        self.send(self.device.prev());
    }

    pub fn seek(&self, seconds: f32) {
        self.send(self.device.set_position_ms(milliseconds(seconds)));
    }

    /// Spotify can only add to the end or clear all of it.
    pub fn set_queued(&self, old: &[String], new: &[String]) {
        let added = new.strip_prefix(old).unwrap_or_else(|| {
            self.send(self.device.clear_queue());
            new
        });
        for uri in added {
            let sent = SpotifyUri::from_uri(uri).and_then(|uri| self.device.add_to_queue(uri));
            self.send(sent);
        }
    }

    pub fn jump(&self, spot: Spot, up_next: &UpNext, options: PlayOptions) {
        match spot {
            Spot::Queued(ix) => {
                self.set_queued(&up_next.queued, &up_next.queued[ix..]);
                self.next();
            }
            Spot::Upcoming(first) => {
                let uris = up_next.upcoming.clone().into();
                self.play(Source::Songs { uris, first }, options, Resume::default());
            }
        }
    }

    pub fn set_shuffled(&self, shuffled: bool) {
        self.send(self.device.shuffle(shuffled));
    }

    pub fn set_repeat(&self, repeat: Repeat) {
        self.send(self.device.repeat(repeat != Repeat::Off));
        self.send(self.device.repeat_track(repeat == Repeat::One));
    }

    /// Changes the sound from the next track on.
    pub fn set_sound(&self, sound: Sound) {
        self.engine.set_bitrate(sound.quality.into());
        self.engine.set_normalisation(sound.even_volume);
    }

    /// Changes only what is heard. Cheap enough for every step of a drag.
    pub fn preview_volume(&self, volume: f32) {
        self.mixer.set_volume(to_volume(volume));
    }

    /// Changes the volume and tells the person's other devices.
    pub fn set_volume(&self, volume: f32) {
        self.preview_volume(volume);
        self.send(self.device.set_volume(to_volume(volume)));
    }

    fn send(&self, sent: Result<(), librespot_core::Error>) {
        if let Err(error) = sent {
            log::warn!("The player is gone: {error}");
        }
    }
}

impl Drop for ConnectPlayer {
    fn drop(&mut self) {
        // It is already gone if the connection was lost.
        let _ = self.device.shutdown();
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub uri: String,
    pub title: String,
    pub artist: String,
    /// Length in seconds.
    pub duration: f32,
}

/// Something that happened to the player. Positions are in seconds.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Track(Track),
    /// The cover of the track with this URI, as an encoded image.
    Cover {
        uri: String,
        image: Vec<u8>,
    },
    /// The track is not ready yet, so time stands still.
    Loading {
        position: f32,
    },
    Playing {
        position: f32,
    },
    Paused {
        position: f32,
    },
    /// Playback jumped to another position.
    Moved {
        position: f32,
    },
    /// Nothing is playing here anymore: the music ended, or moved to another device.
    Stopped,
    Volume(f32),
    Shuffled(bool),
    Repeat(Repeat),
    /// What comes after the current track changed.
    UpNext(UpNext),
    /// Why the music stopped although there was more to play.
    Problem(&'static str),
}

pub type Events = mpsc::UnboundedReceiver<Event>;

/// Turns librespot's events into ours, with cover art added as it arrives.
pub(super) fn events(mut source: PlayerEventChannel, session: Session, line: Line) -> Events {
    let (sender, events) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut follower = Follower::default();
        let mut line_follower = output::Follower::new(line.clone());
        while let Some(event) = source.recv().await {
            line_follower.follow(&event);
            if let Some(up_next) = follower.follow(&event) {
                line.set_has_next(up_next.has_songs());
                let _ = sender.send(Event::UpNext(up_next));
            }
            if let PlayerEvent::TrackChanged { audio_item } = &event {
                send_cover(audio_item, &sender, &session);
            }
            let behind = match &event {
                PlayerEvent::PositionCorrection { .. } => line.waiting(),
                _ => line.behind(),
            };
            if let Some(event) = translate(event, behind)
                && sender.send(event).is_err()
            {
                break;
            }
        }
    });
    events
}

/// The cover of the song with this URI, small enough for the player bar.
pub(super) async fn cover(session: &Session, uri: &str) -> Option<Vec<u8>> {
    let uri = SpotifyUri::from_uri(uri).ok()?;
    let item = AudioItem::get_file(session, uri).await.ok()?;
    fetch_image(session, cover_url(&item.covers)?).await
}

/// Sends the item's cover once it is there.
pub(super) fn send_cover(
    item: &AudioItem,
    sender: &mpsc::UnboundedSender<Event>,
    session: &Session,
) {
    let Some(url) = cover_url(&item.covers) else {
        return;
    };
    let (sender, session) = (sender.clone(), session.clone());
    let (uri, url) = (item.uri.clone(), url.to_owned());
    tokio::spawn(async move {
        if let Some(image) = fetch_image(&session, &url).await {
            let _ = sender.send(Event::Cover { uri, image });
        }
    });
}

/// The player's position counts what a pause kept from being heard, so it is that far `behind`.
fn translate(event: PlayerEvent, behind: Duration) -> Option<Event> {
    let heard = |position| (seconds(position) - behind.as_secs_f32()).max(0.);
    Some(match event {
        PlayerEvent::TrackChanged { audio_item } => Event::Track(track(*audio_item)),
        PlayerEvent::Loading { position_ms, .. } => Event::Loading {
            position: seconds(position_ms),
        },
        PlayerEvent::Playing { position_ms, .. } => Event::Playing {
            position: heard(position_ms),
        },
        PlayerEvent::Paused { position_ms, .. } => Event::Paused {
            position: heard(position_ms),
        },
        PlayerEvent::Seeked { position_ms, .. } => Event::Moved {
            position: seconds(position_ms),
        },
        PlayerEvent::PositionCorrection { position_ms, .. } => Event::Moved {
            position: heard(position_ms),
        },
        PlayerEvent::Stopped { .. } | PlayerEvent::SessionDisconnected { .. } => Event::Stopped,
        PlayerEvent::VolumeChanged { volume } => {
            Event::Volume(f32::from(volume) / f32::from(u16::MAX))
        }
        PlayerEvent::ShuffleChanged { shuffle } => Event::Shuffled(shuffle),
        PlayerEvent::RepeatChanged { context, track } => Event::Repeat(match (context, track) {
            (_, true) => Repeat::One,
            (true, false) => Repeat::All,
            (false, false) => Repeat::Off,
        }),
        _ => return None,
    })
}

pub(super) fn track(item: AudioItem) -> Track {
    Track {
        artist: item.unique_fields.artists_display(),
        uri: item.uri,
        title: item.name,
        duration: seconds(item.duration_ms),
    }
}

/// The smallest cover that is large enough, or else the largest.
fn cover_url(covers: &[CoverImage]) -> Option<&str> {
    covers
        .iter()
        .filter(|cover| cover.width >= COVER_WIDTH)
        .min_by_key(|cover| cover.width)
        .or_else(|| covers.iter().max_by_key(|cover| cover.width))
        .map(|cover| cover.url.as_str())
}

pub(super) fn seconds(milliseconds: u32) -> f32 {
    milliseconds as f32 / 1000.
}

pub(super) fn milliseconds(seconds: f32) -> u32 {
    (seconds * 1000.) as u32
}

pub(super) fn to_volume(volume: f32) -> u16 {
    (volume.clamp(0., 1.) * f32::from(u16::MAX)).round() as u16
}

#[cfg(test)]
mod tests {
    use librespot_metadata::image::ImageSize;

    use super::*;

    #[test]
    fn covers_are_sharp_without_being_wasteful() {
        let cover = |width: i32| CoverImage {
            url: width.to_string(),
            size: ImageSize::DEFAULT,
            width,
            height: width,
        };
        assert_eq!(cover_url(&[cover(640), cover(64), cover(300)]), Some("300"));
        assert_eq!(cover_url(&[cover(32), cover(64)]), Some("64"));
        assert_eq!(cover_url(&[]), None);
    }

    #[test]
    fn repeating_one_track_wins_over_repeating_all() {
        let repeat = |context, track| {
            translate(
                PlayerEvent::RepeatChanged { context, track },
                Duration::ZERO,
            )
        };
        assert_eq!(repeat(true, true), Some(Event::Repeat(Repeat::One)));
        assert_eq!(repeat(true, false), Some(Event::Repeat(Repeat::All)));
        assert_eq!(repeat(false, false), Some(Event::Repeat(Repeat::Off)));
    }

    #[test]
    fn volume_covers_the_whole_range() {
        assert_eq!(to_volume(0.), 0);
        assert_eq!(to_volume(1.), u16::MAX);
        assert_eq!(to_volume(7.), u16::MAX);
    }
}
