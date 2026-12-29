//! Light in the colors of the cover, slowly swirling behind the lyrics.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Bounds, Corners, Hsla, Pixels, RenderImage, canvas, div, hsla,
    linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use image::{
    Frame, RgbaImage,
    imageops::{self, FilterType},
};

/// Small is enough for something this blurred, and it is quick to make.
const SIZE: u32 = 96;
const BLUR: f32 = 9.;
const SATURATION: f32 = 1.9;
/// How bright it may be on average, and at most. White text has to stay easy to read.
const BRIGHTNESS: f32 = 0.28;
const BRIGHTEST: f32 = 0.42;
/// How long the colors of the next cover take to come in.
const CHANGE: Duration = Duration::from_millis(1200);

/// The blurred cover, turned a different way each time so the copies mix into new colors.
pub struct Light([Arc<RenderImage>; 3]);

impl Light {
    /// Takes a moment, so not on the interface's thread.
    pub fn new(cover: &[u8]) -> Option<Self> {
        let cover = image::load_from_memory(cover).ok()?;
        let small = cover.resize_exact(SIZE, SIZE, FilterType::Triangle);
        let mut light = imageops::blur(&small.to_rgba8(), BLUR);
        tone(&mut light);
        // GPUI wants blue first.
        for pixel in light.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        let turned = [imageops::rotate90(&light), imageops::rotate180(&light)];
        let [second, third] = turned;
        let render = |image| Arc::new(RenderImage::new(vec![Frame::new(image)]));
        Some(Self([render(light), render(second), render(third)]))
    }

    fn release(self, cx: &mut App) {
        for image in self.0 {
            cx.drop_image(image, None);
        }
    }
}

/// Makes the colors stronger, and dark enough to write on.
fn tone(image: &mut RgbaImage) {
    let brightness = |[r, g, b]: [f32; 3]| 0.299 * r + 0.587 * g + 0.114 * b;
    let read = |pixel: &image::Rgba<u8>| [0, 1, 2].map(|ix| f32::from(pixel.0[ix]) / 255.);
    let total: f32 = image.pixels().map(|pixel| brightness(read(pixel))).sum();
    let average = total / (image.width() * image.height()) as f32;
    let dim = (BRIGHTNESS / average.max(0.001)).min(1.);
    for pixel in image.pixels_mut() {
        let color = read(pixel);
        let gray = brightness(color);
        let limit = dim.min(BRIGHTEST / gray.max(0.001));
        for (channel, value) in pixel.0.iter_mut().zip(color) {
            let strong = (gray + (value - gray) * SATURATION) * limit;
            *channel = (strong.clamp(0., 1.) * 255.).round() as u8;
        }
    }
}

#[derive(Default)]
pub struct Backdrop {
    light: Option<Light>,
    /// Still there until the new one has come in.
    before: Option<Light>,
    changed: Option<Instant>,
}

impl Backdrop {
    pub fn change(&mut self, light: Option<Light>, cx: &mut App) {
        if let Some(before) = std::mem::replace(&mut self.before, self.light.take()) {
            before.release(cx);
        }
        self.light = light;
        self.changed = Some(Instant::now());
    }

    pub fn is_changing(&self) -> bool {
        self.changed.is_some_and(|since| since.elapsed() < CHANGE)
    }

    pub fn release(&mut self, cx: &mut App) {
        for light in [self.light.take(), self.before.take()]
            .into_iter()
            .flatten()
        {
            light.release(cx);
        }
    }

    /// `phase` is how far it has swirled, in seconds.
    pub fn render(&self, phase: f32) -> impl IntoElement + use<> {
        let shown = self.changed.map_or(1., |since| {
            super::motion::smooth(since.elapsed().as_secs_f32() / CHANGE.as_secs_f32())
        });
        let mut layers: Vec<AnyElement> = Vec::new();
        if shown < 1.
            && let Some(before) = &self.before
        {
            layers.extend(swirl(before, phase, 1.));
        }
        if let Some(light) = &self.light {
            layers.extend(swirl(light, phase, shown));
        }
        let shade = |opacity: f32| -> Hsla { hsla(0., 0., 0., opacity) };
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(hsla(240. / 360., 0.06, 0.07, 1.))
            .children(layers)
            // Darker toward the player, so the two belong together.
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(shade(0.05), 0.),
                linear_color_stop(shade(0.4), 1.),
            )))
    }
}

/// Three copies that drift at their own pace. `shown` goes from 0 to 1.
fn swirl(light: &Light, phase: f32, shown: f32) -> impl Iterator<Item = AnyElement> + use<> {
    let opacities = [1., 0.55, 0.45];
    let images = light.0.clone();
    images
        .into_iter()
        .zip(opacities)
        .enumerate()
        .map(move |(ix, (image, opacity))| {
            let paint =
                move |bounds: Bounds<Pixels>, _, window: &mut gpui_kit::Window, _: &mut App| {
                    let place = place(bounds, phase, ix);
                    let square = Corners::default();
                    if let Err(error) = window.paint_image(place, place, square, image, 0, false) {
                        log::warn!("Could not draw the backdrop: {error}");
                    }
                };
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .opacity(opacity * shown)
                .child(canvas(|_, _, _| {}, paint).size_full())
                .into_any_element()
        })
}

/// Where the copy is now. It always covers all of `bounds`.
fn place(bounds: Bounds<Pixels>, phase: f32, copy: usize) -> Bounds<Pixels> {
    let pace = [0.11, 0.17, 0.23][copy];
    let start = copy as f32 * 2.1;
    let turn = phase * pace + start;
    let side = f32::from(bounds.size.width.max(bounds.size.height));
    let scale = 1.7 + 0.15 * (turn * 0.7).sin();
    let drift = point(
        px(side * 0.2 * (turn * 1.3).sin()),
        px(side * 0.2 * turn.cos()),
    );
    let extent = px(side * scale);
    Bounds::centered_at(bounds.center() + drift, size(extent, extent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_white_cover_becomes_dark_enough_to_write_on() {
        let mut white = RgbaImage::from_pixel(4, 4, image::Rgba([255; 4]));
        tone(&mut white);
        assert!(
            white
                .pixels()
                .all(|pixel| pixel.0[0] <= 72 && pixel.0[3] == 255)
        );
        let mut black = RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
        tone(&mut black);
        assert!(black.pixels().all(|pixel| pixel.0 == [0, 0, 0, 255]));
    }

    #[test]
    fn no_edge_ever_shows() {
        for (width, height) in [(1200., 700.), (600., 900.), (2400., 600.)] {
            let view = Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
            for step in 0..2000 {
                for copy in 0..3 {
                    let place = place(view, step as f32 * 0.5, copy);
                    assert!(place.left() < view.left() && place.right() > view.right());
                    assert!(place.top() < view.top() && place.bottom() > view.bottom());
                }
            }
        }
    }
}
