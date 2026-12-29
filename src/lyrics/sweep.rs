//! The light that runs over a line while it is sung.
//!
//! It moves by the pixel and not by the letter: the lit text is drawn over the dim one in thin
//! slices, each a little less lit than the one before.

use gpui_kit::{
    App, Bounds, ContentMask, Hsla, IntoElement, Pixels, SharedString, Styled, TextAlign, TextRun,
    Window, canvas, point, px, size,
};

use super::motion::smooth;
use crate::spotify::Sung;

/// How long a spot takes to light up, in seconds.
pub const FADE: f32 = 0.3;
/// How many shades there are between dim and lit.
const SHADES: f32 = 28.;
/// Letters may reach a little out of their row at the sides.
const OVERHANG: f32 = 6.;

/// Lights `text` as far as it is sung at `position`. Belongs right over the same text, with the same
/// size and style. `color` is that of the light.
pub fn sweep(
    text: SharedString,
    sung: Vec<Sung>,
    position: f32,
    letters: Pixels,
    line_height: Pixels,
    color: Hsla,
) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| {
        let font = window.text_style().font();
        let shape = |color, window: &Window| {
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let width = Some(bounds.size.width);
            let shaped =
                window
                    .text_system()
                    .shape_text(text.clone(), letters, &[run], width, None);
            shaped.ok()?.into_iter().next()
        };
        let Some(line) = shape(color, window) else {
            return;
        };
        let scale = window.scale_factor();
        // Slices must not share a pixel, or it would be lit twice.
        let snap = |x: Pixels| px((f32::from(x) * scale).round() / scale);
        let place = |byte: usize| {
            let place = line.position_for_index(byte, line_height)?;
            let row = (place.y / line_height).round() as usize;
            Some((row, f32::from(place.x)))
        };
        for (row, curve) in rows(&text, &sung, place) {
            let top = bounds.top() + line_height * row as f32;
            for (from, to, light) in slices(&curve, position) {
                let color = color.opacity(light);
                let Some(line) = shape(color, window) else {
                    continue;
                };
                let left = snap(bounds.left() + px(from));
                let right = snap(bounds.left() + px(to));
                let slice = Bounds::new(point(left, top), size(right - left, line_height));
                let mask = ContentMask { bounds: slice };
                window.with_content_mask(Some(mask), |window| {
                    let origin = bounds.origin;
                    let align = TextAlign::Left;
                    if let Err(error) = line.paint(origin, line_height, align, None, window, cx) {
                        log::warn!("Could not draw the lyrics: {error}");
                    }
                });
            }
        }
    };
    canvas(|_, _, _| {}, paint).absolute().inset_0()
}

/// When each place in a row is sung, for all rows. `place` says in which row a letter is and where.
/// For the first letter of a row, that is the end of the row before.
fn rows(
    text: &str,
    sung: &[Sung],
    place: impl Fn(usize) -> Option<(usize, f32)>,
) -> Vec<(usize, Curve)> {
    let start_of = |byte: usize| {
        let here = place(byte)?;
        let letter = text[byte..].chars().next()?;
        let after = place(byte + letter.len_utf8())?;
        Some(if after.0 > here.0 {
            (after.0, 0.)
        } else {
            here
        })
    };
    let mut rows: Vec<(usize, Vec<(f32, f32)>)> = Vec::new();
    let mut add = |(row, x): (usize, f32), time: f32| match rows.last_mut() {
        Some((last, points)) if *last == row => points.push((x, time)),
        _ => rows.push((row, vec![(x, time)])),
    };
    for part in sung {
        let (Some(from), Some(to)) = (start_of(part.bytes.start), place(part.bytes.end)) else {
            continue;
        };
        add(from, part.start);
        if from.0 != to.0 {
            // It goes on in the next row.
            let length = part.bytes.len() as f32;
            let mut row = from.0;
            for (at, _) in text[part.bytes.clone()].char_indices().skip(1) {
                let byte = part.bytes.start + at;
                let (Some(end), Some(start)) = (place(byte), start_of(byte)) else {
                    continue;
                };
                if start.0 != row {
                    let time = part.start + (part.end - part.start) * at as f32 / length;
                    add(end, time);
                    add(start, time);
                    row = start.0;
                }
            }
        }
        add(to, part.end);
    }
    rows.into_iter()
        .map(|(row, points)| (row, Curve::new(&points)))
        .collect()
}

/// Where the row is how lit, from left to right, without the parts that are still dim.
fn slices(curve: &Curve, position: f32) -> Vec<(f32, f32, f32)> {
    let light = |x: f32| {
        let light = smooth((position - curve.at(x)) / FADE + 0.5);
        (light * SHADES).round() / SHADES
    };
    let (start, end) = curve.ends();
    let mut slices: Vec<(f32, f32, f32)> = Vec::new();
    let steps = (end - start).ceil().max(1.) as usize;
    for step in 0..steps {
        let from = start + step as f32;
        let light = light((from + 0.5).min(end));
        if light == 0. {
            break;
        }
        match slices.last_mut() {
            Some((_, to, same)) if *same == light => *to = from + 1.,
            _ => slices.push((from, from + 1., light)),
        }
    }
    if let Some(first) = slices.first_mut() {
        first.0 -= OVERHANG;
    }
    if let Some(last) = slices.last_mut()
        && last.1 >= end
    {
        last.1 += OVERHANG;
    }
    slices
}

/// Says when the light gets to each place. It passes through all given points without sudden changes
/// of speed, and never turns back.
pub struct Curve(Vec<Knot>);

struct Knot {
    x: f32,
    time: f32,
    /// Seconds per pixel.
    slope: f32,
}

impl Curve {
    pub fn new(points: &[(f32, f32)]) -> Self {
        let mut knots: Vec<Knot> = Vec::new();
        for &(x, time) in points {
            let time = knots.last().map_or(time, |last| last.time.max(time));
            match knots.last() {
                Some(last) if x - last.x < 0.5 => {}
                _ => knots.push(Knot { x, time, slope: 0. }),
            }
        }
        let slopes: Vec<f32> = knots
            .windows(2)
            .map(|pair| (pair[1].time - pair[0].time) / (pair[1].x - pair[0].x))
            .collect();
        let last = knots.len().saturating_sub(1);
        for (ix, knot) in knots.iter_mut().enumerate() {
            knot.slope = match (
                ix.checked_sub(1).and_then(|ix| slopes.get(ix)),
                slopes.get(ix),
            ) {
                // The harmonic mean keeps the curve from overshooting.
                (Some(a), Some(b)) if a * b > 0. && ix < last => 2. * a * b / (a + b),
                (None, Some(only)) | (Some(only), None) => *only,
                _ => 0.,
            };
        }
        Self(knots)
    }

    /// How far the light has come at this time.
    pub fn place(&self, time: f32) -> f32 {
        let (mut from, mut to) = self.ends();
        for _ in 0..16 {
            let middle = (from + to) / 2.;
            if self.at(middle) < time {
                from = middle;
            } else {
                to = middle;
            }
        }
        (from + to) / 2.
    }

    pub fn ends(&self) -> (f32, f32) {
        let at = |knot: Option<&Knot>| knot.map_or(0., |knot| knot.x);
        (at(self.0.first()), at(self.0.last()))
    }

    pub fn at(&self, x: f32) -> f32 {
        let next = self.0.partition_point(|knot| knot.x <= x);
        let (Some(a), Some(b)) = (
            next.checked_sub(1).and_then(|ix| self.0.get(ix)),
            self.0.get(next),
        ) else {
            let nearest = if next == 0 {
                self.0.first()
            } else {
                self.0.last()
            };
            return nearest.map_or(0., |knot| knot.time);
        };
        let width = b.x - a.x;
        let t = (x - a.x) / width;
        let (t2, t3) = (t * t, t * t * t);
        a.time * (2. * t3 - 3. * t2 + 1.)
            + a.slope * width * (t3 - 2. * t2 + t)
            + b.time * (3. * t2 - 2. * t3)
            + b.slope * width * (t3 - t2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two words with a pause between them, the second one held.
    fn curve() -> Curve {
        Curve::new(&[(0., 1.), (50., 1.3), (60., 1.8), (120., 4.)])
    }

    #[test]
    fn the_light_never_turns_back_and_is_in_time_for_each_word() {
        let curve = curve();
        let times: Vec<f32> = (0..=240).map(|step| curve.at(step as f32 / 2.)).collect();
        assert!(times.windows(2).all(|pair| pair[1] >= pair[0]));
        for (x, time) in [(0., 1.), (50., 1.3), (60., 1.8), (120., 4.)] {
            assert!((curve.at(x) - time).abs() < 0.001);
        }
    }

    /// Letters are 10 wide, and rows wrap after `wrap` bytes.
    fn ends(text: &str, sung: &[Sung], wrap: usize) -> Vec<(usize, (f32, f32))> {
        let place = |byte: usize| {
            let row = byte.saturating_sub(1) / wrap;
            Some((row, (byte - row * wrap) as f32 * 10.))
        };
        let rows = rows(text, sung, place).into_iter();
        rows.map(|(row, curve)| (row, curve.ends())).collect()
    }

    #[test]
    fn every_row_is_lit_from_its_first_letter_to_its_last() {
        let part = |bytes, start| Sung {
            bytes,
            start,
            end: start + 1.,
        };
        let sung = [part(0..3, 0.), part(4..7, 1.), part(8..10, 2.)];
        assert_eq!(
            ends("one two on", &sung, 4),
            [(0, (0., 30.)), (1, (0., 30.)), (2, (0., 20.))]
        );
        // A word that is too long for a row.
        assert_eq!(
            ends("abcdefghi", &[part(0..9, 0.)], 3),
            [(0, (0., 30.)), (1, (0., 30.)), (2, (0., 30.))]
        );
    }

    #[test]
    fn its_speed_changes_gradually() {
        let curve = curve();
        let speed = |x: f32| (curve.at(x + 0.05) - curve.at(x - 0.05)) / 0.1;
        for x in [50., 60.] {
            assert!((speed(x + 0.2) - speed(x - 0.2)).abs() < 0.01);
        }
    }

    #[test]
    fn slices_touch_and_get_dimmer_to_the_right() {
        assert!(slices(&curve(), 0.).is_empty());
        let middle = slices(&curve(), 1.2);
        assert!(middle.len() > 10);
        for pair in middle.windows(2) {
            assert!(pair[0].1 == pair[1].0 && pair[0].2 > pair[1].2);
        }
        let done = slices(&curve(), 9.);
        assert_eq!(done, [(-OVERHANG, 120. + OVERHANG, 1.)]);
        assert!(slices(&Curve::new(&[]), 1.).len() <= 1);
    }

    #[test]
    fn each_frame_changes_only_a_little() {
        let curve = curve();
        let light = |x: f32, at: f32| {
            let slice = slices(&curve, at)
                .into_iter()
                .find(|(from, to, _)| (*from..*to).contains(&x));
            slice.map_or(0., |(_, _, light)| light)
        };
        for frame in 0..300 {
            let at = 0.8 + frame as f32 / 60.;
            for x in [10., 55., 90.] {
                assert!((light(x, at + 1. / 60.) - light(x, at)).abs() < 0.15);
            }
        }
    }
}
