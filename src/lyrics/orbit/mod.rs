//! The lyrics as the ring of a planet: words circle the cover, large in front while they are sung,
//! and then away behind it. A small moon shows where the singing is.

mod camera;
mod letters;
mod planet;
mod pulse;
mod ring;
mod space;

use std::{
    f32::consts::{FRAC_PI_2, PI, TAU},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AppContext, Bounds, ContentMask, Context, Corners, FontWeight, Hsla, Image, PathBuilder,
    Pixels, Point, SharedString, Task, Window, fill, hsla, point, px, size,
};

use self::{
    camera::{Camera, Place, Spot},
    letters::{Cut, Letter, Pose, paint_light, snap},
    planet::{Pictures, Surface},
    pulse::{Pulse, TONES},
    ring::{LETTERS, Line, lay_out},
    space::Space,
};
use super::{motion::smooth, sweep::FADE, verses::Verse};
use crate::spotify::Meter;

/// How large everything is, compared to the size of the ring.
const LETTER: f32 = 0.067;
const PLANET: f32 = 0.38;
/// How far the camera looks down, and how far the ring leans, in radians.
const TILT: f32 = 0.225;
const ROLL: f32 = -0.065;
/// Words light up this much early, as the eye notices late.
const LEAD: f32 = 0.05;
/// How hard the spring pulls that turns the ring, and how much it is slowed down.
const PULL: f32 = 52.;
const DRAG: f32 = 12.8;
/// How far the ring turns along with the singing within a line that fits in front, from 0 to 1, and
/// how much of the ring that is, in radians.
const FOLLOW: f32 = 0.3;
const FRONT: f32 = 1.9;
/// The ring turns to the next line this long before a break is over, in seconds.
const RETURN: f32 = 1.5;
/// How long it takes all to come in.
const ARRIVAL: f32 = 1.3;
/// How long one turn of the planet takes.
const DAY: f32 = 80.;
/// How long to wait before the planet is drawn again. It turns so slowly that nobody sees steps.
const REDRAW: Duration = Duration::from_millis(50);
/// How long the ring stays where the person turned it.
const BROWSING: Duration = Duration::from_secs(3);
/// How far down the rays go on each side of the planet, in radians. Below that are the words.
const RAYS: f32 = 2.2;
/// How many parts a letter has that is just lighting up.
const SLICES: usize = 6;

/// What the music is doing.
pub struct Now<'a> {
    pub verses: &'a [Verse],
    pub current: Option<usize>,
    pub position: f32,
    pub playing: bool,
    pub meter: Option<Meter>,
    pub cover: Option<Arc<Image>>,
    /// Seconds since the last time.
    pub elapsed: f32,
    /// Whether to do without motion.
    pub still: bool,
}

pub struct Orbit {
    surface: Arc<Surface>,
    /// What the surface is made of.
    cover: Option<Arc<Image>>,
    pictures: Pictures,
    pulse: Pulse,
    space: Space,
    /// The name of the font, once it is known and ready to be used.
    family: Option<SharedString>,
    lines: Option<Vec<Line>>,
    /// How far each line is lit as a whole, from 0 to 1.
    lit: Vec<f32>,
    /// The place on the band that is in front, and how fast that changes.
    focus: f32,
    speed: f32,
    placed: bool,
    /// Where the moon is around the planet.
    moon: f32,
    position: f32,
    phase: f32,
    /// How far all has come in, from 0 to 1.
    arrived: f32,
    browsed: Option<Instant>,
    /// Where words were drawn, how far around that counts, and their line and time.
    words: Vec<(Spot, f32, usize, f32)>,
    hovered: Option<usize>,
    bounds: Bounds<Pixels>,
    drawing: Option<Task<()>>,
    dressing: Task<()>,
    warming: Option<Task<()>>,
}

/// Where everything is at this moment.
struct Shape {
    camera: Camera,
    ring: f32,
    /// The size of the letters where nothing makes them larger.
    letters: f32,
    planet: f32,
}

/// A letter that is about to be drawn.
struct Drawn {
    letter: Rc<Letter>,
    pose: Pose,
    front: bool,
    /// The middle and the sides of the letter that are lit how much.
    light: [f32; 3],
    width: f32,
    /// How visible it is before and after it is lit.
    dim: f32,
    bright: f32,
    color: Hsla,
    /// How much it glows.
    glow: f32,
}

impl Orbit {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| this.pictures.release(cx)).detach();
        Self {
            surface: Arc::default(),
            cover: None,
            pictures: Pictures::default(),
            pulse: Pulse::new(),
            space: Space::new(),
            family: None,
            lines: None,
            lit: Vec::new(),
            focus: 0.,
            speed: 0.,
            placed: false,
            moon: 0.,
            position: 0.,
            phase: 0.,
            arrived: 0.,
            browsed: None,
            words: Vec::new(),
            hovered: None,
            bounds: Bounds::default(),
            drawing: None,
            dressing: Task::ready(()),
            warming: None,
        }
    }

    /// Lets everything come in again, with other lyrics or the same.
    pub fn restart(&mut self) {
        self.lines = None;
        self.placed = false;
        self.arrived = 0.;
        self.browsed = None;
        self.hovered = None;
    }

    /// The same lyrics have better times now.
    pub fn refresh(&mut self) {
        self.lines = None;
    }

    /// Turns the ring by hand, by so many pixels.
    pub fn browse(&mut self, by: f32) {
        let Some(lines) = &self.lines else { return };
        let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
            return;
        };
        let shape = self.shape();
        // In front, everything is about this much larger.
        let by = by / (shape.letters / LETTERS * 1.6);
        let goal = (self.focus - by).clamp(first.start, last.start + last.width);
        self.focus = goal;
        self.speed = 0.;
        self.browsed = Some(Instant::now());
    }

    pub fn stop_browsing(&mut self) {
        self.browsed = None;
    }

    /// When the word at this place is sung.
    pub fn time_at(&self, place: Point<Pixels>) -> Option<f32> {
        self.word_at(place).map(|(_, time)| time)
    }

    /// Lights up the line at this place. Returns whether anything changed.
    pub fn hover(&mut self, place: Option<Point<Pixels>>) -> bool {
        let line = place.and_then(|place| self.word_at(place));
        let line = line.map(|(line, _)| line);
        std::mem::replace(&mut self.hovered, line) != line
    }

    pub fn is_hovered(&self) -> bool {
        self.hovered.is_some()
    }

    fn word_at(&self, place: Point<Pixels>) -> Option<(usize, f32)> {
        let place = Spot {
            x: place.x.into(),
            y: place.y.into(),
        };
        let away = |spot: &Spot| (spot.x - place.x).hypot(spot.y - place.y);
        self.words
            .iter()
            .filter(|(spot, reach, ..)| away(spot) < *reach)
            .min_by(|a, b| away(&a.0).total_cmp(&away(&b.0)))
            .map(|(_, _, line, time)| (*line, *time))
    }

    fn shape(&self) -> Shape {
        let width = f32::from(self.bounds.size.width).max(1.);
        let height = f32::from(self.bounds.size.height).max(1.);
        // It comes out of the planet.
        let out = 1. - (1. - self.arrived).powi(3);
        let ring = (width * 0.43).min(height * 0.86);
        let origin = self.bounds.origin;
        let center = Spot {
            x: f32::from(origin.x) + width / 2.,
            y: f32::from(origin.y) + height * 0.46,
        };
        let tilt = TILT + 0.03 * (self.phase * 0.19).sin();
        let roll = ROLL + 0.025 * (self.phase * 0.13).sin();
        Shape {
            camera: Camera::new(center, ring, tilt, roll),
            ring: ring * (0.5 + 0.5 * out),
            letters: (ring * LETTER).max(14.) * (0.5 + 0.5 * out),
            planet: ring * PLANET * (0.75 + 0.25 * out),
        }
    }

    /// Moves everything on.
    pub fn advance(&mut self, now: Now, window: &Window, cx: &mut Context<Self>) {
        self.dress(now.cover.clone(), cx);
        self.warm_up(cx);
        self.position = now.position;
        let elapsed = now.elapsed;
        if now.still {
            self.arrived = 1.;
        } else {
            self.phase += elapsed;
            if self.pulse.listen(now.meter.as_ref(), elapsed) {
                self.space.wave();
            }
            self.space.advance(self.pulse.energy, elapsed);
        }
        self.draw_planet(cx);
        let Some(family) = &self.family else { return };
        if self.lines.is_none() {
            let mut font = gpui_kit::font(family.clone());
            font.weight = FontWeight::BOLD;
            self.lines = Some(lay_out(now.verses, &font, window));
            self.lit.resize(now.verses.len(), 0.);
        }
        self.arrived = (self.arrived + elapsed / ARRIVAL).min(1.);
        if self.browsed.is_some_and(|since| since.elapsed() > BROWSING) && now.playing {
            self.browsed = None;
        }
        self.turn(&now);
        self.move_moon(&now);
    }

    /// Turns the ring towards what is being sung.
    fn turn(&mut self, now: &Now) {
        let shape = self.shape();
        let Some(lines) = &self.lines else { return };
        let ease = if now.still {
            1.
        } else {
            1. - (-6. * now.elapsed).exp()
        };
        for (ix, lit) in self.lit.iter_mut().enumerate() {
            let goal = if now.current == Some(ix) { 1. } else { 0. };
            *lit += (goal - *lit) * ease;
        }
        if self.browsed.is_some() {
            return;
        }
        // On the band.
        let front = shape.ring / shape.letters * LETTERS * FRONT;
        let Some(goal) = goal(lines, now, front) else {
            return;
        };
        let around = shape.ring / shape.letters * LETTERS * TAU;
        let away = goal - self.focus;
        if !self.placed || now.still {
            self.focus = goal;
            self.speed = 0.;
        } else if away.abs() > around {
            // After a jump in the song, it only turns the last bit.
            self.focus = goal - away.signum() * around * 0.5;
        }
        self.placed = true;
        let steps = (now.elapsed * 240.).ceil().max(1.);
        let step = now.elapsed / steps;
        for _ in 0..steps as usize {
            self.speed += ((goal - self.focus) * PULL - self.speed * DRAG) * step;
            self.focus += self.speed * step;
        }
    }

    fn move_moon(&mut self, now: &Now) {
        let shape = self.shape();
        let Some(line) = self
            .lines
            .as_ref()
            .and_then(|lines| lines.get(now.current.unwrap_or(0)))
        else {
            return;
        };
        let verse = &now.verses[now.current.unwrap_or(0)];
        let goal = if line.sung.is_some() {
            let place = line.place(now.position + LEAD);
            (place - self.focus) * shape.letters / LETTERS / shape.ring
        } else {
            // It takes the whole break to go around once.
            let length = (verse.end - verse.start).max(0.1);
            ((now.position - verse.start) / length).clamp(0., 1.) * TAU
        };
        // The short way.
        let away = (goal - self.moon + PI).rem_euclid(TAU) - PI;
        if now.still {
            self.moon = goal;
            return;
        }
        self.moon += away * (1. - (-16. * now.elapsed).exp());
        if now.playing && self.arrived > 0.6 {
            let rate = 16. + 60. * self.pulse.energy + 25. * self.pulse.beat;
            let place = moon_place(&shape, self.moon);
            self.space.sparkle(place, shape.letters, rate, now.elapsed);
        }
    }

    /// Whether something moves that has to look smooth.
    pub fn is_moving(&self) -> bool {
        self.arrived < 1. || self.speed.abs() > 2. || !self.pulse.is_quiet()
    }

    /// Makes the planet look like this cover.
    fn dress(&mut self, cover: Option<Arc<Image>>, cx: &mut Context<Self>) {
        let same = match (&self.cover, &cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.cover = cover.clone();
        let surface = cx.background_spawn(async move {
            let surface = cover.and_then(|cover| Surface::new(&cover));
            surface.unwrap_or_default()
        });
        self.dressing = cx.spawn(async move |this, cx| {
            let surface = Arc::new(surface.await);
            let _ = this.update(cx, |this, _| this.surface = surface);
        });
    }

    fn warm_up(&mut self, cx: &mut Context<Self>) {
        if self.family.is_some() || self.warming.is_some() {
            return;
        }
        let family = letters::family(cx);
        let renderer = cx.svg_renderer();
        let warm = cx.background_spawn({
            let family = family.clone();
            async move { letters::warm_up(&family, &renderer) }
        });
        self.warming = Some(cx.spawn(async move |this, cx| {
            warm.await;
            let _ = this.update(cx, |this, _| this.family = Some(family));
        }));
    }

    /// Draws the planet the way it is turned now, unless that is still going on.
    fn draw_planet(&mut self, cx: &mut Context<Self>) {
        if self.drawing.is_some() {
            return;
        }
        let (surface, turned) = (self.surface.clone(), self.phase / DAY);
        let picture = cx.background_spawn(async move { surface.draw(turned) });
        self.drawing = Some(cx.spawn(async move |this, cx| {
            let picture = picture.await;
            let _ = this.update(cx, |this, cx| {
                this.pictures.add(picture, cx);
            });
            cx.background_executor().timer(REDRAW).await;
            let _ = this.update(cx, |this, _| this.drawing = None);
        }));
    }

    pub fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.bounds = bounds;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.paint_scene(window, cx);
        });
    }

    fn paint_scene(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shape = self.shape();
        let [first, second] = self.surface.colors;
        let letters = self.letters(&shape);
        let middle = shape.camera.center;
        let (low, beat) = (self.pulse.low, self.pulse.beat);
        let planet = shape.planet * (1. + 0.02 * beat);

        window.paint_layer(|window| self.paint_stars(window));
        window.paint_layer(|window| {
            let wide = planet * (3.1 + 0.7 * low);
            paint_light(middle, wide, second.opacity(0.2 + 0.12 * low), window, cx);
            let near = planet * (1.75 + 0.3 * low);
            paint_light(middle, near, first.opacity(0.5 + 0.3 * beat), window, cx);
        });
        window.paint_layer(|window| {
            self.paint_rays(middle, planet, window);
            self.paint_circles(&shape, false, window);
        });
        window.paint_layer(|window| {
            for drawn in letters.iter().filter(|drawn| !drawn.front) {
                drawn.paint(window, cx);
            }
        });
        window.paint_layer(|window| self.paint_moon(&shape, false, window, cx));
        if let Some(picture) = self.pictures.latest() {
            let place = Bounds::centered_at(
                point(px(middle.x), px(middle.y)),
                size(px(planet * 2.), px(planet * 2.)),
            );
            let picture = picture.clone();
            window.paint_layer(|window| {
                let corners = Corners::default();
                if let Err(error) = window.paint_image(place, place, corners, picture, 0, false) {
                    log::warn!("Could not draw the planet: {error}");
                }
            });
        }
        window.paint_layer(|window| self.paint_circles(&shape, true, window));
        window.paint_layer(|window| {
            // Sets the words apart from a bright planet.
            for drawn in letters.iter().filter(|drawn| drawn.front) {
                let away = (drawn.pose.middle.x - middle.x).abs() / planet;
                let shade = 0.55 * (1. - smooth((away - 0.8) / 0.5)) * drawn.bright;
                drawn.paint_glow(hsla(0., 0., 0., shade), window, cx);
            }
        });
        window.paint_layer(|window| {
            for drawn in letters.iter().filter(|drawn| drawn.glow > 0.) {
                let color = hsla(first.h, first.s, 0.8, drawn.glow);
                drawn.paint_glow(color, window, cx);
            }
        });
        window.paint_layer(|window| {
            for drawn in letters.iter().filter(|drawn| drawn.front) {
                drawn.paint(window, cx);
            }
        });
        window.paint_layer(|window| self.paint_moon(&shape, true, window, cx));
    }

    /// Finds out where all letters are, and remembers that for the pointer.
    fn letters(&mut self, shape: &Shape) -> Vec<Drawn> {
        self.words.clear();
        let Some(lines) = &self.lines else {
            return Vec::new();
        };
        let mut letters = Vec::new();
        let unit = shape.letters / LETTERS;
        let tint = self.surface.colors[0];
        for (ix, line) in lines.iter().enumerate() {
            let angle = |x: f32| (line.start + x - self.focus) * unit / shape.ring;
            if angle(line.width) < -PI || angle(0.) > PI {
                continue;
            }
            let lit = self.lit.get(ix).copied().unwrap_or(0.);
            let hovered = self.hovered == Some(ix);
            let closer = 1. + 0.04 * lit;
            for (x, width, letter) in &line.letters {
                let angle = angle(*x);
                if angle.abs() > PI {
                    continue;
                }
                let ago = |x: f32| {
                    let time = line.time(x).unwrap_or(f32::MAX);
                    self.position + LEAD - time
                };
                let light = |x: f32| smooth(ago(x) / FADE + 0.5);
                let light = [light(*x), light(x - width / 2.), light(x + width / 2.)];
                let since = ago(*x);
                // Each letter jumps a little as the light gets to it.
                let jump = smooth((since + 0.12) / 0.2) * (1. - smooth((since - 0.05) / 0.5)) * lit;
                let up = shape.letters * 0.1 * jump;
                let (middle, sides) = shape.camera.see_sign(angle, shape.ring * closer, up);
                let larger = shape.letters * closer * (1. + 0.07 * jump);
                let near = angle.cos();
                let seen = 0.1 + 0.9 * smooth((near + 0.25) / 0.85);
                // Where the ring closes behind the planet, lines come and go.
                let seen = seen * smooth((PI - angle.abs()) / 0.4) * self.arrived;
                let rest = if hovered { 0.7 } else { 0.34 + 0.12 * lit };
                let after = rest + (1. - rest) * lit;
                if near > 0.1 {
                    let time = line.time(*x).unwrap_or(0.);
                    self.words
                        .push((middle, shape.letters * 1.1, ix, time - LEAD));
                }
                letters.push(Drawn {
                    letter: letter.clone(),
                    pose: Pose {
                        middle,
                        sides: sides.map(|side| side * larger),
                    },
                    front: near > 0.,
                    light,
                    width: width / LETTERS,
                    dim: rest * seen,
                    bright: after * seen,
                    color: hsla(tint.h, tint.s * (1. - lit), 0.9 + 0.1 * lit, 1.),
                    glow: if near > 0. {
                        light[0] * lit * seen * (0.28 + 0.6 * jump + 0.22 * self.pulse.beat)
                    } else {
                        0.
                    },
                });
            }
        }
        letters
    }

    fn paint_stars(&self, window: &mut Window) {
        let bounds = self.bounds;
        let reach = f32::from(bounds.size.width.max(bounds.size.height)) * 0.5;
        let middle = self.shape().camera.center;
        for star in &self.space.stars {
            // Those that are far away start close to the middle of the screen.
            let spread = 0.32 / star.far.max(0.04) + 0.5;
            let x = middle.x + star.x * reach * spread;
            let y = middle.y + star.y * reach * spread;
            let side = star.size * (0.8 + 1.5 * (1. - star.far));
            let twinkle = 0.8 + 0.2 * (self.phase * 1.7 + star.x * 40.).sin();
            let light = star.light() * twinkle * (0.35 + 0.65 * (1. - star.far));
            let place = Bounds::new(point(px(x), px(y)), size(px(side), px(side)));
            if place.intersects(&bounds) {
                let color = hsla(0.6, 0.4, 0.95, light);
                window.paint_quad(fill(place, color).corner_radii(px(side / 2.)));
            }
        }
    }

    /// Rays around the planet that show the tones, the deepest on top.
    fn paint_rays(&self, middle: Spot, planet: f32, window: &mut Window) {
        const GROUPS: usize = 8;
        let [first, second] = self.surface.colors;
        let half = RAYS * planet / TONES as f32 * 0.27;
        for group in 0..GROUPS {
            let mut path = PathBuilder::fill();
            let mut any = false;
            let count = TONES / GROUPS;
            for ix in group * count..(group + 1) * count {
                let tone = self.pulse.tones.get(ix).copied().unwrap_or(0.);
                if tone < 0.02 {
                    continue;
                }
                any = true;
                let long = planet * 0.55 * tone;
                for side in [-1., 1.] {
                    let angle = (ix as f32 + 0.5) / TONES as f32 * RAYS * side;
                    let (sin, cos) = angle.sin_cos();
                    let at = |out: f32, across: f32| {
                        point(
                            px(middle.x + sin * out + cos * across),
                            px(middle.y - cos * out + sin * across),
                        )
                    };
                    let (from, to) = (planet * 1.045, planet * 1.045 + long);
                    path.move_to(at(from, -half));
                    path.line_to(at(to, -half * 0.8));
                    path.curve_to(at(to, half * 0.8), at(to + half * 1.6, 0.));
                    path.line_to(at(from, half));
                    path.close();
                }
            }
            if any && let Ok(path) = path.build() {
                let part = group as f32 / (GROUPS - 1) as f32;
                window.paint_path(path, mix(first, second, part).opacity(0.75));
            }
        }
    }

    /// The track of the words, and the waves that beats send out. Each has a half in front of the
    /// planet and one behind it.
    fn paint_circles(&self, shape: &Shape, front: bool, window: &mut Window) {
        let [first, second] = self.surface.colors;
        let mut circle = |radius: f32, up: f32, width: f32, color: Hsla| {
            const STEPS: usize = 48;
            let start = if front { -FRAC_PI_2 } else { FRAC_PI_2 };
            let mut path = PathBuilder::stroke(px(width));
            for step in 0..=STEPS {
                let angle = start + PI * step as f32 / STEPS as f32;
                let (spot, _) = shape.camera.see(Place::around(angle, radius, up));
                let spot = point(px(spot.x), px(spot.y));
                if step == 0 {
                    path.move_to(spot);
                } else {
                    path.line_to(spot);
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        };
        let mut near = if front { 1. } else { 0.55 } * self.arrived;
        if self.lines.as_ref().is_none_or(Vec::is_empty) {
            // Nothing runs on it, and what there is to say instead may be right there.
            near *= 0.4;
        }
        let below = -shape.letters * 0.82;
        circle(shape.ring * 1.04, below, 1.5, first.opacity(0.4 * near));
        circle(shape.ring * 1.1, below, 1., second.opacity(0.2 * near));
        circle(shape.ring * 0.97, below, 1., second.opacity(0.14 * near));
        for wave in &self.space.waves {
            let out = 1. - (1. - wave).powi(2);
            let from = shape.planet * 1.02;
            let radius = from + (shape.ring * 1.55 - from) * out;
            let light = (1. - wave).powi(2) * 0.5 * near;
            circle(radius, below, 1. + 3. * (1. - wave), first.opacity(light));
        }
    }

    /// The moon and its sparks, as far as they are on this side of the planet.
    fn paint_moon(&self, shape: &Shape, front: bool, window: &mut Window, cx: &Context<Self>) {
        let [first, _] = self.surface.colors;
        let mut dot = |spot: Spot, side: f32, color: Hsla| {
            let place =
                Bounds::centered_at(point(px(spot.x), px(spot.y)), size(px(side), px(side)));
            window.paint_quad(fill(place, color).corner_radii(px(side / 2.)));
        };
        for spark in &self.space.sparks {
            if (spark.place.2 > 0.) == front {
                let (spot, scale) = shape.camera.see(spark.place);
                let light = smooth(spark.left * 1.4);
                let color = mix(first, hsla(first.h, first.s, 0.97, 1.), spark.left);
                dot(
                    spot,
                    spark.size * scale * (0.5 + 0.5 * light),
                    color.opacity(light),
                );
            }
        }
        if self.lines.as_ref().is_none_or(Vec::is_empty) {
            return;
        }
        let place = moon_place(shape, self.moon);
        if (place.2 > 0.) != front {
            return;
        }
        let (spot, scale) = shape.camera.see(place);
        let side = shape.letters * 0.26 * scale;
        dot(spot, side, hsla(0., 0., 1., self.arrived));
        let glow = side * (2.6 + 1.2 * self.pulse.beat);
        let color = hsla(first.h, first.s, 0.82, 0.75 * self.arrived);
        paint_light(spot, glow, color, window, cx);
    }
}

/// Above the words.
fn moon_place(shape: &Shape, angle: f32) -> Place {
    Place::around(angle, shape.ring * 1.04, shape.letters * 0.92)
}

/// Which place on the band belongs in front. `front` is how much of it can be read there.
fn goal(lines: &[Line], now: &Now, front: f32) -> Option<f32> {
    let ix = now.current.unwrap_or(0);
    let line = lines.get(ix)?;
    let singing = |line: &Line, position: f32| {
        // Short lines stay nearly in place, so they are easy to read. Long ones have to move.
        let follow = ((line.width - front * 0.7) / line.width.max(1.)).clamp(FOLLOW, 1.);
        let follow = if now.still { 0. } else { follow };
        line.middle() + (line.place(position + LEAD) - line.middle()) * follow
    };
    if line.sung.is_some() {
        return Some(singing(line, now.position));
    }
    let Some(next) = lines.get(ix + 1) else {
        return Some(line.middle());
    };
    let left = now.verses[ix].end - now.position;
    let next = singing(next, now.position);
    Some(line.middle() + (next - line.middle()) * smooth(1. - left / RETURN))
}

impl Drawn {
    fn paint(&self, window: &mut Window, cx: &gpui_kit::App) {
        let color = |light: f32| {
            let visible = self.dim + (self.bright - self.dim) * light;
            self.color.opacity(visible)
        };
        let scale = window.scale_factor();
        let [right, down] = self.pose.sides;
        let cut = Cut::for_size(down.x.hypot(down.y) * scale);
        let [middle, left, end] = self.light;
        if (left - end).abs() < 0.05 || right.x <= 0. {
            let letter = &self.letter;
            letter.paint(self.pose, None, color(middle), cut, window, cx);
            return;
        }
        // The light runs through the letter.
        let half = right.x * self.width / 2.;
        let x = self.pose.middle.x;
        let edges: [f32; SLICES + 1] = std::array::from_fn(|ix| {
            let place = x - half + half * 2. * ix as f32 / SLICES as f32;
            snap(place, window)
        });
        let spare = right.x * 0.2;
        for ix in 0..SLICES {
            let (mut from, mut to) = (edges[ix], edges[ix + 1]);
            if ix == 0 {
                from -= spare;
            }
            if ix == SLICES - 1 {
                to += spare;
            }
            let part = (ix as f32 + 0.5) / SLICES as f32;
            let light = left + (end - left) * part;
            let between = Some((from, to));
            let letter = &self.letter;
            letter.paint(self.pose, between, color(light), cut, window, cx);
        }
    }

    fn paint_glow(&self, color: Hsla, window: &mut Window, cx: &gpui_kit::App) {
        let letter = &self.letter;
        letter.paint(self.pose, None, color, Cut::Glow, window, cx);
    }
}

fn mix(a: Hsla, b: Hsla, part: f32) -> Hsla {
    let (a, b) = (gpui_kit::Rgba::from(a), gpui_kit::Rgba::from(b));
    let mix = |a: f32, b: f32| a + (b - a) * part;
    gpui_kit::Rgba {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: mix(a.a, b.a),
    }
    .into()
}
