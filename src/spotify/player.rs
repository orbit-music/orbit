//! Playing music, and hearing about what plays.

use std::sync::Arc;

use librespot_connect::{
    LoadContextOptions, LoadRequest, LoadRequestOptions, Options, PlayingTrack, Spirc,
};
use librespot_core::Session;
use librespot_metadata::audio::{AudioItem, item::CoverImage};
use librespot_playback::{
    config::Bitrate,
    mixer::Mixer,
    player::{Player as Engine, PlayerEvent, PlayerEventChannel},
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::connection::fetch_image;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// Controls this app's Spotify device. The device disappears when this is dropped.
///
/// Commands return at once. What comes of them arrives as [`Events`], and so does whatever the
/// person does from another device.
pub struct Player {
    device: Spirc,
    engine: Arc<Engine>,
    mixer: Arc<dyn Mixer>,
    username: String,
}

impl Player {
    pub(super) fn new(
        device: Spirc,
        engine: Arc<Engine>,
        mixer: Arc<dyn Mixer>,
        username: String,
    ) -> Self {
        Self {
            device,
            engine,
            mixer,
            username,
        }
    }

    /// Starts playing, taking over from any other device.
    pub fn play(&self, source: Source, options: PlayOptions) {
        let mut request = LoadRequestOptions {
            start_playing: true,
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
        self.send(self.device.play_pause());
    }

    pub fn next(&self) {
        self.send(self.device.next());
    }

    /// Goes back a track, or to the start of this one if it has been playing for a bit.
    pub fn previous(&self) {
        self.send(self.device.prev());
    }

    pub fn seek(&self, seconds: f32) {
        self.send(self.device.set_position_ms((seconds * 1000.) as u32));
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

impl Drop for Player {
    fn drop(&mut self) {
        // It is already gone if the connection was lost.
        let _ = self.device.shutdown();
    }
}

#[derive(Clone, Debug, PartialEq)]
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
}

pub type Events = mpsc::UnboundedReceiver<Event>;

/// Turns librespot's events into ours, with cover art added as it arrives.
pub(super) fn events(mut source: PlayerEventChannel, session: Session) -> Events {
    let (sender, events) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(event) = source.recv().await {
            if let PlayerEvent::TrackChanged { audio_item } = &event
                && let Some(url) = cover_url(&audio_item.covers)
            {
                let (sender, session) = (sender.clone(), session.clone());
                let (uri, url) = (audio_item.uri.clone(), url.to_owned());
                tokio::spawn(async move {
                    if let Some(image) = fetch_image(&session, &url).await {
                        let _ = sender.send(Event::Cover { uri, image });
                    }
                });
            }
            if let Some(event) = translate(event)
                && sender.send(event).is_err()
            {
                break;
            }
        }
    });
    events
}

fn translate(event: PlayerEvent) -> Option<Event> {
    Some(match event {
        PlayerEvent::TrackChanged { audio_item } => Event::Track(track(*audio_item)),
        PlayerEvent::Loading { position_ms, .. } => Event::Loading {
            position: seconds(position_ms),
        },
        PlayerEvent::Playing { position_ms, .. } => Event::Playing {
            position: seconds(position_ms),
        },
        PlayerEvent::Paused { position_ms, .. } => Event::Paused {
            position: seconds(position_ms),
        },
        PlayerEvent::Seeked { position_ms, .. }
        | PlayerEvent::PositionCorrection { position_ms, .. } => Event::Moved {
            position: seconds(position_ms),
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

fn track(item: AudioItem) -> Track {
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

fn seconds(milliseconds: u32) -> f32 {
    milliseconds as f32 / 1000.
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
        let repeat = |context, track| translate(PlayerEvent::RepeatChanged { context, track });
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
