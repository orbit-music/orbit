//! The parts of the app's palette that its list of themes uses, without GPUI.

pub struct Palette {
    pub appearance: Appearance,
    pub background: Color,
    pub surface: Color,
    pub raised: Color,
    pub text: Color,
    pub muted_text: Color,
    pub accent: Color,
    pub seek_bar: Gradient,
    pub art: Gradient,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    Dark,
    Light,
}

#[derive(Clone, Copy)]
pub struct Color(pub u32);

pub struct Gradient(pub Vec<Color>);

impl Gradient {
    pub fn new(colors: impl IntoIterator<Item = u32>) -> Self {
        Self(colors.into_iter().map(Color).collect())
    }
}
