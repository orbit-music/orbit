//! Lays all words out on one long band, which runs around the planet.

use std::{collections::HashMap, rc::Rc};

use gpui_kit::{Font, SharedString, TextRun, Window, hsla, px};

use super::letters::Letter;
use crate::lyrics::{sweep::Curve, verses::Verse};

/// The size of the letters while they are measured. Places on the band are in these pixels.
pub const LETTERS: f32 = 100.;
/// The space between lines, and how much of the band is empty while nobody sings.
const SPACE: f32 = LETTERS * 2.4;
const BREAK: f32 = LETTERS * 20.;

/// A line of the lyrics on the band, or a break.
pub struct Line {
    /// Where on the band it begins.
    pub start: f32,
    pub width: f32,
    /// Where on the line their middles are, and how wide they are.
    pub letters: Vec<(f32, f32, Rc<Letter>)>,
    /// When each place is sung. Missing in breaks.
    pub sung: Option<Curve>,
    /// Whether it is read from right to left.
    pub leftward: bool,
}

impl Line {
    pub fn middle(&self) -> f32 {
        self.start + self.width / 2.
    }

    /// When the place this far from the line's left end is sung.
    pub fn time(&self, x: f32) -> Option<f32> {
        let x = if self.leftward { self.width - x } else { x };
        Some(self.sung.as_ref()?.at(x))
    }

    /// Where on the band the singing is.
    pub fn place(&self, time: f32) -> f32 {
        let Some(sung) = &self.sung else {
            return self.middle();
        };
        let x = sung.place(time);
        self.start + if self.leftward { self.width - x } else { x }
    }
}

pub fn lay_out(verses: &[Verse], font: &Font, window: &Window) -> Vec<Line> {
    let mut start = 0.;
    // Most letters come up many times.
    let mut known: HashMap<(String, u32), Rc<Letter>> = HashMap::new();
    let mut letter = |text: &str, width: f32| {
        let key = (text.to_owned(), width.to_bits());
        let new = || Rc::new(Letter::new(text, width, &font.family));
        known.entry(key).or_insert_with(new).clone()
    };
    let mut lines = Vec::with_capacity(verses.len());
    for verse in verses {
        let line = match &verse.text {
            Some(text) => {
                let run = TextRun {
                    len: text.len(),
                    font: font.clone(),
                    color: hsla(0., 0., 1., 1.),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                // Line breaks are not allowed here. Other white space is as long, in bytes.
                let text: SharedString = text.replace(['\n', '\r'], " ").into();
                let shaped =
                    window
                        .text_system()
                        .shape_line(text.clone(), px(LETTERS), &[run], None);
                let place = |byte: usize| f32::from(shaped.x_for_index(byte));
                line(
                    verse,
                    &text,
                    f32::from(shaped.width),
                    start,
                    place,
                    &mut letter,
                )
            }
            None => Line {
                start,
                width: BREAK,
                letters: Vec::new(),
                sung: None,
                leftward: false,
            },
        };
        start += line.width + SPACE;
        lines.push(line);
    }
    lines
}

fn line(
    verse: &Verse,
    text: &str,
    width: f32,
    start: f32,
    place: impl Fn(usize) -> f32,
    letter: &mut impl FnMut(&str, f32) -> Rc<Letter>,
) -> Line {
    let leftward = text.chars().find(|c| c.is_alphabetic());
    let leftward = leftward.is_some_and(is_leftward);
    let read = |byte: usize| {
        let x = place(byte);
        if leftward { width - x } else { x }
    };
    let mut points: Vec<(f32, f32)> = Vec::new();
    for part in &verse.sung {
        points.push((read(part.bytes.start), part.start));
        points.push((read(part.bytes.end), part.end));
    }
    if points.is_empty() {
        points = vec![(0., verse.start), (width, verse.end)];
    }
    let letters = pieces(text, &place)
        .into_iter()
        .map(|(from, to)| {
            let (a, b) = (place(from), place(to));
            let width = (a - b).abs();
            (
                (a + b) / 2.,
                width,
                letter(&text[from..to], width / LETTERS),
            )
        })
        .collect();
    Line {
        start,
        width,
        letters,
        sung: Some(Curve::new(&points)),
        leftward,
    }
}

/// Splits the text into what can be drawn on its own, without the spaces.
fn pieces(text: &str, place: &impl Fn(usize) -> f32) -> Vec<(usize, usize)> {
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    let mut before: Option<char> = None;
    for (at, letter) in text.char_indices() {
        let end = at + letter.len_utf8();
        if letter.is_whitespace() {
            before = None;
            continue;
        }
        let belongs = before.is_some_and(|before| {
            // Accents and the like take no space of their own.
            (is_joined(before) && is_joined(letter)) || (place(end) - place(at)).abs() < 0.5
        });
        match pieces.last_mut() {
            Some(last) if belongs => last.1 = end,
            _ => pieces.push((at, end)),
        }
        before = Some(letter);
    }
    pieces
}

/// Letters that change their shape next to others, as in Arabic, Hindi or Thai. Words are drawn as a
/// whole there.
fn is_joined(letter: char) -> bool {
    matches!(u32::from(letter), 0x0590..=0x109f | 0x1780..=0x18af | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
}

fn is_leftward(letter: char) -> bool {
    matches!(u32::from(letter), 0x0590..=0x08ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spotify::Sung;

    /// Lays out one line, and returns what is drawn on its own too.
    fn lay(
        text: &str,
        sung: &[(std::ops::Range<usize>, f32, f32)],
        width: f32,
        place: impl Fn(usize) -> f32,
    ) -> (Line, Vec<String>) {
        let sung = sung.iter().cloned();
        let verse = Verse {
            start: 0.,
            end: 4.,
            text: Some(SharedString::from(text.to_owned())),
            sung: sung
                .map(|(bytes, start, end)| Sung { bytes, start, end })
                .collect(),
        };
        let mut texts = Vec::new();
        let line = line(&verse, text, width, 500., place, &mut |text, width| {
            texts.push(text.to_owned());
            Rc::new(Letter::new(text, width, "sans-serif"))
        });
        (line, texts)
    }

    #[test]
    fn letters_are_on_their_own_but_joined_ones_stay_together() {
        // Every byte is 10 wide.
        let (line, texts) = lay("ab سلام", &[(0..2, 1., 2.)], 110., |byte| {
            byte as f32 * 10.
        });
        assert_eq!(texts, ["a", "b", "سلام"]);
        assert_eq!(line.letters[1].0, 15.);
        assert!(!line.leftward);
    }

    #[test]
    fn accents_stay_with_their_letter() {
        // The accent is after the e, and takes no space.
        let place = |byte: usize| (byte.min(1) * 10) as f32;
        let (_, texts) = lay("e\u{301}", &[(0..3, 1., 2.)], 10., place);
        assert_eq!(texts, ["e\u{301}"]);
    }

    #[test]
    fn the_singing_is_followed_in_the_direction_of_reading() {
        let sung = [(0..2, 1., 2.), (3..5, 3., 4.)];
        let (right, _) = lay("ab cd", &sung, 50., |byte| byte as f32 * 10.);
        assert!((right.place(0.) - 500.).abs() < 0.1);
        assert!((right.place(9.) - 550.).abs() < 0.1);
        assert!((right.time(30.).unwrap() - 3.).abs() < 0.01);
        let (left, _) = lay("אב", &[(0..4, 1., 2.)], 40., |byte| {
            40. - byte as f32 * 10.
        });
        assert!(left.leftward);
        assert!((left.place(0.) - 540.).abs() < 0.1);
        assert!((left.place(9.) - 500.).abs() < 0.1);
    }
}
