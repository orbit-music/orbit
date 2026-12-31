//! Control Center, the keyboard's media keys and headphones on macOS.

use std::{convert::Infallible, ptr::NonNull};

use block2::RcBlock;
use gpui_kit::{Image, Window};
use objc2::{AnyThread, rc::Retained, runtime::AnyObject};
use objc2_app_kit::NSImage;
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSData, NSMutableDictionary, NSNumber, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyArtist,
    MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration, MPMediaItemPropertyTitle,
    MPNowPlayingInfoCenter, MPNowPlayingInfoPropertyElapsedPlaybackTime,
    MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState, MPRemoteCommand,
    MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
};

use super::{Progress, Request, Requests, Song};

type Info = NSMutableDictionary<NSString, AnyObject>;

pub struct Controls {
    center: Retained<MPNowPlayingInfoCenter>,
    info: Retained<Info>,
    /// The commands that are listened to, and what each needs to stop that.
    commands: Vec<(Retained<MPRemoteCommand>, Retained<AnyObject>)>,
}

impl Controls {
    pub fn new(requests: Requests, _: &Window) -> Result<Self, Infallible> {
        // SAFETY: these only hand out the objects that all of the app shares.
        let (center, remote) = unsafe {
            (
                MPNowPlayingInfoCenter::defaultCenter(),
                MPRemoteCommandCenter::sharedCommandCenter(),
            )
        };
        // SAFETY: as above.
        let simple = unsafe {
            [
                (remote.togglePlayPauseCommand(), Request::Toggle),
                (remote.playCommand(), Request::Play),
                (remote.pauseCommand(), Request::Pause),
                (remote.nextTrackCommand(), Request::Next),
                (remote.previousTrackCommand(), Request::Previous),
            ]
        };
        let mut commands: Vec<_> = simple
            .into_iter()
            .map(|(command, request)| listen(command, requests.clone(), move |_| Some(request)))
            .collect();
        // SAFETY: as above.
        let position = unsafe { remote.changePlaybackPositionCommand() };
        commands.push(listen(position.into_super(), requests, |event| {
            let event = event.downcast_ref::<MPChangePlaybackPositionCommandEvent>()?;
            // SAFETY: it only reads a number.
            Some(Request::Seek(unsafe { event.positionTime() } as f32))
        }));
        Ok(Self {
            center,
            info: Info::new(),
            commands,
        })
    }

    /// Takes effect with the progress, which has to follow.
    pub fn show_song(&mut self, song: &Song) {
        self.info = Info::new();
        // SAFETY: the names are constants of the system.
        unsafe {
            self.set(MPMediaItemPropertyTitle, &NSString::from_str(song.title));
            self.set(MPMediaItemPropertyArtist, &NSString::from_str(song.artist));
            self.set(MPMediaItemPropertyPlaybackDuration, &number(song.duration));
            if let Some(artwork) = song.cover.and_then(artwork) {
                self.set(MPMediaItemPropertyArtwork, &artwork);
            }
        }
    }

    pub fn show_progress(&mut self, progress: Progress) {
        let rate = if progress.moving { 1. } else { 0. };
        let state = if progress.playing {
            MPNowPlayingPlaybackState::Playing
        } else {
            MPNowPlayingPlaybackState::Paused
        };
        // SAFETY: the names are constants of the system, and each value has the type it asks for.
        unsafe {
            self.set(
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                &number(progress.position),
            );
            self.set(MPNowPlayingInfoPropertyPlaybackRate, &number(rate));
            self.center.setNowPlayingInfo(Some(&self.info));
            self.center.setPlaybackState(state);
        }
    }

    pub fn clear(&mut self) {
        self.info = Info::new();
        // SAFETY: nothing is a value that both take.
        unsafe {
            self.center.setNowPlayingInfo(None);
            self.center
                .setPlaybackState(MPNowPlayingPlaybackState::Stopped);
        }
    }

    fn set(&self, name: &NSString, value: &AnyObject) {
        self.info.insert(name, value);
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.clear();
        for (command, target) in &self.commands {
            // SAFETY: the target is what the command gave out for this.
            unsafe { command.removeTarget(Some(target)) };
        }
    }
}

/// Sends a request whenever the system has this command for the app.
fn listen(
    command: Retained<MPRemoteCommand>,
    requests: Requests,
    request: impl Fn(&MPRemoteCommandEvent) -> Option<Request> + 'static,
) -> (Retained<MPRemoteCommand>, Retained<AnyObject>) {
    let handler = RcBlock::new(move |event: NonNull<MPRemoteCommandEvent>| {
        // SAFETY: the system keeps the event for as long as this runs.
        let request = request(unsafe { event.as_ref() });
        match request.map(|request| requests.send(request)) {
            Some(Ok(())) => MPRemoteCommandHandlerStatus::Success,
            _ => MPRemoteCommandHandlerStatus::CommandFailed,
        }
    });
    // SAFETY: the handler has the type that the command asks for.
    let target = unsafe {
        command.setEnabled(true);
        command.addTargetWithHandler(&handler)
    };
    (command, target)
}

fn number(value: f32) -> Retained<NSNumber> {
    NSNumber::new_f64(value.into())
}

fn artwork(cover: &Image) -> Option<Retained<MPMediaItemArtwork>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&cover.bytes))?;
    let size = image.size();
    let picture = RcBlock::new(move |_: CGSize| NonNull::from(&*image));
    // SAFETY: the block keeps the image, which nobody changes, for as long as the artwork exists.
    Some(unsafe {
        MPMediaItemArtwork::initWithBoundsSize_requestHandler(
            MPMediaItemArtwork::alloc(),
            size,
            &picture,
        )
    })
}
