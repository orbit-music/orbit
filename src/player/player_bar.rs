use gpui_kit::{
    Anchor, AnyElement, App, Context, Div, Entity, FontWeight, ObjectFit, Pixels, SharedString,
    Task, Window,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        menu::DropdownMenu,
        slider::{Slider, SliderEvent, SliderState},
        v_flex,
    },
    div, img,
    prelude::*,
    px,
};

use super::{
    NextTrack, Playback, PreviousTrack, ToggleMute, TogglePlay, ToggleQueue,
    output_button::OutputButton, playback::Track, seek_bar::SeekBar, setup::setup_ring,
};
use crate::{
    library::{Batch, Library, artist_links, heart, like_label, playlist_items, with_effect},
    lyrics::ToggleLyrics,
    spotify::{CAN_PICK_OUTPUT, Obstacle, Repeat, Song},
    ui::{Glyph, icon_button, icon_toggle, loading_ring, timestamp},
};

const COVER_SIZE: Pixels = px(48.);
const BELOW: Pixels = px(16.);
pub const HEIGHT: Pixels = px(64.);

/// The bar along the bottom of the window, below the [`SeekBar`]. That one is drawn on its own, as it
/// moves all the time and the rest hardly ever changes.
pub struct PlayerBar {
    playback: Entity<Playback>,
    library: Entity<Library>,
    seek: Entity<SliderState>,
    seek_bar: Entity<SeekBar>,
    volume: Entity<SliderState>,
    output: Option<Entity<OutputButton>>,
    /// What there is to know about the current song, by its URI. Missing until it is loaded.
    song: Option<(SharedString, Option<Song>)>,
    lyrics_open: bool,
    queue_open: bool,
    loading: Task<()>,
}

impl PlayerBar {
    pub fn new(
        playback: Entity<Playback>,
        library: Entity<Library>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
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
        // Playback changes several times a second, but the time shown only once.
        let shown = |playback: &Playback| (playback.situation(), playback.position() as u32);
        let mut before = shown(playback.read(cx));
        cx.observe_in(&playback, window, move |this, playback, window, cx| {
            this.sync_sliders(window, cx);
            this.follow_song(cx);
            let now = shown(playback.read(cx));
            if before != now {
                before = now;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&volume, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();

        let output = CAN_PICK_OUTPUT.then(|| cx.new(|cx| OutputButton::new(playback.clone(), cx)));
        let mut this = Self {
            seek_bar: cx.new(|cx| SeekBar::new(seek.clone(), playback.clone(), cx)),
            playback,
            library,
            seek,
            volume,
            output,
            song: None,
            lyrics_open: false,
            queue_open: false,
            loading: Task::ready(()),
        };
        this.sync_sliders(window, cx);
        this.follow_song(cx);
        this
    }

    pub fn seek_bar(&self) -> &Entity<SeekBar> {
        &self.seek_bar
    }

    pub fn set_lyrics_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.lyrics_open = open;
        cx.notify();
    }

    pub fn set_queue_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.queue_open = open;
        cx.notify();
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

    /// Finds out who made the current song, to link to them.
    fn follow_song(&mut self, cx: &mut Context<Self>) {
        let track = self.playback.read(cx).track();
        let uri = track.map(|track| track.uri().clone());
        if uri.as_ref() == self.song.as_ref().map(|(uri, _)| uri) {
            return;
        }
        self.song = uri.clone().map(|uri| (uri, None));
        self.loading = Task::ready(());
        let Some(uri) = uri else { return };
        let songs = self
            .library
            .update(cx, |library, cx| library.songs(vec![uri.to_string()], cx));
        self.loading = cx.spawn(async move |this, cx| match songs.await {
            Ok(songs) => {
                let _ = this.update(cx, |this, cx| {
                    this.song = Some((uri, songs.into_iter().next().flatten()));
                    cx.notify();
                });
            }
            Err(error) => log::warn!("Could not look up the current song: {error}"),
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
        let library = self.library.read(cx);
        let needs_setup = playback.needs_setup();
        let refused = |track: &Track| library.was_refused(track.uri());
        let (title, detail): (SharedString, SharedString) = match playback.track() {
            Some(track) if refused(track) => {
                let detail = t!("Spotify didn't save that. Try again.");
                (track.title.clone(), detail.into())
            }
            Some(track) if playback.is_loading() => (track.title.clone(), t!("Loading…").into()),
            Some(track) => (track.title.clone(), track.artist.clone()),
            None if playback.is_starting() => {
                (t!("Starting…").into(), t!("Getting your music").into())
            }
            None if let Some(problem) = playback.problem() => {
                (t!("Couldn't play the music").into(), problem.into())
            }
            None if let Some(share) = playback.preparing().filter(|_| needs_setup) => {
                let detail = match (share * 100.) as u32 {
                    0 => t!("Starting…").into(),
                    100 => t!("Almost done…").into(),
                    percent => t!("{percent}% downloaded", percent).into(),
                };
                (t!("Getting ready to play").into(), detail)
            }
            None if needs_setup => (
                t!("Almost ready").into(),
                Obstacle::NeedsDownloader.explanation().into(),
            ),
            None if playback.obstacle() == Some(Obstacle::NeedsPremium) => (
                t!("Spotify needs Premium to play").into(),
                t!("You can use YouTube instead").into(),
            ),
            // Other pages say how to begin. Only the place for the cover is left.
            None => return h_flex().flex_1().min_w_0().child(cover(None, cx)),
        };
        let song = self.song.as_ref().and_then(|(_, song)| song.as_ref());
        // Anything else it says there is more important than who made the song.
        let plain = playback
            .track()
            .is_some_and(|track| !playback.is_loading() && !refused(track));
        let detail: AnyElement = match song.filter(|_| plain) {
            Some(song) => artist_links(&song.artists, &self.library, cx).into_any_element(),
            None => detail.into_any_element(),
        };
        h_flex()
            .flex_1()
            .min_w_0()
            .gap_3()
            .child(match playback.preparing().filter(|_| needs_setup) {
                Some(share) => preparing(share, cx).into_any_element(),
                None => cover(playback.track(), cx).into_any_element(),
            })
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
            .when(playback.track().is_some(), |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .gap_1()
                        .child(self.render_like(cx))
                        .child(self.render_add(cx)),
                )
            })
    }

    /// Likes the current song, once it is known whether it is liked already.
    fn render_like(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let track = self.playback.read(cx).track();
        let uri = track.map(|track| track.uri().clone());
        let known = uri.and_then(|uri| {
            let liked = self.library.read(cx).is_liked(&uri)?;
            Some((uri, liked))
        });
        let liked = known.as_ref().is_some_and(|(_, liked)| *liked);
        let effect = known
            .as_ref()
            .and_then(|(uri, _)| self.library.read(cx).like_effect(uri));
        let button = icon_button("like", Glyph::Heart, like_label(liked), cx)
            .icon(heart(liked, effect))
            .toggled(liked)
            .disabled(known.is_none())
            .when_some(known, |this, (uri, liked)| {
                this.on_click(cx.listener(move |this, _, _, cx| {
                    this.library
                        .update(cx, |library, cx| library.set_liked(&uri, !liked, cx));
                }))
            });
        with_effect(button, effect)
    }

    /// Adds the current song to a playlist.
    fn render_add(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let track = self.playback.read(cx).track();
        let uri = track.map(|track| track.uri().to_string());
        let connected = self.library.read(cx).is_connected();
        let library = self.library.clone();
        icon_button(
            "add-to-playlist",
            Glyph::ListPlus,
            t!("Add to playlist"),
            cx,
        )
        .disabled(uri.is_none() || !connected)
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, cx| {
            let batch = Batch::Songs(uri.clone().into_iter().collect());
            playlist_items(menu, &batch, &library, cx)
        })
    }

    fn render_transport(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.playback.read(cx);
        let (play_glyph, play_label) = if playback.is_playing() {
            (Glyph::Pause, t!("Pause"))
        } else if playback.track().is_none() && playback.can_toggle_play() {
            (Glyph::Play, t!("Play your liked songs"))
        } else {
            (Glyph::Play, t!("Play"))
        };
        let (can_play, has_track) = (playback.can_toggle_play(), playback.track().is_some());
        let repeat = playback.repeat();
        let (repeat_glyph, repeat_label) = match repeat {
            Repeat::Off => (Glyph::Repeat, t!("Repeat: off")),
            Repeat::All => (Glyph::Repeat, t!("Repeat: all")),
            Repeat::One => (Glyph::RepeatOne, t!("Repeat: one")),
        };
        h_flex()
            .flex_none()
            .gap_2()
            .child(
                icon_toggle(
                    "shuffle",
                    Glyph::Shuffle,
                    t!("Shuffle"),
                    playback.is_shuffled(),
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.update_playback(cx, Playback::toggle_shuffle);
                })),
            )
            .child(
                icon_button("previous", Glyph::SkipBack, t!("Previous"), cx)
                    .disabled(!has_track)
                    .tooltip_with_action(t!("Previous"), &PreviousTrack, None)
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
                    .map(|this| {
                        if playback.is_loading() {
                            let color = cx.theme().primary_foreground;
                            this.icon(loading_ring("play-loading", color, cx).size(px(20.)))
                                .loading(true)
                        } else {
                            this.icon(Icon::new(play_glyph))
                        }
                    })
                    .disabled(!can_play)
                    .accessibility_label(play_label)
                    .tooltip_with_action(play_label, &TogglePlay, None)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_playback(cx, Playback::toggle_play);
                    })),
            )
            .child(
                icon_button("next", Glyph::SkipForward, t!("Next"), cx)
                    .disabled(!has_track)
                    .tooltip_with_action(t!("Next"), &NextTrack, None)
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
            t!("Unmute")
        } else {
            t!("Mute")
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
                    // Keeps its place, so that the volume doesn't move.
                    .when(playback.track().is_none(), |this| this.invisible())
                    .child(time),
            )
            .child(
                icon_toggle(
                    "lyrics",
                    Glyph::MicVocal,
                    t!("Lyrics"),
                    self.lyrics_open,
                    cx,
                )
                .tooltip_with_action(t!("Lyrics"), &ToggleLyrics, None)
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(ToggleLyrics), cx);
                }),
            )
            .child(
                icon_toggle("queue", Glyph::ListMusic, t!("Queue"), self.queue_open, cx)
                    .tooltip_with_action(t!("Queue"), &ToggleQueue, None)
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(ToggleQueue), cx);
                    }),
            )
            .children(self.output.clone())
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
                    .child(Slider::new(&self.volume).accessibility_label(t!("Volume"))),
            )
            .child(
                icon_button("fullscreen", Glyph::Maximize, t!("Full screen"), cx)
                    .ml_2()
                    .on_click(|_, window, _| window.toggle_fullscreen()),
            )
    }
}

impl Render for PlayerBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .gap_6()
            .px_4()
            .pb(BELOW)
            .bg(cx.theme().status_bar)
            .text_sm()
            .child(self.render_now_playing(cx))
            .child(self.render_transport(cx))
            .child(self.render_extras(cx))
    }
}

/// The track's cover art, or something quiet where it would be.
fn cover(track: Option<&Track>, cx: &App) -> Div {
    let frame = cover_frame(cx);
    match track.and_then(|track| track.cover.clone()) {
        Some(cover) => frame.child(
            img(cover)
                .size_full()
                .rounded(COVER_SIZE * 0.2)
                .object_fit(ObjectFit::Cover),
        ),
        None => frame.child(
            Icon::new(match track {
                Some(_) => Glyph::AudioLines,
                None => Glyph::Logo,
            })
            .size(px(if track.is_some() { 18. } else { 22. }))
            .text_color(cx.theme().muted_foreground),
        ),
    }
}

/// How much of the setup is done, where the cover will be.
fn preparing(share: f32, cx: &App) -> Div {
    cover_frame(cx).child(setup_ring(share, px(24.), cx))
}

fn cover_frame(cx: &App) -> Div {
    h_flex()
        .flex_none()
        .justify_center()
        .size(COVER_SIZE)
        .rounded(COVER_SIZE * 0.2)
        .overflow_hidden()
        .bg(cx.theme().secondary)
}

/// Keeps Space on play/pause while a slider inside has focus, which it takes when dragged.
///
/// Elsewhere the workspace leaves Space to the focused control, but a slider has no use for it.
fn plays_on_space(container: Div, cx: &Context<PlayerBar>) -> Div {
    container.on_action(cx.listener(|this, _: &TogglePlay, _, cx| {
        this.update_playback(cx, Playback::toggle_play);
    }))
}
