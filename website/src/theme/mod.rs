//! The themes, straight from the app, so that the site always has the same.

#[path = "../../../src/theme/built_in.rs"]
pub mod built_in;
pub mod palette;

use serde_json::{Map, Value, json};

use palette::{Appearance, Color, Gradient, Palette};

/// What the page's script needs to know, by the name of the theme.
pub fn all() -> Value {
    let themes = built_in::all().map(|(name, palette)| (name.to_owned(), describe(&palette)));
    Value::Object(Map::from_iter(themes))
}

/// The theme the page starts with, as CSS variables. Without a script it is also the only one.
pub fn start() -> String {
    let palette = built_in::midnight();
    let colors = [
        ("background", palette.background),
        ("surface", palette.surface),
        ("raised", palette.raised),
        ("text", palette.text),
        ("muted", palette.muted_text),
        ("accent", palette.accent),
    ];
    let colors = colors.map(|(name, color)| format!("--{name}:{};", hex(color)));
    format!(":root{{{}}}", colors.concat())
}

fn describe(palette: &Palette) -> Value {
    json!({
        "light": palette.appearance == Appearance::Light,
        "background": hex(palette.background),
        "surface": hex(palette.surface),
        "raised": hex(palette.raised),
        "text": hex(palette.text),
        "muted": hex(palette.muted_text),
        "accent": hex(palette.accent),
        "seekBar": gradient(&palette.seek_bar),
        "art": gradient(&palette.art),
    })
}

fn gradient(Gradient(colors): &Gradient) -> Vec<String> {
    colors.iter().copied().map(hex).collect()
}

fn hex(Color(color): Color) -> String {
    format!("#{color:06x}")
}
