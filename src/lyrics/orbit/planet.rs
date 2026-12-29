//! The cover as a planet: wrapped around a ball that turns, lit from the upper left.

use std::{collections::VecDeque, f32::consts::PI, sync::Arc, sync::LazyLock};

use gpui_kit::{App, Hsla, Image, RenderImage, hsla};
use image::{Frame, RgbImage, RgbaImage, imageops::FilterType};

/// The planet's width in pixels, and how much of that is empty around it.
const SIZE: usize = 560;
const EDGE: f32 = 2.;
/// The size of the cover on it. It goes around twice, the second time mirrored so no seam shows. Has
/// to be a power of 2.
const COVER: usize = 512;
/// How much the planet's axis leans.
const LEAN: f32 = -0.22;
/// How bright the night side is.
const NIGHT: f32 = 0.1;
/// So many pictures are kept after they were shown, as they may still be on their way to the screen.
const KEPT: usize = 3;

/// What there is to know about a cover.
pub struct Surface {
    pixels: Vec<[u8; 3]>,
    /// Its strongest color, and another one, bright enough to glow.
    pub colors: [Hsla; 2],
}

impl Default for Surface {
    /// For songs without a cover: quiet bands, like those of a gas planet.
    fn default() -> Self {
        let band = |ix: usize| {
            let y = (ix / COVER) as f32 / COVER as f32;
            let light = 0.5 + 0.2 * (y * 21.).sin() + 0.12 * (y * 47. + 1.).sin();
            [0.62, 0.66, 0.9].map(|part| (part * light * 255.) as u8)
        };
        Self {
            pixels: (0..COVER * COVER).map(band).collect(),
            colors: [hsla(0.64, 0.7, 0.72, 1.), hsla(0.78, 0.6, 0.72, 1.)],
        }
    }
}

impl Surface {
    /// Takes a moment, so not on the interface's thread.
    pub fn new(cover: &Image) -> Option<Self> {
        let cover = image::load_from_memory(&cover.bytes).ok()?;
        let side = COVER as u32;
        let cover = cover.resize_exact(side, side, FilterType::Triangle);
        let cover = cover.to_rgb8();
        Some(Self {
            colors: colors(&cover),
            pixels: cover.pixels().map(|pixel| pixel.0).collect(),
        })
    }

    /// Draws the planet after it has turned this far, where 1 is all the way around.
    pub fn draw(&self, turned: f32) -> RenderImage {
        let glow = gpui_kit::Rgba::from(self.colors[0]);
        let glow = [glow.r, glow.g, glow.b].map(|part| (part * 255.) as u32);
        let around = COVER * 2;
        let offset = (turned.rem_euclid(1.) * (around * 256) as f32) as usize;
        let mut pixels = vec![0; SIZE * SIZE * 4];
        for (pixel, point) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(BALL.iter()) {
            if point.solid == 0 {
                continue;
            }
            let place = point.around as usize + offset;
            // Between the pixels of the cover, it is a bit of each. It would jerk otherwise.
            let across = (place & 255) as u32;
            let down = u32::from(point.down & 127) * 2;
            let row = usize::from(point.down >> 7);
            let next = (row + 1).min(COVER - 1);
            let left = (place >> 8) & (around - 1);
            let right = (left + 1) & (around - 1);
            // The second time around, it is mirrored.
            let left = if left < COVER {
                left
            } else {
                around - 1 - left
            };
            let right = if right < COVER {
                right
            } else {
                around - 1 - right
            };
            let (row, next) = (row * COVER, next * COVER);
            let a = self.pixels[row + left];
            let b = self.pixels[row + right];
            let c = self.pixels[next + left];
            let d = self.pixels[next + right];
            let (light, rim) = (u32::from(point.light), u32::from(point.rim));
            // Written out, as a loop takes much longer in builds without optimization.
            let mix = |a: u8, b: u8, c: u8, d: u8, glow: u32| {
                let above = u32::from(a) * (256 - across) + u32::from(b) * across;
                let below = u32::from(c) * (256 - across) + u32::from(d) * across;
                let color = (above >> 8) * (256 - down) + (below >> 8) * down;
                let lit = ((color >> 8) * light + glow * rim) >> 8;
                if lit > 255 { 255 } else { lit as u8 }
            };
            // GPUI wants blue first.
            pixel[2] = mix(a[0], b[0], c[0], d[0], glow[0]);
            pixel[1] = mix(a[1], b[1], c[1], d[1], glow[1]);
            pixel[0] = mix(a[2], b[2], c[2], d[2], glow[2]);
            pixel[3] = point.solid;
        }
        let side = SIZE as u32;
        let picture = RgbaImage::from_raw(side, side, pixels).expect("it has all pixels");
        RenderImage::new(vec![Frame::new(picture)])
    }
}

/// What a pixel of the planet shows, however far it has turned. Working that out takes much longer
/// than drawing.
#[derive(Clone, Copy, Default)]
struct Point {
    /// Where on the cover it is, in 256ths of a pixel to the right, and in 128ths down.
    around: u32,
    down: u16,
    /// How much light falls on it, and how much of the glow around the planet covers it.
    light: u16,
    rim: u16,
    solid: u8,
}

static BALL: LazyLock<Vec<Point>> = LazyLock::new(|| {
    let points = (0..SIZE * SIZE).map(|ix| {
        let place = |at: usize| (at as f32 + 0.5 - SIZE as f32 / 2.) / (SIZE as f32 / 2. - EDGE);
        point(place(ix % SIZE), place(ix / SIZE))
    });
    points.collect()
});

/// `x` and `y` go from -1 to 1, to the right and down.
fn point(x: f32, y: f32) -> Point {
    let out = x.hypot(y);
    let solid = ((1. - out) * (SIZE as f32 / 2. - EDGE) + 0.5).clamp(0., 1.);
    if solid == 0. {
        return Point::default();
    }
    let near = (1. - out * out).max(0.).sqrt();
    let day = (x * -0.5 + y * -0.52 + near * 0.69).max(0.);
    let rim = (1. - near).powi(3);
    let (sin, cos) = LEAN.sin_cos();
    let (x, y) = (x * cos + y * sin, y * cos - x * sin);
    let around = (x.atan2(near) / PI + 0.5) * COVER as f32;
    let down = (y.clamp(-1., 1.).asin() / PI + 0.5) * COVER as f32;
    let share = |part: f32| (part * 256.) as u16;
    Point {
        around: (around.max(0.) * 256.) as u32,
        down: (down * 128.).min((COVER * 128 - 1) as f32) as u16,
        light: share((NIGHT + 1.05 * day.powf(0.85)) * (1. - rim * 0.5)),
        rim: share(rim * (0.18 + 0.75 * day)),
        solid: (solid * 255.) as u8,
    }
}

/// The two hues there are most of, where strong colors count more.
fn colors(cover: &RgbImage) -> [Hsla; 2] {
    const HUES: usize = 24;
    let mut amounts = [0_f32; HUES];
    let mut strengths = [0_f32; HUES];
    for pixel in cover.pixels().step_by(7) {
        let [r, g, b] = pixel.0.map(|part| f32::from(part) / 255.);
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let strength = high - low;
        let color = Hsla::from(gpui_kit::Rgba { r, g, b, a: 1. });
        let hue = (color.h * HUES as f32) as usize % HUES;
        amounts[hue] += strength * strength;
        strengths[hue] += strength * strength * strength;
    }
    let most = |skip: Option<usize>| {
        let far = |hue: &usize| {
            skip.is_none_or(|other| {
                let apart = hue.abs_diff(other);
                apart.min(HUES - apart) >= 3
            })
        };
        let hues = (0..HUES).filter(far);
        hues.max_by(|a, b| amounts[*a].total_cmp(&amounts[*b]))
            .unwrap_or(0)
    };
    let first = most(None);
    // A cover without colors glows white.
    if amounts[first] < cover.pixels().len() as f32 / 7. * 0.002 {
        return [hsla(0.6, 0.12, 0.85, 1.), hsla(0.6, 0.05, 0.95, 1.)];
    }
    let second = most(Some(first));
    let second = if amounts[second] > amounts[first] * 0.05 {
        second
    } else {
        (first + 2) % HUES
    };
    [first, second].map(|hue| {
        let strength = strengths[hue] / amounts[hue].max(0.001);
        let hue = (hue as f32 + 0.5) / HUES as f32;
        hsla(hue, 0.6 + 0.35 * strength.min(1.), 0.68, 1.)
    })
}

/// The latest picture of the planet, and those that may still be needed.
#[derive(Default)]
pub struct Pictures(VecDeque<Arc<RenderImage>>);

impl Pictures {
    pub fn latest(&self) -> Option<&Arc<RenderImage>> {
        self.0.back()
    }

    pub fn add(&mut self, picture: RenderImage, cx: &mut App) {
        self.0.push_back(Arc::new(picture));
        while self.0.len() > KEPT {
            self.0
                .pop_front()
                .into_iter()
                .for_each(|old| cx.drop_image(old, None));
        }
    }

    pub fn release(&mut self, cx: &mut App) {
        self.0.drain(..).for_each(|old| cx.drop_image(old, None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bright(picture: &RenderImage, x: usize, y: usize) -> (u32, u8) {
        let bytes = picture.as_bytes(0).unwrap();
        let pixel = &bytes[(y * SIZE + x) * 4..][..4];
        (
            pixel[..3].iter().map(|part| u32::from(*part)).sum(),
            pixel[3],
        )
    }

    #[test]
    fn it_is_round_and_lit_from_the_upper_left() {
        let surface = Surface {
            pixels: vec![[200; 3]; COVER * COVER],
            ..Default::default()
        };
        let picture = surface.draw(0.3);
        let at = |x: f32, y: f32| {
            let place = |at: f32| (at * SIZE as f32) as usize;
            bright(&picture, place(x), place(y))
        };
        assert_eq!(at(0.02, 0.02).1, 0);
        assert_eq!(at(0.5, 0.5).1, 255);
        assert!(at(0.3, 0.3).0 > at(0.5, 0.5).0);
        assert!(at(0.5, 0.5).0 > at(0.75, 0.75).0 * 2);
    }

    #[test]
    fn it_shows_the_whole_cover_in_front_and_looks_the_same_after_a_turn() {
        let left = point(-0.97, 0.);
        let right = point(0.97, 0.);
        assert!(left.around < 60 * 256 && right.around > (COVER as u32 - 60) * 256);
        let surface = Surface::default();
        let same = [0., 1.].map(|turned| surface.draw(turned).as_bytes(0).unwrap().to_vec());
        assert!(same[0] == same[1]);
    }

    #[test]
    fn it_glows_in_the_colors_of_the_cover() {
        let cover = RgbImage::from_fn(70, 70, |x, _| {
            image::Rgb(if x < 50 { [210, 40, 30] } else { [30, 60, 200] })
        });
        let [first, second] = colors(&cover);
        assert!(first.h < 0.08 && (0.55..0.7).contains(&second.h));
        let gray = colors(&RgbImage::from_pixel(70, 70, image::Rgb([90; 3])));
        assert!(gray[0].s < 0.2);
    }
}
