//! Playback state and the bar that controls it.

mod clock;
mod left_off;
mod link_page;
mod now_playing;
mod output_button;
mod playback;
mod player_bar;
mod queue_panel;
mod seek_bar;
mod setup;
mod spectrum;

pub use left_off::Keeper;
pub use now_playing::NowPlaying;
pub use playback::{Habits, Playback};
pub use player_bar::{HEIGHT as PLAYER_BAR_HEIGHT, PlayerBar};
pub use queue_panel::{QueuePanel, WIDTH as QUEUE_WIDTH};
pub use seek_bar::HEIGHT as SEEK_BAR_HEIGHT;
pub use setup::{SetupLine, SetupPanel, open as open_setup};

use gpui_kit::{Context, Entity};

gpui_kit::actions!(
    player,
    [
        TogglePlay,
        NextTrack,
        PreviousTrack,
        ToggleMute,
        ToggleQueue
    ]
);

/// Renders the view again when another song plays, or when playing becomes possible or impossible.
/// Playback itself changes several times a second.
pub fn observe_song<T: 'static>(playback: &Entity<Playback>, cx: &mut Context<T>) {
    let state = |playback: &Playback| {
        let track = playback.track().map(|track| track.uri().clone());
        (track, playback.can_play())
    };
    let mut shown = state(playback.read(cx));
    cx.observe(playback, move |_, playback, cx| {
        let now = state(playback.read(cx));
        if shown != now {
            shown = now;
            cx.notify();
        }
    })
    .detach();
}
