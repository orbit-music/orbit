//! The themes that come with the app.

use super::palette::{Appearance, Color, Gradient, Palette};

pub const DEFAULT: &str = "Midnight";

pub fn all() -> [(&'static str, Palette); 6] {
    [
        (DEFAULT, midnight()),
        ("Graphite", graphite()),
        ("Ember", ember()),
        ("Aurora", aurora()),
        ("Dusk", dusk()),
        ("Daylight", daylight()),
    ]
}

pub fn midnight() -> Palette {
    Palette {
        appearance: Appearance::Dark,
        background: Color(0x050506),
        surface: Color(0x0d0d0f),
        raised: Color(0x1d1d20),
        text: Color(0xf5f5f6),
        muted_text: Color(0x9a9aa2),
        accent: Color(0x7aa2ff),
        seek_bar: Gradient::new([0x427df0, 0x42b9f0, 0x42f0ea, 0x42f0af, 0x42f073]),
        // Green gets little room, as it easily takes over.
        art: Gradient::new([
            0x040720, 0x0a1f78, 0x1450d8, 0x14a4ee, 0x22d8b4, 0xa6e640, 0xffc62e, 0xff7a22,
            0xff3a28,
        ]),
    }
}

fn graphite() -> Palette {
    Palette {
        background: Color(0x17171a),
        surface: Color(0x1f1f23),
        raised: Color(0x303036),
        text: Color(0xf2f2f4),
        muted_text: Color(0xa6a6af),
        ..midnight()
    }
}

fn ember() -> Palette {
    Palette {
        background: Color(0x0a0605),
        surface: Color(0x130d0b),
        raised: Color(0x271b17),
        text: Color(0xf8f2ef),
        muted_text: Color(0xa8968e),
        accent: Color(0xff9a5c),
        seek_bar: Gradient::new([0xe0313a, 0xff6a2a, 0xffb52e]),
        art: Gradient::new([
            0x1c0508, 0x4a0c14, 0x8c1722, 0xc92a2c, 0xf04a22, 0xff7a20, 0xffa42e, 0xffcf5a,
            0xfff0b8,
        ]),
        ..midnight()
    }
}

fn aurora() -> Palette {
    Palette {
        background: Color(0x040807),
        surface: Color(0x0a100f),
        raised: Color(0x172220),
        text: Color(0xeff7f4),
        muted_text: Color(0x8fa39d),
        accent: Color(0x4fe0b0),
        seek_bar: Gradient::new([0x2bb8c9, 0x2fe0a4, 0xb4f060]),
        art: Gradient::new([
            0x03141a, 0x06383f, 0x0a6a68, 0x12a082, 0x2fd08a, 0x7ff07a, 0xc8f76a, 0xf0ff9a,
            0xffffe0,
        ]),
        ..midnight()
    }
}

fn dusk() -> Palette {
    Palette {
        background: Color(0x080510),
        surface: Color(0x100c1a),
        raised: Color(0x211a33),
        text: Color(0xf5f1fb),
        muted_text: Color(0x9f95b3),
        accent: Color(0xb08cff),
        seek_bar: Gradient::new([0x6a5cff, 0xb45cf5, 0xff6fae]),
        art: Gradient::new([
            0x0d0730, 0x2a1580, 0x5a2ad8, 0x8f3cf0, 0xcf4be0, 0xff5cb0, 0xff7f8a, 0xffab72,
            0xffdf9e,
        ]),
        ..midnight()
    }
}

fn daylight() -> Palette {
    Palette {
        appearance: Appearance::Light,
        background: Color(0xf8f8f9),
        surface: Color(0xeeeef0),
        raised: Color(0xe2e2e6),
        text: Color(0x17171a),
        muted_text: Color(0x63636c),
        accent: Color(0x2f6fe8),
        seek_bar: Gradient::new([0x2f6fe8, 0x14a3c7, 0x1fae5c]),
        art: Gradient::new([
            0xdfe8ff, 0xa9c4ff, 0x5f95ff, 0x22a6f0, 0x1fcfae, 0x9ddb3a, 0xffbe1e, 0xff7a22,
            0xf5382a,
        ]),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::Rgba;

    use super::*;

    /// How much two colors stand out from each other, as WCAG defines it.
    fn contrast(a: Color, b: Color) -> f32 {
        let luminance = |color: Color| {
            let Rgba { r, g, b, .. } = color.into();
            let [r, g, b] = [r, g, b].map(|value| ((value + 0.055) / 1.055).powf(2.4));
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn hearts_stand_out_in_every_theme() {
        for (name, palette) in all() {
            for behind in [palette.background, palette.surface, palette.raised] {
                assert!(contrast(crate::theme::LIKED, behind) > 3., "{name}");
            }
        }
    }

    #[test]
    fn every_theme_is_readable() {
        for (name, palette) in all() {
            for behind in [palette.background, palette.surface, palette.raised] {
                assert!(contrast(palette.text, behind) > 7., "{name}");
                assert!(contrast(palette.muted_text, behind) > 4.5, "{name}");
            }
        }
    }
}
