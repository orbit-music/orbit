//! The media controls of Windows, and of Linux desktops.

use std::{fs, io, path::PathBuf, time::Duration};

use gpui_kit::{Image, ImageFormat, Window};
use souvlaki::{
    Error, MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition,
    PlatformConfig, SeekDirection,
};

use super::{Progress, Request, Requests, Song};
use crate::config;

/// How far to go when nobody says how far.
const STEP: Duration = Duration::from_secs(10);

pub struct Controls {
    /// Missing once something went wrong with them.
    controls: Option<MediaControls>,
    #[cfg(not(windows))]
    volume: Option<f32>,
}

impl Controls {
    pub fn new(requests: Requests, window: &Window) -> Result<Self, Error> {
        let mut controls = MediaControls::new(PlatformConfig {
            display_name: crate::NAME,
            dbus_name: "orbit_music",
            hwnd: handle(window),
        })?;
        controls.attach(move |event| {
            if let Some(request) = request(event) {
                let _ = requests.send(request);
            }
        })?;
        Ok(Self {
            controls: Some(controls),
            #[cfg(not(windows))]
            volume: None,
        })
    }

    pub fn show_song(&mut self, song: &Song) {
        let cover = song.cover.and_then(|cover| {
            save(cover)
                .inspect_err(|error| log::warn!("Could not save a cover: {error}"))
                .ok()
        });
        self.tell(|controls| {
            controls.set_metadata(MediaMetadata {
                title: Some(song.title),
                artist: Some(song.artist),
                album: None,
                cover_url: cover.as_deref(),
                duration: Some(seconds(song.duration)),
            })
        });
    }

    pub fn show_progress(&mut self, progress: Progress) {
        let position = Some(MediaPosition(seconds(progress.position)));
        let playback = if progress.playing {
            MediaPlayback::Playing { progress: position }
        } else {
            MediaPlayback::Paused { progress: position }
        };
        self.tell(|controls| controls.set_playback(playback));
    }

    #[cfg(not(windows))]
    pub fn show_volume(&mut self, volume: f32) {
        if self.volume.replace(volume) != Some(volume) {
            self.tell(|controls| controls.set_volume(volume.into()));
        }
    }

    /// Windows has its own volume for each app.
    #[cfg(windows)]
    pub fn show_volume(&mut self, _: f32) {}

    pub fn clear(&mut self) {
        self.tell(|controls| {
            controls.set_metadata(MediaMetadata::default())?;
            controls.set_playback(MediaPlayback::Stopped)
        });
    }

    /// Gives up at the first problem, because it would only come again.
    fn tell(&mut self, tell: impl FnOnce(&mut MediaControls) -> Result<(), Error>) {
        if let Some(controls) = &mut self.controls
            && let Err(error) = tell(controls)
        {
            log::warn!("Could not show what plays to the system: {error}");
            self.controls = None;
        }
    }
}

fn request(event: MediaControlEvent) -> Option<Request> {
    let by = |direction: SeekDirection, step: Duration| {
        Request::SeekBy(match direction {
            SeekDirection::Forward => step.as_secs_f32(),
            SeekDirection::Backward => -step.as_secs_f32(),
        })
    };
    Some(match event {
        MediaControlEvent::Toggle => Request::Toggle,
        MediaControlEvent::Play => Request::Play,
        MediaControlEvent::Pause | MediaControlEvent::Stop => Request::Pause,
        MediaControlEvent::Next => Request::Next,
        MediaControlEvent::Previous => Request::Previous,
        MediaControlEvent::Seek(direction) => by(direction, STEP),
        MediaControlEvent::SeekBy(direction, step) => by(direction, step),
        MediaControlEvent::SetPosition(MediaPosition(position)) => {
            Request::Seek(position.as_secs_f32())
        }
        MediaControlEvent::SetVolume(volume) => Request::Volume(volume as f32),
        MediaControlEvent::Raise => Request::Raise,
        MediaControlEvent::Quit => Request::Quit,
        _ => return None,
    })
}

fn seconds(seconds: f32) -> Duration {
    Duration::try_from_secs_f32(seconds).unwrap_or_default()
}

/// Puts the cover where the system can read it, in place of the one before, and returns its address.
fn save(cover: &Image) -> io::Result<String> {
    let folder = config::cache_folder()?.join("now-playing");
    let extension = match cover.format {
        ImageFormat::Png => "png",
        ImageFormat::Webp => "webp",
        _ => "jpg",
    };
    // Desktops remember pictures by their address, so every cover needs its own.
    let path = folder.join(format!("{:016x}.{extension}", cover.id));
    if !path.exists() {
        let _ = fs::remove_dir_all(&folder);
        config::write(&path, &cover.bytes)?;
    }
    address(path)
}

/// Not a real address: this is how the library wants it.
#[cfg(windows)]
fn address(path: PathBuf) -> io::Result<String> {
    Ok(format!("file://{}", path.display()))
}

#[cfg(not(windows))]
fn address(path: PathBuf) -> io::Result<String> {
    let address = reqwest::Url::from_file_path(path).map_err(|()| io::ErrorKind::InvalidInput)?;
    Ok(address.into())
}

/// Windows ties the controls to a window.
#[cfg(windows)]
fn handle(window: &Window) -> Option<*mut std::ffi::c_void> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut _),
        _ => None,
    }
}

#[cfg(not(windows))]
fn handle(_: &Window) -> Option<*mut std::ffi::c_void> {
    None
}
