use std::borrow::Cow;

use gpui_kit::{Hsla, Rgba, rgb};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

// Editors show the comments on everything here that is in settings.json.

/// The colors of a theme. Everything else on screen is mixed from these. Colors that are left out
/// are those of Midnight.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Palette {
    /// Whether this is a dark or a light theme, which decides on small details.
    pub appearance: Appearance,
    /// Behind everything.
    pub background: Color,
    /// The player bar.
    pub surface: Color,
    /// Selected rows, buttons and menus.
    pub raised: Color,
    /// Titles and names.
    pub text: Color,
    /// Artists, times and details.
    pub muted_text: Color,
    /// Shows where the keyboard is.
    pub accent: Color,
    /// The progress bar, from the start of the song to where it is.
    pub seek_bar: Gradient,
    /// The art on the home page, from cold to hot.
    pub art: Gradient,
}

/// One color of a palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Background,
    Surface,
    Raised,
    Text,
    MutedText,
    Accent,
    SeekBar(usize),
    Art(usize),
}

impl Palette {
    /// Every part there is. How many depends on the gradients.
    pub fn parts(&self) -> impl Iterator<Item = Part> + use<> {
        [
            Part::Background,
            Part::Surface,
            Part::Raised,
            Part::Text,
            Part::MutedText,
            Part::Accent,
        ]
        .into_iter()
        .chain((0..self.seek_bar.0.len()).map(Part::SeekBar))
        .chain((0..self.art.0.len()).map(Part::Art))
    }

    /// The color of a part, if there is such a part.
    pub fn color(&self, part: Part) -> Option<Color> {
        Some(match part {
            Part::Background => self.background,
            Part::Surface => self.surface,
            Part::Raised => self.raised,
            Part::Text => self.text,
            Part::MutedText => self.muted_text,
            Part::Accent => self.accent,
            Part::SeekBar(ix) => *self.seek_bar.0.get(ix)?,
            Part::Art(ix) => *self.art.0.get(ix)?,
        })
    }

    pub fn set_color(&mut self, part: Part, color: Color) {
        let place = match part {
            Part::Background => &mut self.background,
            Part::Surface => &mut self.surface,
            Part::Raised => &mut self.raised,
            Part::Text => &mut self.text,
            Part::MutedText => &mut self.muted_text,
            Part::Accent => &mut self.accent,
            Part::SeekBar(ix) | Part::Art(ix) => {
                let gradient = match part {
                    Part::SeekBar(_) => &mut self.seek_bar,
                    _ => &mut self.art,
                };
                match gradient.0.get_mut(ix) {
                    Some(place) => place,
                    None => return,
                }
            }
        };
        *place = color;
    }
}

/// Decides on the details that no color covers, like which way buttons go under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    Dark,
    Light,
}

impl Default for Palette {
    fn default() -> Self {
        super::built_in::midnight()
    }
}

/// Written as "#rrggbb".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Color(pub u32);

impl Color {
    /// This color with `amount` (0 to 1) of another one in it.
    pub fn mix(self, other: Color, amount: f32) -> Hsla {
        mix(self.into(), other.into(), amount).into()
    }
}

impl JsonSchema for Color {
    fn schema_name() -> Cow<'static, str> {
        "Color".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        // Editors that know the format show the color next to it.
        json_schema!({
            "type": "string",
            "format": "color-hex",
            "pattern": "^#[0-9a-fA-F]{6}$",
            "patternErrorMessage": "Write colors like \"#7aa2ff\"",
        })
    }
}

impl TryFrom<String> for Color {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .map(Color)
            .ok_or_else(|| format!("“{text}” is not a color like \"#7aa2ff\""))
    }
}

impl From<Color> for String {
    fn from(color: Color) -> Self {
        format!("#{:06x}", color.0)
    }
}

/// Leaves out how see-through it is.
impl From<Hsla> for Color {
    fn from(color: Hsla) -> Self {
        let Rgba { r, g, b, .. } = color.into();
        let [r, g, b] = [r, g, b].map(|part| (part.clamp(0., 1.) * 255.).round() as u32);
        Self(r << 16 | g << 8 | b)
    }
}

impl From<Color> for Rgba {
    fn from(color: Color) -> Self {
        rgb(color.0)
    }
}

impl From<Color> for Hsla {
    fn from(color: Color) -> Self {
        rgb(color.0).into()
    }
}

/// Any number of colors, evenly spaced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Color>")]
pub struct Gradient(Vec<Color>);

impl Gradient {
    pub fn new(colors: impl IntoIterator<Item = u32>) -> Self {
        Self(colors.into_iter().map(Color).collect())
    }

    /// The color at a place from 0 to 1.
    pub fn at(&self, place: f32) -> Rgba {
        let last = self.0.len() - 1;
        let place = place.clamp(0., 1.) * last as f32;
        let ix = place as usize;
        let (from, to) = (self.0[ix], self.0[(ix + 1).min(last)]);
        mix(from.into(), to.into(), place - ix as f32)
    }
}

impl JsonSchema for Gradient {
    fn schema_name() -> Cow<'static, str> {
        "Gradient".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "array",
            "items": generator.subschema_for::<Color>(),
            "minItems": 1,
        })
    }
}

impl TryFrom<Vec<Color>> for Gradient {
    type Error = &'static str;

    fn try_from(colors: Vec<Color>) -> Result<Self, Self::Error> {
        if colors.is_empty() {
            return Err("at least one color is needed");
        }
        Ok(Self(colors))
    }
}

/// `from` with `amount` (0 to 1) of `to` in it.
pub fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let mix = |from: f32, to: f32| from + (to - from) * amount;
    Rgba {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: 1.,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_as_they_are_written() {
        let color = |text: &str| Color::try_from(text.to_owned());
        assert_eq!(color("#0a1F78"), Ok(Color(0x0a1f78)));
        assert_eq!(String::from(Color(0x0a1f78)), "#0a1f78");
        for wrong in ["0a1f78", "#fff", "#+a1f78", "#ééé", "blue"] {
            assert!(color(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn colors_survive_the_color_picker() {
        for color in [0x000000, 0xffffff, 0x7aa2ff, 0x0a1f78, 0x010203].map(Color) {
            assert_eq!(Color::from(Hsla::from(color)), color);
        }
    }

    #[test]
    fn every_part_can_be_changed_alone() {
        let palette = Palette::default();
        for part in palette.parts() {
            let mut changed = palette.clone();
            changed.set_color(part, Color(0x123456));
            for other in palette.parts() {
                let expected = if other == part {
                    Some(Color(0x123456))
                } else {
                    palette.color(other)
                };
                assert_eq!(changed.color(other), expected);
            }
        }
        assert_eq!(palette.color(Part::Art(99)), None);
    }

    #[test]
    fn a_gradient_reaches_both_ends() {
        let gradient = Gradient::new([0x000000, 0xff0000, 0xffffff]);
        assert_eq!(gradient.at(-1.), rgb(0x000000));
        assert_eq!(gradient.at(0.5), rgb(0xff0000));
        assert_eq!(gradient.at(2.), rgb(0xffffff));
        assert_eq!(gradient.at(0.25).r, 0.5);
        assert_eq!(Gradient::new([0x123456]).at(0.7), rgb(0x123456));
        assert!(Gradient::try_from(Vec::new()).is_err());
    }
}
