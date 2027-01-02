use std::time::{Duration, Instant};

use gpui_kit::{
    Bounds, Context, Entity, Pixels, Point, Rgba, Size, Task, Window, canvas, div, fill, point,
    prelude::*, px, size,
};

use crate::{
    player::{Blend, CoverColors, Playback, SongColors},
    settings::{self, MatchSong},
};

/// Smooth for something this slow, at a fraction of the work of the display's full rate.
/// That falls together with every second picture of the seek bar, so that none is drawn only for
/// this.
const FRAME: Duration = Duration::from_millis(58);
/// The same while it warms up or cools down under the pointer or changes its colors, which is
/// faster.
const WARM_FRAME: Duration = Duration::from_millis(25);
/// A picture that comes this much too early still counts.
const EARLY: Duration = Duration::from_millis(5);
/// The distance between marks, and the sizes of the coldest and the hottest.
const PITCH: f32 = 10.;
const MIN_MARK: f32 = 1.5;
const MAX_MARK: f32 = 9.;
/// Where the marks begin to appear, to the right of the text, and over what distance.
const LEFT: f32 = 400.;
const FADE_IN: f32 = 110.;
/// Cooler marks than this are not worth drawing.
const COLDEST: f32 = 0.015;
/// Less warmth than this from the pointer does not show.
const NO_WARMTH: f32 = 0.01;
/// How fast it flows while music plays, and otherwise.
const PLAYING: f32 = 1.;
const RESTING: f32 = 0.3;

/// Heat drifting through a grid of marks, which are squares where it is hot and melt into small
/// circles where it is not. It flows faster while music plays and warms up under the pointer.
pub struct Art {
    playback: Entity<Playback>,
    colors: Entity<SongColors>,
    /// How far it has flowed, in seconds at full speed.
    phase: f32,
    speed: f32,
    /// Where the page has room for it, in the window.
    place: Bounds<Pixels>,
    /// Where the pointer is or last was, and how much warmth it gives.
    pointer: Point<Pixels>,
    warmth: f32,
    hovered: bool,
    /// The marks that were drawn last, and for what. Often they can be drawn again as they are.
    drawn: Option<(Field, Vec<Mark>)>,
    last_frame: Instant,
    /// Set while the art is on screen, because drawing it asks for the next frame.
    next_frame: Task<()>,
}

impl Art {
    pub fn new(playback: Entity<Playback>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // It rests while the window is in the background, and goes on after.
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        let wanted = |choice| choice == MatchSong::Both;
        let colors = cx.new(|cx| SongColors::new(playback.clone(), wanted, cx));
        cx.observe(&colors, |_, _, cx| cx.notify()).detach();
        Self {
            playback,
            colors,
            phase: 0.,
            speed: RESTING,
            place: Bounds::default(),
            pointer: Point::default(),
            warmth: 0.,
            hovered: false,
            drawn: None,
            last_frame: Instant::now(),
            next_frame: Task::ready(()),
        }
    }

    /// Keeps room for the art, which is drawn there but behind the page. It feels the pointer there.
    pub fn place(art: &Entity<Self>) -> impl IntoElement + use<> {
        let (placed, pointed, hovered) = (art.clone(), art.clone(), art.clone());
        div()
            .id("home-art")
            .size_full()
            .on_mouse_move(move |event, _, cx| {
                pointed.update(cx, |art, _| art.pointer = event.position);
            })
            .on_hover(move |is_hovered, _, cx| {
                hovered.update(cx, |art, _| art.hovered = *is_hovered);
            })
            .child(
                canvas(
                    move |bounds, _, cx| placed.update(cx, |art, _| art.place = bounds),
                    |_, _, _, _| {},
                )
                .size_full(),
            )
    }

    /// Moves on, unless it is only drawn again because something else in the window moved.
    fn advance(&mut self, cx: &mut Context<Self>) {
        let is_warm = self.hovered || self.warmth > NO_WARMTH;
        let is_fast = is_warm || self.colors.read(cx).is_changing(cx);
        let wait = if is_fast { WARM_FRAME } else { FRAME };
        let elapsed = self.last_frame.elapsed();
        if elapsed + EARLY < wait {
            return;
        }
        // A long pause must not make it jump.
        let elapsed = elapsed.min(FRAME * 2).as_secs_f32();
        self.last_frame = Instant::now();
        let speed = if self.playback.read(cx).is_playing() {
            PLAYING
        } else {
            RESTING
        };
        let warmth = if self.hovered { 1. } else { 0. };
        self.speed = ease(self.speed, speed, elapsed * 2.);
        self.warmth = ease(self.warmth, warmth, elapsed * 5.);
        self.phase += self.speed * elapsed;

        self.draw_again(wait, cx);
    }

    fn draw_again(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self.next_frame = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        });
    }

    fn paint(&mut self, colors: Blend, window: &mut Window) {
        let place = self.place;
        let is_warm = self.warmth > NO_WARMTH;
        let field = Field {
            size: place.size,
            phase: self.phase,
            pointer: if is_warm {
                self.pointer - place.origin
            } else {
                Point::default()
            },
            warmth: if is_warm { self.warmth } else { 0. },
            colors,
        };
        let (_, marks) = match self.drawn.take().filter(|(drawn, _)| *drawn == field) {
            Some(drawn) => self.drawn.insert(drawn),
            None => {
                let marks = field.marks();
                self.drawn.insert((field, marks))
            }
        };
        // No mark covers another, so none has to be put in front of the others.
        window.paint_layer(|window| {
            for mark in marks {
                let bounds = mark.bounds + place.origin;
                window.paint_quad(fill(bounds, mark.color).corner_radii(mark.radius));
            }
        });
    }
}

impl Render for Art {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if window.is_window_active() && settings::get(cx).moving_art && !cx.reduce_motion() {
            self.advance(cx);
        } else if self.colors.read(cx).is_changing(cx) {
            self.draw_again(WARM_FRAME, cx);
        }
        let art = cx.entity();
        // The page finds its place first, and only then everything is painted.
        canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                let colors = art.read(cx).colors.read(cx);
                let colors = colors.blend(|theme| &theme.art, CoverColors::art, cx);
                art.update(cx, |art, _| art.paint(colors, window));
            },
        )
        .size_full()
    }
}

/// Everything that the marks depend on.
#[derive(Clone, PartialEq)]
struct Field {
    size: Size<Pixels>,
    phase: f32,
    /// Where the pointer is from the corner, and how much warmth it gives.
    pointer: Point<Pixels>,
    warmth: f32,
    colors: Blend,
}

/// A mark with its place from the corner.
struct Mark {
    bounds: Bounds<Pixels>,
    radius: Pixels,
    color: Rgba,
}

impl Field {
    fn marks(&self) -> Vec<Mark> {
        let mut marks = Vec::new();
        let (width, height) = (f32::from(self.size.width), f32::from(self.size.height));
        let pointer = (f32::from(self.pointer.x), f32::from(self.pointer.y));
        // It spreads over what the text leaves free, a little to the right to make room for the
        // island. In a small window the text covers the island instead of everything shrinking.
        let free = (width - LEFT).max(0.);
        let center = LEFT + free * 0.6;
        let spread = (free / 1.85).clamp(height * 0.6, height * 1.5);
        for column in 0..(width / PITCH) as usize {
            let x = (column as f32 + 0.5) * PITCH;
            let clear = smooth((x - LEFT) / FADE_IN);
            if clear == 0. {
                continue;
            }
            for row in 0..(height / PITCH) as usize {
                let y = (row as f32 + 0.5) * PITCH;
                // Cools off toward the edges, so nothing looks cut off.
                let edge = smooth(y.min(height - y).min(width - x) / 56.);
                let around = ((x - center) / spread, y / height - 0.5);
                let (dx, dy) = ((x - pointer.0) / 44., (y - pointer.1) / 44.);
                let warmth = 0.35 * self.warmth * bell(dx.hypot(dy));
                let heat = (heat(around, self.phase) + warmth) * clear * edge;
                if heat < COLDEST {
                    continue;
                }
                let mark = MIN_MARK + (MAX_MARK - MIN_MARK) * (heat / 0.85).min(1.).powf(0.8);
                let roundness = 1. - smooth((heat - 0.3) / 0.45);
                let corner = point(px(x - mark / 2.), px(y - mark / 2.));
                marks.push(Mark {
                    bounds: Bounds::new(corner, size(px(mark), px(mark))),
                    radius: px(mark / 2. * roundness),
                    color: Rgba {
                        a: smooth(heat / 0.1),
                        ..self.colors.at(heat)
                    },
                });
            }
        }
        marks
    }
}

/// How hot it is at a place relative to the center, from 0 to 1.
///
/// A long body with the heat in its middle, and a cooler island to its left. All parts add up, so
/// they flow together where they meet.
fn heat((x, y): (f32, f32), phase: f32) -> f32 {
    // Bending the space bends everything in it, which keeps the shapes from looking geometric.
    let (x, y) = (
        x + 0.05 * (y * 5. + phase * 0.6).sin(),
        y + 0.05 * (x * 4.2 - phase * 0.7).sin() + 0.02 * (x * 9. + phase * 0.5).sin(),
    );

    // Along the body, which rises to the right, and across it.
    let (sin, cos) = (0.4, 0.917);
    let (along, across) = (x * cos - y * sin, x * sin + y * cos);
    let thickness = 0.115 + 0.035 * (along * 5. - phase * 0.5).sin();
    let body = 0.5 * bell(across / thickness) * bell(along / 0.6);
    let glow = 0.24 * bell(across / 0.29) * bell(along / 0.75);
    // The core stays near the middle, and a smaller one wanders near the upper end.
    let spot =
        |center: f32, long: f32, wide: f32| bell((along - center) / long) * bell(across / wide);
    let core = 1.3 * spot(0.05 * (phase * 0.35).sin(), 0.19, 0.12);
    let ember = 0.6 * spot(0.42 + 0.07 * (phase * 0.45 + 2.).sin(), 0.12, 0.1);

    let (dx, dy) = (
        x + 0.7 + 0.03 * (phase * 0.4).sin(),
        y + 0.17 + 0.03 * (phase * 0.55).cos(),
    );
    let (long, wide) = (dx * 0.94 - dy * 0.34, dx * 0.34 + dy * 0.94);
    let island =
        0.4 * bell((long / 0.15).hypot(wide / 0.1)) + 0.16 * bell((long / 0.27).hypot(wide / 0.2));

    // Levels off, so the core keeps its shades instead of becoming one flat color.
    1. - (-1.5 * (body + glow + core + ember + island)).exp()
}

/// 1 at 0, falling off smoothly to both sides.
fn bell(x: f32) -> f32 {
    (-x * x).exp()
}

/// From 0 to 1 without corners.
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn ease(from: f32, to: f32, amount: f32) -> f32 {
    from + (to - from) * amount.min(1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_is_hottest_and_the_island_stands_apart() {
        for phase in [0., 3., 50., 1000.] {
            let (core, island) = (heat((0., 0.), phase), heat((-0.7, -0.17), phase));
            let between = heat((-0.4, -0.1), phase);
            assert!(core > island && island > between, "at {phase}");
            assert!(heat((-1.5, -0.5), phase) < COLDEST);
        }
    }
}
