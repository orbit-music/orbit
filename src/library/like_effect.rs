//! What a heart does when a song is liked, and when that is taken back.

use std::time::Duration;

use gpui_kit::{
    App, Hsla, Transformation, canvas,
    component::{ActiveTheme, Icon},
    deferred, div, point,
    prelude::*,
    px, radians, size,
};

use crate::ui::Glyph;

/// The longest of them.
pub const LONGEST: Duration = Duration::from_millis(1100);
/// How long each takes, in seconds.
const LIKING: f32 = 1.1;
const BREAKING: f32 = 0.95;

/// The heart is gone for this long before it pops.
const POP_AT: f32 = 0.05;
/// How fast it settles, and how fast it swings around its size meanwhile.
const SETTLE: f32 = 10.;
const SWING: f32 = 19.;

/// The broken heart trembles until it cracks, and falls a little later.
const CRACK_AT: f32 = 0.12;
const FALL_AT: f32 = 0.3;
/// How fast the halves go up first, and what pulls them down.
const HOP: f32 = 30.;
const GRAVITY: f32 = 230.;
/// The empty heart comes back then.
const EMPTY_AT: f32 = 0.6;

/// A small heart that floats up and out in one smooth curve.
struct Floating {
    /// When it sets off and how long it takes, in seconds.
    after: f32,
    lasts: f32,
    /// How far it gets to the side and up.
    aside: f32,
    up: f32,
    /// Compared to the heart it comes from.
    size: f32,
    /// How far it leans, which stays the same all the way.
    lean: f32,
}

/// One to each side. They differ a little, or they would look like a machine made them.
const FLOATING: [Floating; 2] = [
    Floating {
        after: 0.1,
        lasts: 0.85,
        aside: -18.,
        up: 36.,
        size: 0.7,
        lean: -0.28,
    },
    Floating {
        after: 0.2,
        lasts: 0.9,
        aside: 16.,
        up: 46.,
        size: 0.55,
        lean: 0.22,
    },
];

/// The person changed their mind about a song a moment ago.
#[derive(Clone, Copy)]
pub struct LikeEffect {
    pub liked: bool,
    pub elapsed: Duration,
}

impl LikeEffect {
    pub fn is_over(self) -> bool {
        self.elapsed.as_secs_f32() >= if self.liked { LIKING } else { BREAKING }
    }

    /// The size of the heart itself, compared to its usual one.
    pub fn heart_scale(self) -> f32 {
        let t = self.elapsed.as_secs_f32();
        if self.liked {
            let t = (t - POP_AT).max(0.);
            1. - (-SETTLE * t).exp() * (SWING * t).cos()
        } else {
            ease_out(part(t, EMPTY_AT, BREAKING))
        }
    }

    /// What moves around the heart, centered on the element this is put in. Keeps the view moving
    /// until it is over.
    pub fn render(self, cx: &App) -> impl IntoElement + use<> {
        let t = self.elapsed.as_secs_f32();
        let color = cx.theme().danger;
        let pieces: Vec<_> = if self.liked {
            FLOATING.iter().filter_map(|one| one.at(t, color)).collect()
        } else {
            halves(t, color).into()
        };
        div()
            .absolute()
            .inset_0()
            .child(
                canvas(
                    |_, window, _| window.request_animation_frame(),
                    |_, _, _, _| {},
                )
                .size_0(),
            )
            // Above the rows next to this one, and not cut off where the list ends.
            .child(deferred(div().size_full().relative().children(
                pieces.into_iter().map(|piece| {
                    let middle = div().absolute().inset_0().flex();
                    middle.items_center().justify_center().child(piece)
                }),
            )))
    }
}

impl Floating {
    fn at(&self, t: f32, color: Hsla) -> Option<Icon> {
        let progress = part(t, self.after, self.after + self.lasts);
        if progress <= 0. || progress >= 1. {
            return None;
        }
        // They part early, or they would look like one odd shape.
        let x = self.aside * progress.powf(0.75);
        let y = -self.up * (1. - (1. - progress).powi(2));
        let scale = self.size * ease_out(part(progress, 0., 0.3));
        let left = 1. - part(progress, 0.45, 1.);
        Some(piece(
            Glyph::HeartFilled,
            (x, y),
            self.lean,
            scale,
            color.opacity(left),
        ))
    }
}

/// The heart in two, which look like one until it cracks.
fn halves(t: f32, color: Hsla) -> [Icon; 2] {
    let half = |glyph, side: f32, delay: f32| {
        let tremble = part(t, 0., 0.04) * (1. - part(t, CRACK_AT, FALL_AT));
        let crack = ease_out(part(t, CRACK_AT, CRACK_AT + 0.08));
        let falling = (t - FALL_AT - delay).max(0.);
        let x = tremble * (t * 85.).sin() + side * (1.3 * crack + 24. * falling);
        let y = GRAVITY * falling * falling - HOP * falling;
        let turn = side * (0.16 * crack + 3.2 * falling);
        let left = 1. - part(t, BREAKING - 0.35, BREAKING);
        piece(glyph, (x, y), turn, 1., color.opacity(left))
    };
    [
        half(Glyph::HeartLeft, -1., 0.),
        half(Glyph::HeartRight, 1., 0.05),
    ]
}

fn piece(glyph: Glyph, (x, y): (f32, f32), turn: f32, scale: f32, color: Hsla) -> Icon {
    let place = Transformation::translate(point(px(x), px(y)))
        .with_rotation(radians(turn))
        .with_scaling(size(scale, scale));
    Icon::new(glyph)
        .size(px(16.))
        .text_color(color)
        .transform(place)
}

/// How much of the time from `start` to `end` is over, from 0 to 1.
fn part(t: f32, start: f32, end: f32) -> f32 {
    ((t - start) / (end - start)).clamp(0., 1.)
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(liked: bool, seconds: f32) -> LikeEffect {
        let elapsed = Duration::from_secs_f32(seconds);
        LikeEffect { liked, elapsed }
    }

    #[test]
    fn the_heart_pops_and_then_rests_at_its_size() {
        assert_eq!(at(true, 0.).heart_scale(), 0.);
        let scales = (0..110).map(|ix| at(true, ix as f32 / 100.).heart_scale());
        assert!((1.1..1.3).contains(&scales.fold(0., f32::max)));
        // Nothing jumps when it ends.
        assert!((at(true, LIKING).heart_scale() - 1.).abs() < 0.01);
    }

    #[test]
    fn the_empty_heart_waits_for_the_broken_one() {
        assert_eq!(at(false, FALL_AT).heart_scale(), 0.);
        assert_eq!(at(false, BREAKING).heart_scale(), 1.);
    }

    #[test]
    fn everything_is_over_after_the_longest() {
        for liked in [true, false] {
            assert!(!at(liked, 0.5).is_over());
            assert!(at(liked, LONGEST.as_secs_f32()).is_over());
        }
    }
}
