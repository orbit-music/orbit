use gpui_kit::{Hsla, Rgba, rgb};
use serde::{Deserialize, Serialize};

/// The colors of a theme. Everything else on screen is mixed from these.
///
/// In settings.json, colors that are left out are Midnight's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Palette {
    pub appearance: Appearance,
    pub background: Color,
    /// The player bar.
    pub surface: Color,
    /// Selected rows, buttons and menus.
    pub raised: Color,
    pub text: Color,
    pub muted_text: Color,
    /// Shows where the keyboard is.
    pub accent: Color,
    /// From the start of the song to the playhead.
    pub seek_bar: Gradient,
    /// The art on the home page, from cold to hot.
    pub art: Gradient,
}

/// Decides on the details that no color covers, like which way buttons go under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

impl TryFrom<Vec<Color>> for Gradient {
    type Error = &'static str;

    fn try_from(colors: Vec<Color>) -> Result<Self, Self::Error> {
        if colors.is_empty() {
            return Err("at least one color is needed");
        }
        Ok(Self(colors))
    }
}

fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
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
