use std::time::{Duration, Instant};

use gpui_kit::{
    App, Bounds, Context, Entity, MouseMoveEvent, Pixels, Point, Rgba, Task, Window, canvas, div,
    fill, point, prelude::*, px, size,
};

use crate::{
    player::Playback,
    settings,
    theme::{self, Gradient},
};

/// Smooth for something this slow, at a fraction of the work of the display's full rate.
const FRAME: Duration = Duration::from_millis(33);
/// The distance between marks, and the sizes of the coldest and the hottest.
const PITCH: f32 = 10.;
const MIN_MARK: f32 = 1.5;
const MAX_MARK: f32 = 9.;
/// Where the marks begin to appear, to the right of the text, and over what distance.
const LEFT: f32 = 400.;
const FADE_IN: f32 = 110.;
/// Cooler marks than this are not worth drawing.
const COLDEST: f32 = 0.015;
/// How fast it flows while music plays, and otherwise.
const PLAYING: f32 = 1.;
const RESTING: f32 = 0.3;

/// Heat drifting through a grid of marks, which are squares where it is hot and melt into small
/// circles where it is not. It flows faster while music plays and warms up under the pointer.
pub struct Art {
    playback: Entity<Playback>,
    /// How far it has flowed, in seconds at full speed.
    phase: f32,
    speed: f32,
    /// Where the pointer is or last was, and how much warmth it gives.
    pointer: Point<Pixels>,
    warmth: f32,
    hovered: bool,
    last_frame: Instant,
    /// Set while the art is on screen, because drawing it asks for the next frame.
    next_frame: Task<()>,
}

impl Art {
    pub fn new(playback: Entity<Playback>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // It rests while the window is in the background, and goes on after.
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        Self {
            playback,
            phase: 0.,
            speed: RESTING,
            pointer: Point::default(),
            warmth: 0.,
            hovered: false,
            last_frame: Instant::now(),
            next_frame: Task::ready(()),
        }
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        // A long pause must not make it jump.
        let elapsed = self.last_frame.elapsed().min(FRAME * 3).as_secs_f32();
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

        self.next_frame = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FRAME).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        });
    }
}

impl Render for Art {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if window.is_window_active() && settings::get(cx).moving_art && !cx.reduce_motion() {
            self.advance(cx);
        }
        let field = Field {
            phase: self.phase,
            pointer: self.pointer,
            warmth: self.warmth,
            colors: theme::active(cx).art.clone(),
        };
        div()
            .id("home-art")
            .size_full()
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, _| {
                this.pointer = event.position;
            }))
            .on_hover(cx.listener(|this, hovered, _, _| this.hovered = *hovered))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| field.paint(bounds, window, cx),
                )
                .size_full(),
            )
    }
}

struct Field {
    phase: f32,
    pointer: Point<Pixels>,
    warmth: f32,
    colors: Gradient,
}

impl Field {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, _: &mut App) {
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let pointer = self.pointer - bounds.origin;
        let pointer = (f32::from(pointer.x), f32::from(pointer.y));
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
                let origin = bounds.origin + point(px(x - mark / 2.), px(y - mark / 2.));
                let bounds = Bounds::new(origin, size(px(mark), px(mark)));
                let radius = px(mark / 2. * roundness);
                let color = Rgba {
                    a: smooth(heat / 0.1),
                    ..self.colors.at(heat)
                };
                window.paint_quad(fill(bounds, color).corner_radii(radius));
            }
        }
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
