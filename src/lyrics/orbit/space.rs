//! What flies through space: stars, sparks and the waves that beats send out.

use super::camera::Place;

const STARS: usize = 240;
/// How far stars come closer with every second, where 1 is all the way. Loud music is faster.
const PACE: f32 = 0.022;
const RUSH: f32 = 0.16;
/// How long sparks last, in seconds, and how many there are at most.
const SPARK: f32 = 1.1;
const SPARKS: usize = 90;
/// How long waves take to fade away.
const WAVE: f32 = 1.3;

pub struct Star {
    /// Where it is from the middle, from -1 to 1.
    pub x: f32,
    pub y: f32,
    /// How far away it is, from 0 to 1.
    pub far: f32,
    pub size: f32,
}

impl Star {
    /// How bright it is. It must not come out of nowhere.
    pub fn light(&self) -> f32 {
        ((1. - self.far) * 5.).min(1.) * ((self.far - 0.04) * 12.).clamp(0., 1.)
    }
}

pub struct Spark {
    pub place: Place,
    speed: Place,
    /// How much of its life is left, from 1 to 0.
    pub left: f32,
    pub size: f32,
}

pub struct Space {
    pub stars: Vec<Star>,
    pub sparks: Vec<Spark>,
    /// How far each wave has come, from 0 to 1.
    pub waves: Vec<f32>,
    random: u32,
    /// Parts of sparks that are due.
    due: f32,
}

impl Space {
    pub fn new() -> Self {
        let mut space = Self {
            stars: Vec::new(),
            sparks: Vec::new(),
            waves: Vec::new(),
            random: 0x9e37_79b9,
            due: 0.,
        };
        for _ in 0..STARS {
            let far = space.random(0.05, 1.);
            let star = space.star(far);
            space.stars.push(star);
        }
        space
    }

    fn star(&mut self, far: f32) -> Star {
        // The far ones are seen closer to the middle, so they start all over the screen.
        Star {
            x: self.random(-1., 1.),
            y: self.random(-1., 1.),
            far,
            size: self.random(0.7, 1.6),
        }
    }

    fn random(&mut self, from: f32, to: f32) -> f32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        from + (to - from) * (self.random as f32 / u32::MAX as f32)
    }

    pub fn wave(&mut self) {
        self.waves.push(0.);
    }

    /// Adds sparks at this place, so many a second. `size` is that of the letters there.
    pub fn sparkle(&mut self, at: Place, size: f32, rate: f32, elapsed: f32) {
        self.due += rate * elapsed;
        while self.due >= 1. {
            self.due -= 1.;
            if self.sparks.len() >= SPARKS {
                continue;
            }
            let mut any = |much: f32| self.random(-much, much) * size;
            let speed = Place(any(1.1), any(0.7) + size * 0.5, any(1.1));
            let place = Place(at.0 + any(0.08), at.1 + any(0.08), at.2);
            let size = self.random(0.03, 0.075) * size;
            self.sparks.push(Spark {
                place,
                speed,
                left: 1.,
                size,
            });
        }
    }

    pub fn advance(&mut self, energy: f32, elapsed: f32) {
        let step = (PACE + RUSH * energy) * elapsed;
        for ix in 0..self.stars.len() {
            self.stars[ix].far -= step;
            if self.stars[ix].far < 0.04 {
                self.stars[ix] = self.star(1.);
            }
        }
        for spark in &mut self.sparks {
            spark.left -= elapsed / SPARK;
            let (place, speed) = (&mut spark.place, &mut spark.speed);
            place.0 += speed.0 * elapsed;
            place.1 += speed.1 * elapsed;
            place.2 += speed.2 * elapsed;
            // They slow down and sink a little.
            let slower = (-1.8 * elapsed).exp();
            *speed = Place(
                speed.0 * slower,
                speed.1 * slower - 14. * elapsed,
                speed.2 * slower,
            );
        }
        self.sparks.retain(|spark| spark.left > 0.);
        for wave in &mut self.waves {
            *wave += elapsed / WAVE;
        }
        self.waves.retain(|wave| *wave < 1.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_fills_up_or_runs_out() {
        let mut space = Space::new();
        for _ in 0..3000 {
            space.sparkle(Place(0., 0., 0.), 40., 200., 0.02);
            space.advance(1., 0.02);
            assert_eq!(space.stars.len(), STARS);
            assert!(space.sparks.len() <= SPARKS);
        }
        space.wave();
        (0..200).for_each(|_| space.advance(0., 0.02));
        assert!(space.sparks.is_empty() && space.waves.is_empty());
        let light = |far: f32| {
            Star {
                x: 0.,
                y: 0.,
                far,
                size: 1.,
            }
            .light()
        };
        assert!(light(1.) == 0. && light(0.5) == 1. && light(0.04) == 0.);
    }
}
