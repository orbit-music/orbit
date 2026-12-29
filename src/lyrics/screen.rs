use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, ElementId, Entity, FontWeight, Hsla, Image, ObjectFit,
    Pixels, ScrollEvent, SharedString, Size, StyledText, Task, TextRun, Window,
    base::{Button, Transition, transition},
    canvas,
    component::{ActiveTheme, ElementExt, Icon, h_flex, tooltip::Tooltip, v_flex},
    div, hsla, img,
    prelude::*,
    px,
};

use super::{
    CloseLyrics,
    backdrop::{Backdrop, Light},
    motion::{Goal, Motion, smooth},
    orbit::{Now, Orbit},
    sweep::{FADE, sweep},
    verses::{Verse, current, verses},
};
use crate::{
    library::Library,
    player::Playback,
    settings::{self, LyricsStyle},
    spotify::{self, Error, Lyrics, Song, Words},
    ui::{Glyph, TITLE_BAR_HEIGHT, fade_in, picture, pulse},
};

/// The time between pictures while only the backdrop moves, which is slow.
const SLOW_FRAME: Duration = Duration::from_millis(33);
/// The same when nobody looks at the window but may look over.
const IDLE_FRAME: Duration = Duration::from_millis(120);
/// How long the lyrics stay where the person scrolled before they follow the music again.
const BROWSING: Duration = Duration::from_secs(3);
/// Where the line being sung is, from the top of the view.
const FOCUS: f32 = 0.38;
/// Narrower windows have no room for a large cover beside the lyrics.
const WIDE: f32 = 1000.;
const LINE_HEIGHT: f32 = 1.22;
/// The space around each line, compared to the size of its letters.
const PADDING: f32 = 0.36;
/// Words light up this much early, as the eye notices late.
const WORD_LEAD: f32 = 0.05;
/// The space between a line's edge and its letters.
const INDENT: f32 = 16.;

enum State {
    /// Nothing is playing.
    Silent,
    Loading,
    Failed,
    Missing,
    Instrumental,
    Timed {
        credit: Arc<str>,
    },
    Untimed {
        lines: Vec<Arc<str>>,
        credit: Arc<str>,
    },
}

/// The lyrics of the current song in large type, over light in the colors of its cover.
///
/// It loads nothing and rests while it is closed.
pub struct LyricsScreen {
    playback: Entity<Playback>,
    library: Entity<Library>,
    open: bool,
    /// The song this is about.
    uri: Option<SharedString>,
    state: State,
    /// In full size, once it is loaded.
    cover: Option<Arc<Image>>,
    backdrop: Backdrop,
    /// Whether the backdrop has this song's colors, at least from the small cover.
    lit: bool,
    verses: Vec<Verse>,
    heights: Vec<f32>,
    /// The width and size of the letters that the heights are for.
    measured: Option<(f32, f32)>,
    motion: Motion,
    /// Shows the lyrics instead if the person prefers that.
    orbit: Entity<Orbit>,
    /// The size of the part with the lyrics.
    view: Size<Pixels>,
    /// When the person last scrolled, if the lyrics do not follow the music because of that.
    browsed: Option<Instant>,
    /// How far the view has changed over to browsing, from 0 to 1.
    browsing: f32,
    /// How far the backdrop has swirled, in seconds.
    phase: f32,
    last_frame: Instant,
    loading: [Task<()>; 2],
    lighting: Task<()>,
    next_frame: Task<()>,
}

impl LyricsScreen {
    pub fn new(
        playback: Entity<Playback>,
        library: Entity<Library>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&playback, |this, _, cx| {
            if this.open {
                this.follow_song(cx);
            }
        })
        .detach();
        cx.on_release(|this, cx| this.backdrop.release(cx)).detach();
        settings::observe_in_view(cx, |_, cx| cx.notify());
        Self {
            playback,
            library,
            open: false,
            uri: None,
            state: State::Silent,
            cover: None,
            backdrop: Backdrop::default(),
            lit: false,
            verses: Vec::new(),
            heights: Vec::new(),
            measured: None,
            motion: Motion::new(0),
            orbit: cx.new(Orbit::new),
            view: Size::default(),
            browsed: None,
            browsing: 0.,
            phase: 0.,
            last_frame: Instant::now(),
            loading: std::array::from_fn(|_| Task::ready(())),
            lighting: Task::ready(()),
            next_frame: Task::ready(()),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        if open {
            self.browsed = None;
            // The lines come in again.
            self.motion = Motion::new(self.verses.len());
            self.orbit.update(cx, |orbit, _| orbit.restart());
            if matches!(self.state, State::Failed) {
                self.uri = None;
            }
            self.follow_song(cx);
        }
        cx.notify();
    }

    fn follow_song(&mut self, cx: &mut Context<Self>) {
        let track = self.playback.read(cx).track();
        let uri = track.map(|track| track.uri().clone());
        let small = track.and_then(|track| track.cover.clone());
        if self.uri != uri {
            self.uri = uri.clone();
            self.lit = false;
            self.verses.clear();
            self.orbit.update(cx, |orbit, _| orbit.restart());
            self.browsed = None;
            if let Some(cover) = self.cover.take() {
                cover.remove_asset(cx);
            }
            match uri {
                Some(uri) => self.load(uri, cx),
                None => {
                    self.state = State::Silent;
                    self.loading = std::array::from_fn(|_| Task::ready(()));
                    self.backdrop.change(None, cx);
                }
            }
            cx.notify();
        }
        // The small cover comes sooner, and has the same colors.
        if !self.lit
            && let Some(small) = small
        {
            self.light(small, cx);
        }
    }

    fn load(&mut self, uri: SharedString, cx: &mut Context<Self>) {
        self.state = State::Loading;
        let (lyrics, songs) = self.library.update(cx, |library, cx| {
            let lyrics = library.lyrics(uri.to_string(), cx);
            (lyrics, library.songs(vec![uri.to_string()], cx))
        });
        self.loading = [
            cx.spawn(async move |this, cx| {
                let lyrics = lyrics.await;
                let found = lyrics.as_ref().ok().cloned().flatten();
                let better = this.update(cx, |this, cx| {
                    this.show(lyrics, cx);
                    let lyrics = found.filter(|lyrics| {
                        matches!(lyrics.words, Words::Timed(_)) && !lyrics.follows_words()
                    })?;
                    Some(this.library.update(cx, |library, cx| {
                        library.word_times(uri.to_string(), lyrics, cx)
                    }))
                });
                let Ok(Some(better)) = better else { return };
                match better.await {
                    Ok(Some(lyrics)) => {
                        let _ = this.update(cx, |this, cx| this.refine(lyrics, cx));
                    }
                    Ok(None) => {}
                    Err(error) => log::warn!("Could not get the times of the words: {error}"),
                }
            }),
            cx.spawn(async move |this, cx| {
                let cover = match load_cover(songs).await {
                    Ok(cover) => cover,
                    Err(error) => {
                        log::warn!("Could not load the cover: {error}");
                        None
                    }
                };
                let Some(cover) = cover else { return };
                let _ = this.update(cx, |this, cx| {
                    if !this.lit {
                        this.light(cover.clone(), cx);
                    }
                    this.cover = Some(cover);
                    cx.notify();
                });
            }),
        ];
    }

    fn show(&mut self, lyrics: Result<Option<Lyrics>, Error>, cx: &mut Context<Self>) {
        self.state = match lyrics {
            Ok(Some(Lyrics { words, credit })) => match words {
                Words::Timed(lines) => {
                    let duration = self.playback.read(cx).duration();
                    self.verses = verses(&lines, duration);
                    if self.verses.is_empty() {
                        State::Instrumental
                    } else {
                        State::Timed { credit }
                    }
                }
                Words::Untimed(lines) => State::Untimed { lines, credit },
                Words::Instrumental => State::Instrumental,
            },
            Ok(None) => State::Missing,
            Err(error) => {
                log::error!("Could not get lyrics: {error}");
                State::Failed
            }
        };
        self.motion = Motion::new(self.verses.len());
        self.measured = None;
        self.orbit.update(cx, |orbit, _| orbit.restart());
        cx.notify();
    }

    /// Takes the same lyrics with better times. Nothing moves because of that.
    fn refine(&mut self, lyrics: Lyrics, cx: &mut Context<Self>) {
        let Words::Timed(lines) = lyrics.words else {
            return;
        };
        let better = verses(&lines, self.playback.read(cx).duration());
        if better.len() == self.verses.len() {
            self.verses = better;
            self.orbit.update(cx, |orbit, _| orbit.refresh());
            self.state = State::Timed {
                credit: lyrics.credit,
            };
            cx.notify();
        }
    }

    /// Gives the backdrop the colors of this cover.
    fn light(&mut self, cover: Arc<Image>, cx: &mut Context<Self>) {
        self.lit = true;
        let light = cx.background_spawn(async move { Light::new(&cover.bytes) });
        self.lighting = cx.spawn(async move |this, cx| {
            let light = light.await;
            let _ = this.update(cx, |this, cx| {
                this.backdrop.change(light, cx);
                cx.notify();
            });
        });
    }

    fn try_again(&mut self, cx: &mut Context<Self>) {
        self.uri = None;
        self.follow_song(cx);
    }

    fn seek(&mut self, position: f32, cx: &mut Context<Self>) {
        self.browsed = None;
        self.orbit.update(cx, |orbit, _| orbit.stop_browsing());
        self.playback.update(cx, |playback, cx| {
            playback.seek(position);
            cx.notify();
        });
        cx.notify();
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let line_height = px(self.letters() * LINE_HEIGHT);
        let delta = f32::from(event.delta.pixel_delta(line_height).y);
        if delta == 0. || !matches!(self.state, State::Timed { .. }) {
            return;
        }
        let view = f32::from(self.view.height);
        let moving = self.motion.verses().iter();
        let heights = moving
            .zip(&self.heights)
            .map(|(verse, height)| verse.open * height);
        let last = heights.sum::<f32>() - view * (1. - FOCUS);
        let first = -view * FOCUS;
        let scroll = (self.motion.scroll() - delta).clamp(first, last.max(first));
        self.motion.hold(scroll);
        self.browsed = Some(Instant::now());
        cx.notify();
    }

    /// The size of the letters.
    fn letters(&self) -> f32 {
        let (width, height) = (f32::from(self.view.width), f32::from(self.view.height));
        (width * 0.066).min(height * 0.08).clamp(24., 46.)
    }

    /// Finds out how high each verse is, unless that is known.
    fn measure(&mut self, window: &mut Window) {
        let (letters, width) = (self.letters(), f32::from(self.view.width));
        if self.measured == Some((width, letters)) {
            return;
        }
        self.measured = Some((width, letters));
        let mut font = window.text_style().font();
        font.weight = FontWeight::BOLD;
        let room = px((width - INDENT * 2.).max(1.));
        let line_height = letters * LINE_HEIGHT;
        let rows = |text: &SharedString| {
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: white(1.),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let text = text.clone();
            let shaped =
                window
                    .text_system()
                    .shape_text(text, px(letters), &[run], Some(room), None);
            shaped.map_or(1., |lines| {
                let heights = lines.iter().map(|line| line.size(px(line_height)).height);
                heights.map(f32::from).sum::<f32>() / line_height
            })
        };
        self.heights = self
            .verses
            .iter()
            .map(|verse| {
                verse.text.as_ref().map_or(1., rows) * line_height + letters * PADDING * 2.
            })
            .collect();
    }

    /// Moves everything on. Returns the verse being sung, if there is one.
    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<usize> {
        // A long pause must not make it jump.
        let elapsed = self.last_frame.elapsed().as_secs_f32().min(0.1);
        self.last_frame = Instant::now();
        let still = cx.reduce_motion();
        if !still {
            self.phase += elapsed;
        }
        if self.browsed.is_some_and(|since| since.elapsed() > BROWSING)
            && self.playback.read(cx).is_playing()
        {
            self.browsed = None;
        }
        let browsing = if self.browsed.is_some() { 1. } else { 0. };
        self.browsing += (browsing - self.browsing) * (elapsed * 8.).min(1.);

        let playback = self.playback.read(cx);
        let (position, playing) = (playback.position(), playback.is_playing());
        let mut moving = self.backdrop.is_changing() || (browsing - self.browsing).abs() > 0.01;
        let mut sung = None;
        if matches!(self.state, State::Timed { .. }) && self.view.width > px(0.) {
            self.measure(window);
            sung = current(&self.verses, position);
            let goals: Vec<_> = self
                .verses
                .iter()
                .zip(&self.heights)
                .enumerate()
                .map(|(ix, (verse, height))| Goal {
                    height: *height,
                    lit: sung == Some(ix),
                    open: verse.text.is_some() || sung == Some(ix),
                })
                .collect();
            if self.browsed.is_none() {
                let ix = sung.unwrap_or(0);
                let above = goals[..ix].iter().filter(|goal| goal.open);
                let above: f32 = above.map(|goal| goal.height).sum();
                let middle = above + goals[ix].height / 2.;
                self.motion
                    .follow(middle - f32::from(self.view.height) * FOCUS, ix);
            }
            if still {
                self.motion.settle(&goals);
            } else {
                moving |= self.motion.advance(&goals, elapsed);
                moving |= playing && sung.is_some_and(|ix| self.is_singing(ix, position));
            }
        }

        if moving && !still {
            window.request_animation_frame();
        } else {
            let wait = match (window.is_window_active(), still) {
                (true, false) => SLOW_FRAME,
                _ if playing || self.browsed.is_some() => IDLE_FRAME,
                _ => return sung,
            };
            self.next_frame = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            });
        }
        sung
    }

    fn is_singing(&self, ix: usize, position: f32) -> bool {
        let last = self.verses[ix].sung.last();
        last.is_some_and(|part| position < part.end + FADE)
    }

    fn render_verses(&self, sung: Option<usize>, cx: &mut Context<Self>) -> Div {
        let State::Timed { credit } = &self.state else {
            return div();
        };
        let height = f32::from(self.view.height);
        let letters = self.letters();
        let position = self.playback.read(cx).position();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut bottom = 0.;
        for (ix, (verse, moving)) in self.verses.iter().zip(self.motion.verses()).enumerate() {
            let full = self.heights.get(ix).copied().unwrap_or(0.);
            let room = full * moving.open;
            bottom = moving.top + room;
            if bottom < -20. || moving.top > height + 20. || room < 1. {
                continue;
            }
            let middle = moving.top + room / 2.;
            // The line being sung stays, however high it is.
            let edge = edge(moving.top, moving.top + room - letters, height).max(moving.light);
            let rest = rest(middle, height);
            let rest = rest + (0.62 - rest) * self.browsing;
            let Some(text) = &verse.text else {
                let progress = (position - verse.start) / (verse.end - verse.start).max(0.1);
                let dots = dots(progress, self.phase, letters, moving.open * edge);
                let row = h_flex().absolute().top(px(moving.top)).left(px(INDENT));
                rows.push(row.h(px(room)).child(dots).into_any_element());
                continue;
            };
            // What was sung stays lit until the next line, and then fades as a whole.
            let strength = if sung == Some(ix) { 1. } else { moving.light };
            let dim = rest * edge;
            let light = (strength > 0.).then(|| {
                // As it is drawn over the dim text, both add up to white.
                let color = white((1. - rest) * edge * strength / (1. - dim).max(0.01));
                sweep(
                    text.clone(),
                    verse.sung.clone(),
                    position + WORD_LEAD,
                    px(letters),
                    px(letters * LINE_HEIGHT),
                    color,
                )
            });
            let start = verse.start;
            rows.push(
                Button::new(("verse", ix))
                    .accessibility_label(text.clone())
                    // Clicking must not take focus, or Space would press the line instead of
                    // pausing.
                    .on_any_mouse_down(|_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, _, _, cx| this.seek(start, cx)))
                    .absolute()
                    .top(px(moving.top))
                    .left_0()
                    .w_full()
                    .h(px(full))
                    .px(px(INDENT))
                    .py(px(letters * PADDING))
                    .rounded(px(14.))
                    .cursor_pointer()
                    .text_color(white(dim))
                    .hover(|style| style.bg(white(0.08)))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            // Buttons have their own.
                            .line_height(px(letters * LINE_HEIGHT))
                            .child(StyledText::new(text.clone()))
                            .children(light),
                    )
                    .into_any_element(),
            );
        }
        if !self.verses.is_empty() && bottom < height {
            let place = bottom + letters;
            let credit = credit_line(credit, 0.45 * edge(place, place + letters, height));
            rows.push(
                credit
                    .absolute()
                    .top(px(place))
                    .left(px(INDENT))
                    .into_any_element(),
            );
        }
        div()
            .absolute()
            .inset_0()
            .text_size(px(letters))
            .line_height(px(letters * LINE_HEIGHT))
            .font_weight(FontWeight::BOLD)
            .children(rows)
    }

    /// The lines, one below the other, and the song beside or above them.
    fn render_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sung = self.advance(window, cx);
        let wide = f32::from(window.viewport_size().width) >= WIDE;
        let view = cx.weak_entity();
        let lyrics = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .on_scroll(cx.listener(|this, event, _, cx| this.scroll(event, cx)))
            .on_prepaint(move |bounds, window, cx| {
                let changed = view.update(cx, |this, _| {
                    std::mem::replace(&mut this.view, bounds.size) != bounds.size
                });
                if changed.unwrap_or(false) {
                    let view = view.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    });
                }
            })
            .child(self.render_verses(sung, cx))
            .child(self.render_other(cx));
        let close = close_button();
        let viewport = window.viewport_size();
        if wide {
            let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
            let size = (width * 0.33).min(height * 0.48).clamp(200., 460.);
            let song = self.render_song(size, true, window, cx);
            h_flex()
                .size_full()
                .items_stretch()
                .child(
                    h_flex()
                        .w(gpui_kit::relative(0.44))
                        .justify_center()
                        .child(song),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_stretch()
                        .pr(px(72.))
                        .child(lyrics),
                )
                .child(div().absolute().top_0().right(px(20.)).child(close))
                .into_any_element()
        } else {
            let song = self.render_song(52., false, window, cx);
            v_flex()
                .size_full()
                .px_4()
                .child(
                    h_flex()
                        .flex_none()
                        .pl(px(INDENT))
                        .pb_4()
                        .gap_4()
                        .justify_between()
                        .child(song)
                        .child(close),
                )
                .child(lyrics)
                .into_any_element()
        }
    }

    /// The words around the cover, or only the planet if there are none.
    fn render_orbit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let elapsed = self.last_frame.elapsed().as_secs_f32().min(0.1);
        self.last_frame = Instant::now();
        let still = cx.reduce_motion();
        if !still {
            self.phase += elapsed;
        }
        let playback = self.playback.read(cx);
        let (position, playing) = (playback.position(), playback.is_playing());
        let small = playback.track().and_then(|track| track.cover.clone());
        let now = Now {
            verses: &self.verses,
            current: current(&self.verses, position),
            position,
            playing,
            meter: playback.meter().cloned(),
            cover: self.cover.clone().or(small),
            elapsed,
            still,
        };
        let moving = self.orbit.update(cx, |orbit, cx| {
            orbit.advance(now, window, cx);
            orbit.is_moving()
        });
        let active = window.is_window_active();
        if !still && active && (playing || moving || self.backdrop.is_changing()) {
            window.request_animation_frame();
        } else {
            let wait = if still { IDLE_FRAME } else { SLOW_FRAME };
            self.next_frame = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            });
        }

        let orbit = self.orbit.clone();
        let paint = move |bounds: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| {
            orbit.update(cx, |orbit, cx| orbit.paint(bounds, window, cx));
        };
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            // Space is darker than what the other lyrics are on.
            .bg(hsla(240. / 360., 0.3, 0.03, 0.62))
            .child(canvas(|_, _, _| {}, paint).size_full())
    }

    /// What lies over the planet and its ring: what they do, and what there is to say.
    fn render_controls(
        &mut self,
        close: impl IntoElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let orbit = self.orbit.clone();
        let hovered = orbit.read(cx).is_hovered();
        let position = self.playback.read(cx).position();
        // Those who cannot see the words still get to know them.
        let line = current(&self.verses, position).and_then(|ix| self.verses[ix].text.clone());
        let ring = div()
            .id("orbit-lyrics")
            .aria_label(line.unwrap_or_else(|| "Lyrics".into()))
            .absolute()
            .inset_0()
            .when(hovered, |this| this.cursor_pointer())
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let delta = event.delta.pixel_delta(px(40.));
                // It turns with either direction, whichever is meant.
                let (x, y) = (f32::from(delta.x), f32::from(delta.y));
                let by = if x.abs() > y.abs() { x } else { y };
                this.orbit.update(cx, |orbit, _| orbit.browse(by));
                cx.notify();
            }))
            .on_mouse_move(
                cx.listener(|this, event: &gpui_kit::MouseMoveEvent, _, cx| {
                    let place = Some(event.position);
                    if this.orbit.update(cx, |orbit, _| orbit.hover(place)) {
                        cx.notify();
                    }
                }),
            )
            .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                if !inside && this.orbit.update(cx, |orbit, _| orbit.hover(None)) {
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, event: &gpui_kit::ClickEvent, _, cx| {
                let time = this.orbit.read(cx).time_at(event.position());
                if let Some(time) = time {
                    this.seek(time.max(0.), cx);
                }
            }));
        let song = self.render_song(52., false, window, cx);
        let message = self.message();
        let credit = match &self.state {
            State::Timed { credit } => Some(credit_line(credit, 0.4)),
            _ => None,
        };
        let note = message.map(|message| {
            v_flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(white(0.95))
                        .child(message.title),
                )
                .child(
                    div()
                        .text_base()
                        .text_color(white(0.6))
                        .child(message.detail),
                )
                .when(message.failed, |this| this.child(again(cx)))
        });
        div()
            .size_full()
            .relative()
            .child(ring)
            .child(
                h_flex()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .px(px(20.))
                    .gap_4()
                    .justify_between()
                    .items_start()
                    .child(song)
                    .child(close),
            )
            .child(
                v_flex()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(20.))
                    .items_center()
                    .children(note)
                    .children(credit),
            )
    }

    /// What there is instead of timed lyrics.
    fn render_other(&self, cx: &mut Context<Self>) -> AnyElement {
        let letters = self.letters();
        match &self.state {
            State::Loading => return skeleton(letters).into_any_element(),
            State::Untimed { lines, credit } => {
                return self.render_untimed(lines, credit).into_any_element();
            }
            _ => {}
        }
        let Some(message) = self.message() else {
            return div().into_any_element();
        };
        let Message {
            glyph,
            title,
            detail,
            failed,
        } = message;
        let message = v_flex()
            .size_full()
            .px(px(INDENT))
            .justify_center()
            .items_start()
            .gap_2()
            .child(Icon::new(glyph).size(px(36.)).mb_2().text_color(white(0.7)))
            .child(
                div()
                    .text_size(px(letters * 0.8))
                    .line_height(px(letters))
                    .font_weight(FontWeight::BOLD)
                    .text_color(white(0.95))
                    .child(title),
            )
            .child(div().text_base().text_color(white(0.6)).child(detail))
            .when(failed, |this| this.child(again(cx)));
        fade_in("lyrics-message", message).into_any_element()
    }

    /// Why there are no lyrics, if there is a reason.
    fn message(&self) -> Option<Message> {
        let (glyph, title, detail) = match &self.state {
            State::Timed { .. } | State::Loading | State::Untimed { .. } => return None,
            State::Silent => (
                Glyph::MicVocal,
                "Nothing playing",
                "Play a song to see its lyrics here",
            ),
            State::Missing => (
                Glyph::MicVocal,
                "No lyrics for this one",
                "Nobody has added them yet",
            ),
            State::Instrumental => (Glyph::AudioLines, "Just music", "This song has no words"),
            State::Failed => (
                Glyph::MicVocal,
                "Couldn't load the lyrics",
                "Check your internet connection",
            ),
        };
        Some(Message {
            glyph,
            title,
            detail,
            failed: matches!(self.state, State::Failed),
        })
    }

    fn render_untimed(&self, lines: &[Arc<str>], credit: &str) -> impl IntoElement + use<> {
        let letters = self.letters() * 0.72;
        let id: SharedString = self.uri.clone().unwrap_or_default();
        let text = v_flex()
            .px(px(INDENT))
            .pt(px(24.))
            .pb(px(80.))
            .gap(px(letters * 0.45))
            .text_size(px(letters))
            .line_height(px(letters * LINE_HEIGHT))
            .font_weight(FontWeight::BOLD)
            .text_color(white(0.88))
            .child(
                div()
                    .text_sm()
                    .pb_3()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(white(0.55))
                    .child("These lyrics don't follow the music"),
            )
            .children(lines.iter().map(|line| {
                // An empty line still separates verses.
                let height = px(letters * 0.7);
                div().min_h(height).child(SharedString::from(line))
            }))
            .child(credit_line(credit, 0.45).pt_4());
        div()
            .id(ElementId::from(id))
            .size_full()
            .overflow_y_scroll()
            .child(fade_in("untimed-lyrics", text))
    }

    /// The cover, title and artist. Small ones are for above the lyrics, others for beside them.
    fn render_song(
        &self,
        size: f32,
        large: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let playback = self.playback.read(cx);
        let playing = playback.is_playing();
        let Some(track) = playback.track() else {
            return div().into_any_element();
        };
        let (title, artist) = (track.title.clone(), track.artist.clone());
        let cover = self.cover.clone().or_else(|| track.cover.clone());
        // It leans back while the music rests.
        let rested = if playing || !large { 1. } else { 0.9 };
        let motion = &cx.theme().motion;
        let ease = Transition::new(motion.duration_slow).easing(motion.easing_move.clone());
        let scale = transition("lyrics-cover", rested, ease, window, cx);
        let shown = px(size * scale);
        let radius = px(if large { 14. } else { 8. });
        let art = h_flex()
            .justify_center()
            .size(shown)
            .rounded(radius)
            .overflow_hidden()
            .bg(white(0.1))
            .when(large, |this| this.shadow_2xl())
            .map(|this| match cover {
                Some(cover) => {
                    let picture = img(cover).size_full().rounded(radius);
                    this.child(picture.object_fit(ObjectFit::Cover))
                }
                None => this.child(
                    Icon::new(Glyph::AudioLines)
                        .size(px(size * 0.3))
                        .text_color(white(0.5)),
                ),
            });
        // Its left edge and the space below stay in line with the title.
        let frame = h_flex().flex_none().items_end().size(px(size)).child(art);
        let names = v_flex()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .text_color(white(1.))
                    .map(|this| {
                        if large {
                            this.text_2xl()
                        } else {
                            this.text_base()
                        }
                    })
                    .child(title),
            )
            .child(
                div()
                    .truncate()
                    .text_color(white(0.65))
                    .map(|this| {
                        if large {
                            this.text_base()
                        } else {
                            this.text_sm()
                        }
                    })
                    .child(artist),
            );
        let song = if large {
            v_flex().w(px(size)).gap_5().child(frame).child(names)
        } else {
            h_flex().min_w_0().gap_3().child(frame).child(names)
        };
        // Each song comes in anew.
        let id = SharedString::from(format!("song-{}", self.uri.clone().unwrap_or_default()));
        fade_in(id, song).into_any_element()
    }
}

fn close_button() -> impl IntoElement {
    Button::new("close-lyrics")
        .accessibility_label("Close lyrics")
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .on_click(|_, window, cx| window.dispatch_action(Box::new(CloseLyrics), cx))
        .tooltip(|window, cx| Tooltip::new("Close lyrics").build(window, cx))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(36.))
        .rounded_full()
        .bg(white(0.1))
        .hover(|style| style.bg(white(0.2)))
        .cursor_pointer()
        .child(
            Icon::new(Glyph::ChevronDown)
                .size(px(20.))
                .text_color(white(0.9)),
        )
}

struct Message {
    glyph: Glyph,
    title: &'static str,
    detail: &'static str,
    /// Whether trying again may help.
    failed: bool,
}

fn again(cx: &mut Context<LyricsScreen>) -> impl IntoElement + use<> {
    Button::new("lyrics-again")
        .mt_3()
        .px_4()
        .py_2()
        .rounded_full()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(white(1.))
        .bg(white(0.14))
        .hover(|style| style.bg(white(0.22)))
        .cursor_pointer()
        .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)))
        .child("Try again")
}

/// The song's cover in full size.
async fn load_cover(
    songs: Task<Result<Vec<Option<Song>>, Error>>,
) -> Result<Option<Arc<Image>>, Error> {
    let song = songs.await?.into_iter().next().flatten();
    let Some(url) = song.and_then(|song| song.cover) else {
        return Ok(None);
    };
    Ok(picture(spotify::fetch_image(url.to_string()).await?))
}

fn white(opacity: f32) -> Hsla {
    hsla(0., 0., 1., opacity)
}

fn credit_line(credit: &str, opacity: f32) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::NORMAL)
        .text_color(white(opacity))
        .child(SharedString::from(format!("Lyrics from {credit}")))
}

/// How much is left of what is between `top` and `bottom`. It is gone before it is cut off.
fn edge(top: f32, bottom: f32, height: f32) -> f32 {
    smooth((top + 8.) / 80.) * smooth((height - bottom + 8.) / 80.)
}

/// How bright a line is that is not being sung. It fades with the distance from the one that is,
/// sooner above, where the words are over.
fn rest(middle: f32, height: f32) -> f32 {
    let distance = (middle - height * FOCUS) / height.max(1.);
    let far = if distance < 0. {
        -distance / 0.3
    } else {
        distance / 0.6
    };
    0.46 - 0.3 * smooth(far)
}

/// Three dots that fill up until the singing goes on, breathing meanwhile.
fn dots(progress: f32, phase: f32, letters: f32, opacity: f32) -> Div {
    let breath = 1. + 0.1 * (phase * 2.6).sin();
    let size = letters * 0.3;
    h_flex()
        .gap(px(size * 0.75))
        .children((0..3).map(move |ix| {
            let filled = smooth(progress * 3. - ix as f32);
            let dot = div()
                .size(px(size * breath))
                .rounded_full()
                .bg(white((0.25 + 0.75 * filled) * opacity));
            h_flex().justify_center().size(px(size * 1.1)).child(dot)
        }))
}

fn skeleton(letters: f32) -> impl IntoElement {
    let bones = [0.72, 0.9, 0.55, 0.8, 0.64].map(|width| {
        div()
            .h(px(letters * 0.8))
            .w(gpui_kit::relative(width))
            .rounded(px(8.))
            .bg(white(0.13))
    });
    let shapes = v_flex()
        .size_full()
        .px(px(INDENT))
        .justify_center()
        .gap(px(letters * 0.9))
        .children(bones);
    pulse("lyrics-loading", shapes)
}

impl Render for LyricsScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Without times, there is nothing to turn the ring by.
        let orbits = settings::get(cx).lyrics_style == LyricsStyle::Orbit
            && !matches!(self.state, State::Untimed { .. });
        let scene = orbits.then(|| self.render_orbit(window, cx));
        let content = if orbits {
            let close = close_button();
            self.render_controls(close, window, cx).into_any_element()
        } else {
            self.render_lines(window, cx)
        };
        div()
            .size_full()
            .relative()
            .child(self.backdrop.render(self.phase))
            .children(scene)
            .child(
                // The strip above still moves the window.
                div()
                    .absolute()
                    .top(TITLE_BAR_HEIGHT)
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .occlude()
                    .child(content),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_in_focus_is_the_brightest_and_the_ends_fade_out() {
        let height = 600.;
        let focus = height * FOCUS;
        assert!(rest(focus, height) > rest(focus + 100., height));
        assert!(rest(focus - 100., height) < rest(focus + 100., height));
        assert_eq!(edge(focus, focus + 50., height), 1.);
        assert_eq!(edge(-10., 90., height), 0.);
        assert_eq!(edge(height - 40., height + 10., height), 0.);
    }
}
