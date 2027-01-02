//! The colors that stand out on a cover, made into gradients for the seek bar and the art.

use std::f32::consts::TAU;

use image::imageops::FilterType;

use crate::theme::{Appearance, Gradient};

/// Small is enough to find the colors, and it is quick to go through.
const SIZE: u32 = 48;
/// How colorful a pixel has to be to count. Below that it looks gray.
const GRAY: f32 = 0.035;
/// How much of it all has to be colorful, or the cover counts as black and white.
const LEAST_COLOR: f32 = 0.003;
const MOST_COLORS: usize = 3;
/// How much of the color on the cover each has to make up.
const LEAST_SHARE: f32 = 0.05;
/// Hues are looked at in this many steps. Those next to each other count as one color.
const STEPS: usize = 24;
/// How many colors the art gets, as in the themes.
const ART_COLORS: usize = 9;

/// Oklab, where the same distance looks equally far everywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Lab {
    l: f32,
    a: f32,
    b: f32,
}

/// The main colors of a cover in the order of the rainbow, and how much of each there is. None if it
/// is black and white.
#[derive(Debug, PartialEq)]
pub struct CoverColors(Vec<(Lab, f32)>);

impl CoverColors {
    /// Takes a moment, so not on the interface's thread.
    pub fn new(cover: &[u8]) -> Option<Self> {
        let cover = image::load_from_memory(cover).ok()?;
        let small = cover.resize_exact(SIZE, SIZE, FilterType::Triangle);
        let pixels = small.to_rgb8();
        Some(Self::find(pixels.pixels().map(|pixel| Lab::from(pixel.0))))
    }

    fn find(pixels: impl ExactSizeIterator<Item = Lab>) -> Self {
        let count = pixels.len().max(1) as f32;
        // For each hue, the colors added up and how much they weigh.
        let mut hues = [(Lab::default(), 0.); STEPS];
        for color in pixels {
            let weight = (color.chroma() - GRAY).max(0.);
            let (sum, total) = &mut hues[color.step()];
            *sum = sum.plus(color, weight);
            *total += weight;
        }
        let all: f32 = hues.iter().map(|(_, weight)| weight).sum();
        let mut found: Vec<(Lab, f32)> = Vec::new();
        if all / count < LEAST_COLOR {
            return Self(Vec::new());
        }
        while found.len() < MOST_COLORS {
            let around = |step: usize| [STEPS - 1, 0, 1].map(|ix| (step + ix) % STEPS);
            let weigh = |step: usize| around(step).map(|ix| hues[ix].1).iter().sum::<f32>();
            let strongest = (0..STEPS).max_by(|a, b| weigh(*a).total_cmp(&weigh(*b)));
            let Some(step) = strongest.filter(|step| weigh(*step) >= all * LEAST_SHARE) else {
                break;
            };
            let weight = weigh(step);
            let parts = around(step).map(|ix| hues[ix].0);
            let sum = parts
                .into_iter()
                .fold(Lab::default(), |sum, part| sum.plus(part, 1.));
            found.push((Lab::default().plus(sum, 1. / weight), weight));
            // What is close to it would look like the same color again.
            for ix in around(step) {
                hues[ix] = Default::default();
            }
        }
        Self(in_order(found))
    }

    /// From the start of the song to where it is, light or dark enough to stand out from the player
    /// bar.
    pub fn seek_bar(&self, appearance: Appearance) -> Gradient {
        let (darkest, lightest) = match appearance {
            Appearance::Dark => (0.66, 0.84),
            Appearance::Light => (0.46, 0.62),
        };
        let fit = |color: Lab| Lab {
            l: color.l.clamp(darkest, lightest),
            ..color.vivid()
        };
        let shades = |color: Lab| [darkest, lightest].map(|l| Lab { l, ..color });
        let colors = match self.0[..] {
            [] => shades(Lab::default()).to_vec(),
            [(only, _)] => shades(fit(only)).to_vec(),
            _ => {
                let fitted: Vec<_> = self.0.iter().map(|(color, _)| fit(*color)).collect();
                let mut colors = vec![fitted[0]];
                for pair in fitted.windows(2) {
                    // Mixed here, or it would be darker than both.
                    colors.extend([pair[0].toward(pair[1], 0.5), pair[1]]);
                }
                colors
            }
        };
        Gradient::new(colors.into_iter().map(Lab::to_rgb))
    }

    /// From cold to hot. It begins close to the background and stands out more and more, or the art
    /// would lose its depth.
    pub fn art(&self, appearance: Appearance) -> Gradient {
        let (cold, hot) = match appearance {
            Appearance::Dark => (0.16, 0.9),
            Appearance::Light => (0.93, 0.55),
        };
        let mut colors = self.0.clone();
        colors.sort_by(|(a, _), (b, _)| a.l.total_cmp(&b.l));
        if appearance == Appearance::Light {
            colors.reverse();
        }
        // Each gets as much room as it has on the cover, and is purest in the middle of that.
        let all: f32 = colors.iter().map(|(_, weight)| weight).sum();
        let mut end = 0.;
        let places: Vec<_> = colors
            .iter()
            .map(|(color, weight)| {
                let middle = end + weight / all / 2.;
                end += weight / all;
                (middle, color.vivid())
            })
            .collect();
        let at = |heat: f32| {
            let next = places.partition_point(|(place, _)| *place < heat);
            match (next.checked_sub(1).map(|ix| places[ix]), places.get(next)) {
                (Some((from, color)), Some((to, other))) => {
                    color.toward(*other, (heat - from) / (to - from))
                }
                (Some((_, color)), None) | (None, Some(&(_, color))) => color,
                (None, None) => Lab::default(),
            }
        };
        Gradient::new((0..ART_COLORS).map(|ix| {
            let heat = ix as f32 / (ART_COLORS - 1) as f32;
            let l = cold + (hot - cold) * heat;
            Lab { l, ..at(heat) }.to_rgb()
        }))
    }
}

/// Puts colors next to each other that go well together, beginning with the stronger end.
fn in_order(mut colors: Vec<(Lab, f32)>) -> Vec<(Lab, f32)> {
    if colors.len() > 1 {
        colors.sort_by(|(a, _), (b, _)| a.hue().total_cmp(&b.hue()));
        // Hues go around. The widest gap is where the gradient does not have to go.
        let count = colors.len();
        let gap = |ix: usize| {
            let before = colors[(ix + count - 1) % count].0.hue();
            (colors[ix].0.hue() - before).rem_euclid(TAU)
        };
        let first = (0..count).max_by(|a, b| gap(*a).total_cmp(&gap(*b)));
        colors.rotate_left(first.unwrap_or(0));
        if colors[count - 1].1 > colors[0].1 {
            colors.reverse();
        }
    }
    colors
}

impl Lab {
    fn chroma(self) -> f32 {
        self.a.hypot(self.b)
    }

    /// From 0 to a full turn.
    fn hue(self) -> f32 {
        self.b.atan2(self.a).rem_euclid(TAU)
    }

    fn step(self) -> usize {
        (self.hue() / TAU * STEPS as f32) as usize % STEPS
    }

    fn plus(self, other: Self, amount: f32) -> Self {
        Self {
            l: self.l + other.l * amount,
            a: self.a + other.a * amount,
            b: self.b + other.b * amount,
        }
    }

    /// This color with `amount` (0 to 1) of another one in it.
    fn toward(self, other: Self, amount: f32) -> Self {
        Self::default().plus(self, 1. - amount).plus(other, amount)
    }

    /// Neither pale nor glaring.
    fn vivid(self) -> Self {
        let chroma = self.chroma().max(0.001);
        let strength = chroma.clamp(0.1, 0.2) / chroma;
        Self {
            l: self.l,
            a: self.a * strength,
            b: self.b * strength,
        }
    }

    /// Less colorful if a screen cannot show it.
    fn to_rgb(self) -> u32 {
        let mut color = self;
        for _ in 0..40 {
            if color
                .linear()
                .iter()
                .all(|part| (-0.001..=1.001).contains(part))
            {
                break;
            }
            color.a *= 0.95;
            color.b *= 0.95;
        }
        color.linear().into_iter().fold(0, |rgb, part| {
            let part = part.clamp(0., 1.);
            let part = if part <= 0.003_130_8 {
                part * 12.92
            } else {
                1.055 * part.powf(1. / 2.4) - 0.055
            };
            rgb << 8 | (part * 255.).round() as u32
        })
    }

    /// Red, green and blue, as amounts of light.
    fn linear(self) -> [f32; 3] {
        let Self { l, a, b } = self;
        let long = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let medium = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let short = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        [
            4.076_741_7 * long - 3.307_711_6 * medium + 0.230_969_94 * short,
            -1.268_438 * long + 2.609_757_4 * medium - 0.341_319_4 * short,
            -0.004_196_086_3 * long - 0.703_418_6 * medium + 1.707_614_7 * short,
        ]
    }
}

impl From<[u8; 3]> for Lab {
    fn from(rgb: [u8; 3]) -> Self {
        let [r, g, b] = rgb.map(|part| {
            let part = f32::from(part) / 255.;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        let long = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let medium = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let short = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        Self {
            l: 0.210_454_26 * long + 0.793_617_8 * medium - 0.004_072_047 * short,
            a: 1.977_998_5 * long - 2.428_592_2 * medium + 0.450_593_7 * short,
            b: 0.025_904_037 * long + 0.782_771_77 * medium - 0.808_675_77 * short,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cover with this many pixels of each color.
    fn colors(parts: &[([u8; 3], usize)]) -> CoverColors {
        let pixels: Vec<_> = parts
            .iter()
            .flat_map(|(rgb, count)| std::iter::repeat_n(Lab::from(*rgb), *count))
            .collect();
        CoverColors::find(pixels.into_iter())
    }

    #[test]
    fn colors_survive_the_way_there_and_back() {
        for rgb in [[0, 0, 0], [255, 255, 255], [18, 52, 86], [255, 0, 0]] {
            let [r, g, b] = rgb.map(u32::from);
            assert_eq!(Lab::from(rgb).to_rgb(), r << 16 | g << 8 | b);
        }
    }

    #[test]
    fn a_small_bright_part_counts_more_than_a_gray_background() {
        let found = colors(&[([20, 20, 22], 900), ([230, 40, 40], 100)]);
        assert_eq!(found.0.len(), 1);
        assert_eq!(found.0[0].0.step(), Lab::from([230, 40, 40]).step());
    }

    #[test]
    fn the_strongest_color_comes_first() {
        let [red, blue] = [[230, 40, 40], [40, 80, 230]];
        for (strong, weak) in [(red, blue), (blue, red)] {
            let found = colors(&[(strong, 700), (weak, 300)]);
            assert_eq!(found.0.len(), 2);
            assert_eq!(found.0[0].0.step(), Lab::from(strong).step());
        }
    }

    #[test]
    fn colors_that_flow_into_each_other_keep_both_ends() {
        let [pink, blue] = [[255, 50, 160], [40, 90, 255]];
        let pixels: Vec<_> = (0..=100)
            .map(|ix| {
                let mix =
                    |ix: usize, share: i32| (pink[ix] + (blue[ix] - pink[ix]) * share / 100) as u8;
                Lab::from([0, 1, 2].map(|part| mix(part, ix)))
            })
            .collect();
        let found = CoverColors::find(pixels.into_iter()).0;
        let apart = (found[0].0.hue() - found[found.len() - 1].0.hue()).abs();
        assert!(apart.min(TAU - apart) > TAU / 8., "{found:?}");
    }

    #[test]
    fn specks_and_shades_of_one_color_are_left_out() {
        let found = colors(&[
            ([40, 80, 230], 500),
            ([20, 40, 120], 480),
            ([40, 220, 60], 10),
        ]);
        assert_eq!(found.0.len(), 1);
    }

    #[test]
    fn black_and_white_covers_stay_gray() {
        for cover in [
            colors(&[([0, 0, 0], 500), ([255, 255, 255], 500)]),
            colors(&[([90, 88, 86], 1000)]),
        ] {
            assert_eq!(cover, CoverColors(Vec::new()));
            for gradient in [CoverColors::seek_bar, CoverColors::art] {
                let middle = gradient(&cover, Appearance::Dark).at(0.5);
                assert!((middle.r - middle.b).abs() < 0.01);
            }
        }
    }

    #[test]
    fn every_cover_stands_out_from_the_player_bar() {
        let covers = [
            colors(&[([2, 2, 30], 1000)]),
            colors(&[([255, 255, 190], 1000)]),
            colors(&[([250, 220, 0], 500), ([0, 0, 90], 500)]),
            colors(&[([255, 255, 255], 1000)]),
        ];
        for (name, palette) in crate::theme::built_in() {
            let light = |rgb: gpui_kit::Rgba| {
                let part = |part: f32| (part * 255.).round() as u8;
                Lab::from([part(rgb.r), part(rgb.g), part(rgb.b)]).l
            };
            let behind = light(palette.surface.into());
            for cover in &covers {
                let gradient = cover.seek_bar(palette.appearance);
                for place in 0..=10 {
                    let shown = light(gradient.at(place as f32 / 10.));
                    assert!((shown - behind).abs() > 0.25, "{name}: {cover:?}");
                }
            }
        }
    }

    #[test]
    fn a_small_color_does_not_take_over_the_art() {
        let (teal, red) = ([20, 110, 140], [230, 60, 50]);
        let art = colors(&[(teal, 900), (red, 100)]).art(Appearance::Dark);
        let middle = art.at(0.5);
        assert!(middle.b > middle.r, "{middle:?}");
    }

    #[test]
    fn the_art_stands_out_more_the_hotter_it_is() {
        let light = |rgb: gpui_kit::Rgba| {
            Lab::from([rgb.r, rgb.g, rgb.b].map(|part| (part * 255.).round() as u8)).l
        };
        let covers = [
            colors(&[([250, 220, 0], 500), ([0, 0, 90], 500)]),
            colors(&[([230, 40, 40], 1000)]),
            colors(&[([255, 255, 255], 1000)]),
        ];
        for cover in &covers {
            for (appearance, sign) in [(Appearance::Dark, 1.), (Appearance::Light, -1.)] {
                let art = cover.art(appearance);
                let lights: Vec<_> = (0..9).map(|ix| light(art.at(ix as f32 / 8.))).collect();
                assert!(
                    lights
                        .windows(2)
                        .all(|pair| (pair[1] - pair[0]) * sign > 0.)
                );
            }
        }
    }

    #[test]
    fn what_is_no_picture_has_no_colors() {
        assert_eq!(CoverColors::new(b"no picture"), None);
    }
}
