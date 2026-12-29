//! When the words of a line are sung, if nobody has written that down.

use std::ops::Range;

use crate::spotify::{Sung, is_wide};

/// How long singing a syllable takes at a normal pace, and at most when there is time.
const SYLLABLE: f32 = 0.23;
const SLOWEST: f32 = 1.5;
/// How much of the time until the next line is sung at most. Singers take a breath.
const SINGING: f32 = 0.9;

/// Guesses when the words of a line are sung that starts at `start`, with `room` seconds until the
/// next one. Longer words get more time, and the last one is held a little.
pub fn estimate(text: &str, start: f32, room: f32) -> Vec<Sung> {
    let words = words(text);
    let last = words.len().saturating_sub(1);
    let weight = |(ix, word): (usize, &Range<usize>)| {
        syllables(&text[word.clone()]) + if ix == last { 0.6 } else { 0. }
    };
    let weights: Vec<f32> = words.iter().enumerate().map(weight).collect();
    let total: f32 = weights.iter().sum();
    let lasts = (total * SYLLABLE * SLOWEST).min(room.max(0.) * SINGING);
    let mut at = start;
    words
        .into_iter()
        .zip(weights)
        .map(|(bytes, weight)| {
            let start = at;
            at += lasts * weight / total;
            Sung {
                bytes,
                start,
                end: at,
            }
        })
        .collect()
}

/// Roughly, by counting groups of vowels. Other scripts go by their length.
fn syllables(word: &str) -> f32 {
    let is_vowel = |c: char| "aeiouyáàâäãåéèêëíìîïóòôöõøúùûüæœ".contains(c);
    let (mut groups, mut in_group) = (0, false);
    for letter in word.to_lowercase().chars() {
        let vowel = is_vowel(letter);
        groups += usize::from(vowel && !in_group);
        in_group = vowel;
    }
    if groups == 0 {
        groups = word.chars().count().div_ceil(3);
    }
    groups as f32
}

/// Where the words are. Languages without spaces are taken letter by letter.
fn words(text: &str) -> Vec<Range<usize>> {
    let spaced = text.contains(char::is_whitespace) || !text.chars().any(is_wide);
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut apart = true;
    for (start, letter) in text.char_indices() {
        let end = start + letter.len_utf8();
        if letter.is_whitespace() {
            apart = true;
            continue;
        }
        match words.last_mut() {
            Some(word) if !apart && spaced => word.end = end,
            _ => words.push(start..end),
        }
        apart = false;
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_and_other_scripts_go_letter_by_letter() {
        let found = |text: &'static str| -> Vec<&str> {
            words(text).into_iter().map(|range| &text[range]).collect()
        };
        assert_eq!(found("two  words"), ["two", "words"]);
        assert_eq!(found("été"), ["été"]);
        assert_eq!(found("日本"), ["日", "本"]);
        assert!(found("").is_empty());
    }

    #[test]
    fn longer_words_take_longer_and_all_fit_before_the_next_line() {
        let sung = estimate("a wonderful day", 10., 1.);
        let lasts: Vec<f32> = sung.iter().map(|part| part.end - part.start).collect();
        assert!(lasts[1] > lasts[0] * 2. && lasts[2] > lasts[0]);
        assert_eq!(sung[0].start, 10.);
        assert!(sung[2].end < 11.);
        // With much time, the words are not stretched over all of it.
        assert!(estimate("a wonderful day", 10., 30.)[2].end < 13.);
        assert!(estimate("", 10., 1.).is_empty());
    }
}
