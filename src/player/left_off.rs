//! Remembering what played when the app was closed.

use std::{io, time::Duration};

use gpui_kit::{Context, Entity, SharedString, Task, prelude::*};
use serde::{Deserialize, Serialize};

use super::Playback;
use crate::{
    config, settings,
    spotify::{Track, UpNext},
};

const FILE: &str = "left-off.json";
/// How long to wait for more changes before saving.
const SETTLE: Duration = Duration::from_millis(500);
/// How far the music moves on before that is worth saving, in seconds.
const STEP: f32 = 10.;

/// Where someone is in the music.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LeftOff {
    pub username: String,
    pub track: Track,
    /// In seconds.
    pub position: f32,
    /// What the track is from, with that one in it.
    pub songs: Vec<String>,
    pub queued: Vec<String>,
    /// The songs after those, of which there may be more.
    pub upcoming: Vec<String>,
}

impl LeftOff {
    /// Where this person left off, if anyone knows.
    pub fn load(username: &str) -> Option<Self> {
        let bytes = config::path(FILE).and_then(|path| config::read(&path));
        let bytes = bytes.ok()??;
        let left: Self = serde_json::from_slice(&bytes).ok()?;
        (left.username == username).then_some(left)
    }

    fn save(&self) -> io::Result<()> {
        config::write(&config::path(FILE)?, &serde_json::to_vec(self)?)
    }

    pub fn forget() {
        if let Err(error) = config::path(FILE).and_then(|path| config::remove(&path)) {
            log::warn!("Could not forget what played last: {error}");
        }
    }
}

/// Keeps saving where the person is in the music.
pub struct Keeper {
    playback: Entity<Playback>,
    kept: Option<Moment>,
    saving: Task<()>,
}

/// What makes saving again worthwhile.
#[derive(PartialEq)]
struct Moment {
    track: Option<SharedString>,
    playing: bool,
    step: u32,
    up_next: UpNext,
}

impl Keeper {
    pub fn new(playback: Entity<Playback>, cx: &mut Context<Self>) -> Self {
        cx.observe(&playback, |this, _, cx| this.follow(cx))
            .detach();
        settings::observe_in_view(cx, |this, cx| {
            if settings::get(cx).pick_up_where_left_off {
                this.follow(cx);
            } else if this.kept.take().is_some() {
                this.saving = Task::ready(());
                LeftOff::forget();
            }
        });
        cx.on_app_quit(|this, cx| {
            let playback = this.playback.read(cx);
            if playback.is_connected() && settings::get(cx).pick_up_where_left_off {
                keep(playback.left_off());
            }
            std::future::ready(())
        })
        .detach();
        Self {
            playback,
            kept: None,
            saving: Task::ready(()),
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let playback = self.playback.read(cx);
        // Nothing plays without a connection, which does not mean that the person is done.
        if !playback.is_connected() || !settings::get(cx).pick_up_where_left_off {
            return;
        }
        let track = playback.track().map(|track| track.uri());
        let step = (playback.position() / STEP) as u32;
        let is_kept = self.kept.as_ref().is_some_and(|kept| {
            kept.track.as_ref() == track
                && (kept.playing, kept.step) == (playback.is_playing(), step)
                && kept.up_next == *playback.up_next()
        });
        if is_kept {
            return;
        }
        self.kept = Some(Moment {
            track: track.cloned(),
            playing: playback.is_playing(),
            step,
            up_next: playback.up_next().clone(),
        });
        self.saving = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let left = this.read_with(cx, |this, cx| {
                let playback = this.playback.read(cx);
                playback.is_connected().then(|| playback.left_off())
            });
            if let Ok(Some(left)) = left {
                cx.background_spawn(async move { keep(left) }).await;
            }
        });
    }
}

fn keep(left: Option<LeftOff>) {
    let Some(left) = left else {
        return LeftOff::forget();
    };
    if let Err(error) = left.save() {
        log::warn!("Could not remember what plays: {error}");
    }
}
