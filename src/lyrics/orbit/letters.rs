//! Letters that can be turned any way.
//!
//! GPUI only draws upright text, but it can turn pictures. So every letter is a picture, which is
//! drawn once and then kept.

use gpui_kit::{
    App, Bounds, ContentMask, Hsla, SharedString, TransformationMatrix, Window, point, px, size,
};

use super::camera::Spot;

/// The first of these that there is. Each has a bold style that stays easy to read in motion.
const FAMILIES: [&str; 5] = [
    "Avenir Next",
    "Segoe UI",
    "Inter",
    "Noto Sans",
    "DejaVu Sans",
];
/// What the pictures of letters are called starts with this.
const NAME: &str = "orbit-lyrics";

/// Which picture of a letter to use. None is ever drawn much smaller than it is, or it would
/// flicker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    Large,
    Small,
    /// The light around it.
    Glow,
}

impl Cut {
    /// The one for letters of this many pixels.
    pub fn for_size(pixels: f32) -> Self {
        if pixels > 60. { Cut::Large } else { Cut::Small }
    }

    /// The size of its letters, in pixels.
    fn size(self) -> f32 {
        match self {
            Cut::Large => 144.,
            Cut::Small => 56.,
            Cut::Glow => 40.,
        }
    }

    /// How much space there is around letters, compared to their size.
    fn space(self) -> f32 {
        match self {
            Cut::Large | Cut::Small => 0.15,
            Cut::Glow => 0.6,
        }
    }

    fn blur(self) -> f32 {
        match self {
            Cut::Large | Cut::Small => 0.,
            Cut::Glow => 0.14,
        }
    }
}

/// The name of the font for the letters.
pub fn family(cx: &App) -> SharedString {
    let installed = cx.text_system().all_font_names();
    let found = FAMILIES
        .into_iter()
        .find(|family| installed.iter().any(|name| name == family));
    found.unwrap_or("sans-serif").into()
}

/// Draws one letter, or a few that belong together, once. Looking for fonts takes a moment the first
/// time, so that should not happen on the interface's thread.
pub fn warm_up(family: &str, renderer: &gpui_kit::SvgRenderer) {
    let (picture, _) = draw("a", 0.6, family, Cut::Small);
    if let Err(error) = renderer.render_single_frame(picture.as_bytes(), 1.) {
        log::warn!("Could not draw a letter: {error}");
    }
}

/// `width` is how wide the text is, compared to the size of its letters. Returns the picture and its
/// size, which is even.
fn draw(text: &str, width: f32, family: &str, cut: Cut) -> (String, (f32, f32)) {
    let letters = cut.size();
    let even = |length: f32| (length / 2.).ceil() * 2.;
    let wide = even((width + cut.space() * 2.) * letters);
    let high = even((1.3 + cut.space() * 2.) * letters);
    let text = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let blur = cut.blur() * letters;
    let (filter, filtered) = if blur > 0. {
        (
            format!(
                r#"<filter id="b" x="-1" y="-1" width="3" height="3"><feGaussianBlur stdDeviation="{blur}"/></filter>"#
            ),
            r#" filter="url(#b)""#,
        )
    } else {
        Default::default()
    };
    // Capital letters end up in the middle.
    let (x, y) = (wide / 2., high / 2. + letters * 0.35);
    let picture = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{wide}" height="{high}" viewBox="0 0 {wide} {high}">{filter}<text x="{x}" y="{y}" text-anchor="middle" font-family="{family}" font-weight="700" font-size="{letters}" fill="#fff"{filtered}>{text}</text></svg>"##
    );
    (picture, (wide, high))
}

/// A soft round light.
const LIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256"><radialGradient id="g"><stop offset="0" stop-color="#fff"/><stop offset=".2" stop-color="#fff" stop-opacity=".66"/><stop offset=".4" stop-color="#fff" stop-opacity=".33"/><stop offset=".6" stop-color="#fff" stop-opacity=".13"/><stop offset=".8" stop-color="#fff" stop-opacity=".035"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient><circle cx="128" cy="128" r="128" fill="url(#g)"/></svg>"##;

/// One or more letters that are always drawn together.
pub struct Letter {
    /// What it is called, what it looks like and how large that is, for each [`Cut`].
    pictures: [(SharedString, String, (f32, f32)); 3],
}

/// Where a letter is drawn and how it is turned.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// Where its middle is, in pixels of the window.
    pub middle: Spot,
    /// Where the size of a letter to the right and down leads to.
    pub sides: [Spot; 2],
}

impl Letter {
    /// `width` is compared to the size of the letters.
    pub fn new(text: &str, width: f32, family: &str) -> Self {
        // Only so many widths, or there would be many pictures of the same letter.
        let width = (width * 10.).ceil() / 10.;
        let pictures = [Cut::Large, Cut::Small, Cut::Glow].map(|cut| {
            let (picture, extent) = draw(text, width, family, cut);
            (
                format!("{NAME}/{cut:?}/{width}/{text}").into(),
                picture,
                extent,
            )
        });
        Self { pictures }
    }

    /// Draws the part between two places from left to right, in pixels of the window.
    pub fn paint(
        &self,
        pose: Pose,
        between: Option<(f32, f32)>,
        color: Hsla,
        cut: Cut,
        window: &mut Window,
        cx: &App,
    ) {
        let sides = pose.sides.map(|side| side * (1. / cut.size()));
        let pose = Pose { sides, ..pose };
        let (name, picture, extent) = &self.pictures[cut as usize];
        paint(name, picture, *extent, pose, between, color, window, cx);
    }
}

/// Draws a soft light with this radius.
pub fn paint_light(middle: Spot, radius: f32, color: Hsla, window: &mut Window, cx: &App) {
    let by = radius / 128.;
    let sides = [Spot { x: by, y: 0. }, Spot { x: 0., y: by }];
    let pose = Pose { middle, sides };
    let name = SharedString::new_static("orbit-lyrics/light");
    paint(&name, LIGHT, (256., 256.), pose, None, color, window, cx);
}

#[expect(clippy::too_many_arguments)]
fn paint(
    name: &SharedString,
    picture: &str,
    (wide, high): (f32, f32),
    pose: Pose,
    between: Option<(f32, f32)>,
    color: Hsla,
    window: &mut Window,
    cx: &App,
) {
    if color.a < 0.004 {
        return;
    }
    let scale = window.scale_factor();
    // GPUI draws pictures at twice the size it is told.
    let (wide, high) = (wide / 2., high / 2.);
    // It leaves out what it takes to be out of sight, without regard to how it is turned.
    let near = match between {
        Some((from, to)) => Spot {
            x: (from + to) / 2.,
            ..pose.middle
        },
        None => pose.middle,
    };
    let left = (near.x * scale - wide / 2.).round();
    let top = (near.y * scale - high / 2.).round();
    let (x, y) = (left + wide / 2., top + high / 2.);
    let [right, down] = pose.sides.map(|side| side * (scale * 2.));
    let transformation = TransformationMatrix {
        rotation_scale: [[right.x, down.x], [right.y, down.y]],
        translation: [
            pose.middle.x * scale - (right.x * x + down.x * y),
            pose.middle.y * scale - (right.y * x + down.y * y),
        ],
    };
    let bounds = Bounds::new(
        point(px(left / scale), px(top / scale)),
        size(px(wide / scale), px(high / scale)),
    );
    let mask = between.map(|(from, to)| {
        let view = window.viewport_size();
        ContentMask {
            bounds: Bounds::new(point(px(from), px(0.)), size(px(to - from), view.height)),
        }
    });
    window.with_content_mask(mask, |window| {
        let data = Some(picture.as_bytes());
        if let Err(error) = window.paint_svg(bounds, name.clone(), data, transformation, color, cx)
        {
            log::warn!("Could not draw a letter: {error}");
        }
    });
}

/// Rounds to whole pixels of the screen, so that neighboring parts never share one.
pub fn snap(x: f32, window: &Window) -> f32 {
    let scale = window.scale_factor();
    (x * scale).round() / scale
}
