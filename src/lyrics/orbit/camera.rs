//! Looks at the ring from a little above.

use std::ops::{Add, Mul, Sub};

/// How far away the camera is, compared to the size of the ring. Closer exaggerates the depth.
const DISTANCE: f32 = 2.6;

/// A place in the scene: to the right, up, and towards the viewer. The planet is at zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place(pub f32, pub f32, pub f32);

/// A place on the screen, down and to the right, or the way from one to another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
}

impl Add for Spot {
    type Output = Spot;
    fn add(self, other: Spot) -> Spot {
        Spot {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }
}

impl Sub for Spot {
    type Output = Spot;
    fn sub(self, other: Spot) -> Spot {
        self + other * -1.
    }
}

impl Mul<f32> for Spot {
    type Output = Spot;
    fn mul(self, by: f32) -> Spot {
        Spot {
            x: self.x * by,
            y: self.y * by,
        }
    }
}

impl Place {
    /// On a circle around the planet. Angle 0 is in front, and it goes on to the right.
    pub fn around(angle: f32, radius: f32, up: f32) -> Self {
        Place(angle.sin() * radius, up, angle.cos() * radius)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub center: Spot,
    distance: f32,
    tilt: (f32, f32),
    roll: (f32, f32),
}

impl Camera {
    /// `tilt` is how far it looks down, `roll` how much the ring leans. Both in radians.
    pub fn new(center: Spot, ring: f32, tilt: f32, roll: f32) -> Self {
        Self {
            center,
            distance: ring * DISTANCE,
            tilt: tilt.sin_cos(),
            roll: roll.sin_cos(),
        }
    }

    /// Where it is seen, and how much larger than at the planet.
    pub fn see(&self, Place(x, up, near): Place) -> (Spot, f32) {
        let (sin, cos) = self.tilt;
        let height = up * cos - near * sin;
        let near = near * cos + up * sin;
        let scale = self.distance / (self.distance - near).max(self.distance * 0.1);
        let (x, y) = (x * scale, -height * scale);
        let (sin, cos) = self.roll;
        let turned = Spot {
            x: x * cos - y * sin,
            y: x * sin + y * cos,
        };
        (self.center + turned, scale)
    }

    /// Something flat that stands on a circle and faces away from the planet: where its middle is
    /// seen, and what one pixel to its right and one pixel down turn into.
    pub fn see_sign(&self, angle: f32, radius: f32, up: f32) -> (Spot, [Spot; 2]) {
        let Place(x, _, near) = Place::around(angle, radius, up);
        let (sin, cos) = angle.sin_cos();
        let at = |right: f32, down: f32| {
            let place = Place(x + cos * right, up - down, near - sin * right);
            self.see(place).0
        };
        let sides = [at(0.5, 0.) - at(-0.5, 0.), at(0., 0.5) - at(0., -0.5)];
        (at(0., 0.), sides)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera::new(Spot { x: 500., y: 300. }, 400., 0.2, 0.)
    }

    #[test]
    fn the_front_is_larger_and_lower_than_the_back() {
        let (front, near) = camera().see(Place::around(0., 400., 0.));
        let (back, far) = camera().see(Place::around(std::f32::consts::PI, 400., 0.));
        assert!(near > 1.4 && far < 0.8);
        assert!(front.y > 300. && back.y < 300.);
        assert!((front.x - 500.).abs() < 0.01);
    }

    #[test]
    fn words_face_the_viewer_in_front_and_are_seen_from_behind_at_the_back() {
        let (_, [right, down]) = camera().see_sign(0., 400., 0.);
        assert!(right.x > 1.4 && right.y.abs() < 0.01 && down.y > 1.3);
        let (_, [right, _]) = camera().see_sign(std::f32::consts::PI, 400., 0.);
        assert!(right.x < -0.6);
        // Seen from the side, they are thin.
        let (_, [right, _]) = camera().see_sign(1.3, 400., 0.);
        assert!(right.x.abs() < 0.4);
    }
}
