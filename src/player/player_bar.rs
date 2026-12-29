use gpui_kit::{
    App, Context, Div, Entity, FontWeight, ObjectFit, Pixels, SharedString, Window,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        slider::{Slider, SliderEvent, SliderState},
        v_flex,
    },
    div, img,
    prelude::*,
    px,
};

use super::{
    NextTrack, Playback, PreviousTrack, ToggleMute, TogglePlay, playback::Track, seek_bar::SeekBar,
};
use crate::{
    spotify::Repeat,
    ui::{Glyph, icon_button, icon_toggle, timestamp},
};

const COVER_SIZE: Pixels = px(48.);

/// The bar along the bottom of the window.
pub struct PlayerBar {
    playback: Entity<Playback>,
    seek: Entity<SliderState>,
    seek_bar: Entity<SeekBar>,
    volume: Entity<SliderState>,
}

impl PlayerBar {
    pub fn new(playback: Entity<Playback>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let seek = cx.new(|_| SliderState::new().step(1.));
        let volume = cx.new(|_| SliderState::new().max(1.).step(0.01));

        cx.subscribe(&seek, |this, _, event, cx| {
            this.update_playback(cx, |playback| match event {
                SliderEvent::Change(value) => playback.scrub(value.end()),
                SliderEvent::Release(value) => playback.seek(value.end()),
            });
        })
        .detach();
        cx.subscribe(&volume, |this, _, event, cx| {
            this.update_playback(cx, |playback| match event {
                SliderEvent::Change(value) => playback.preview_volume(value.end()),
                SliderEvent::Release(value) => playback.set_volume(value.end()),
            });
        })
        .detach();
        cx.observe_in(&playback, window, |this, _, window, cx| {
            this.sync_sliders(window, cx);
            cx.notify();
        })
        .detach();

        let mut this = Self {
            seek_bar: cx.new(|cx| SeekBar::new(seek.clone(), cx)),
            playback,
            seek,
            volume,
        };
        this.sync_sliders(window, cx);
        this
    }

    /// Moves the sliders to match the playback state, which owns the values.
    fn sync_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let playback = self.playback.read(cx);
        // A slider needs some length, also when nothing is playing.
        let (duration, position) = (playback.duration().max(1.), playback.position());
        let volume = playback.audible_volume();
        self.seek.update(cx, |slider, cx| {
            if slider.max_value() != duration {
                slider.set_max(duration, window, cx);
            }
            if slider.value().end() != position {
                slider.set_value(position, window, cx);
            }
        });
        self.volume.update(cx, |slider, cx| {
            if slider.value().end() != volume {
                slider.set_value(volume, window, cx);
            }
        });
    }

    fn update_playback(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Playback)) {
        self.playback.update(cx, |playback, cx| {
            change(playback);
            cx.notify();
        });
    }

    fn render_now_playing(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let (title, detail): (SharedString, SharedString) = match playback.track() {
            Some(track) => (track.title.clone(), track.artist.clone()),
            None if playback.is_starting() => ("Starting…".into(), "Getting your music".into()),
            None if playback.is_connected() => (
                "Nothing playing".into(),
                "Press play for your liked songs".into(),
            ),
            None if playback.needs_premium() => (
                "Nothing playing".into(),
                "Playing music needs Spotify Premium".into(),
            ),
            None if playback.is_connecting() => {
                ("Nothing playing".into(), "Connecting to Spotify…".into())
            }
            None => (
                "Nothing playing".into(),
                "Sign in with Spotify to play music".into(),
            ),
        };
        h_flex()
            .flex_1()
            .min_w_0()
            .gap_3()
            .child(cover(playback.track(), cx))
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(detail),
                    ),
            )
            // Liking needs a part of Spotify that librespot does not cover yet.
            .child(icon_button("like", Glyph::Heart, "Like (not available yet)", cx).disabled(true))
    }

    fn render_transport(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let (play_glyph, play_label) = if playback.is_playing() {
            (Glyph::Pause, "Pause")
        } else {
            (Glyph::Play, "Play")
        };
        let (connected, has_track) = (playback.is_connected(), playback.track().is_some());
        let repeat = playback.repeat();
        let (repeat_glyph, repeat_label) = match repeat {
            Repeat::Off => (Glyph::Repeat, "Repeat: off"),
            Repeat::All => (Glyph::Repeat, "Repeat: all"),
            Repeat::One => (Glyph::RepeatOne, "Repeat: one"),
        };
        h_flex()
            .flex_none()
            .gap_2()
            .child(
                icon_toggle(
                    "shuffle",
                    Glyph::Shuffle,
                    "Shuffle",
                    playback.is_shuffled(),
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.update_playback(cx, Playback::toggle_shuffle);
                })),
            )
            .child(
                icon_button("previous", Glyph::SkipBack, "Previous", cx)
                    .disabled(!has_track)
                    .tooltip_with_action("Previous", &PreviousTrack, None)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_playback(cx, Playback::previous);
                    })),
            )
            .child(
                Button::new("play")
                    .primary()
                    // The size sets the icon's; the button itself is a larger circle.
                    .with_size(px(23.))
                    .size(px(40.))
                    .rounded(px(20.))
                    .mx_1()
                    .icon(Icon::new(play_glyph))
                    .disabled(!connected)
                    .accessibility_label(play_label)
                    .tooltip_with_action(play_label, &TogglePlay, None)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_playback(cx, Playback::toggle_play);
                    })),
            )
            .child(
                icon_button("next", Glyph::SkipForward, "Next", cx)
                    .disabled(!has_track)
                    .tooltip_with_action("Next", &NextTrack, None)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_playback(cx, Playback::next);
                    })),
            )
            .child(
                icon_toggle(
                    "repeat",
                    repeat_glyph,
                    repeat_label,
                    repeat != Repeat::Off,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.update_playback(cx, Playback::cycle_repeat);
                })),
            )
    }

    fn render_extras(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let volume = playback.audible_volume();
        let volume_glyph = if volume == 0. {
            Glyph::VolumeMuted
        } else if volume < 0.5 {
            Glyph::VolumeLow
        } else {
            Glyph::VolumeHigh
        };
        let mute_label = if playback.is_muted() {
            "Unmute"
        } else {
            "Mute"
        };
        let time = format!(
            "{} / {}",
            timestamp(playback.position()),
            timestamp(playback.duration())
        );
        // Never narrower than its contents, which would run into the transport buttons.
        h_flex()
            .flex_1()
            .justify_end()
            .gap_1()
            .child(
                div()
                    .flex_none()
                    .mr_2()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(time),
            )
            // Neither has a panel to open yet, so they say so instead of doing nothing.
            .child(
                icon_button("lyrics", Glyph::MicVocal, "Lyrics (not available yet)", cx)
                    .disabled(true),
            )
            .child(
                icon_button("queue", Glyph::ListMusic, "Queue (not available yet)", cx)
                    .disabled(true),
            )
            .child(
                icon_button("mute", volume_glyph, mute_label, cx)
                    .tooltip_with_action(mute_label, &ToggleMute, None)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_playback(cx, Playback::toggle_mute);
                    })),
            )
            .child(
                plays_on_space(div(), cx)
                    // Gives way first in a small window.
                    .flex_1()
                    .min_w(px(52.))
                    .max_w(px(92.))
                    .child(Slider::new(&self.volume).accessibility_label("Volume")),
            )
            .child(
                icon_button("fullscreen", Glyph::Maximize, "Full screen", cx)
                    .ml_2()
                    .on_click(|_, window, _| window.toggle_fullscreen()),
            )
    }
}

impl Render for PlayerBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .flex_none()
            .w_full()
            .bg(cx.theme().status_bar)
            .text_sm()
            .child(plays_on_space(div(), cx).child(self.seek_bar.clone()))
            .child(
                h_flex()
                    .gap_6()
                    .px_4()
                    .pb_4()
                    .child(self.render_now_playing(cx))
                    .child(self.render_transport(cx))
                    .child(self.render_extras(cx)),
            )
    }
}

/// The track's cover art, or a note where it would be.
fn cover(track: Option<&Track>, cx: &App) -> Div {
    let frame = h_flex()
        .flex_none()
        .justify_center()
        .size(COVER_SIZE)
        .rounded(COVER_SIZE * 0.2)
        .overflow_hidden()
        .bg(cx.theme().secondary);
    match track.and_then(|track| track.cover.clone()) {
        Some(cover) => frame.child(
            img(cover)
                .size_full()
                .rounded(COVER_SIZE * 0.2)
                .object_fit(ObjectFit::Cover),
        ),
        None => frame.child(
            Icon::new(Glyph::AudioLines)
                .size(px(18.))
                .text_color(cx.theme().muted_foreground),
        ),
    }
}

/// Keeps Space on play/pause while a slider inside has focus, which it takes when dragged.
///
/// Elsewhere the workspace leaves Space to the focused control, but a slider has no use for it.
fn plays_on_space(container: Div, cx: &Context<PlayerBar>) -> Div {
    container.on_action(cx.listener(|this, _: &TogglePlay, _, cx| {
        this.update_playback(cx, Playback::toggle_play);
    }))
}
