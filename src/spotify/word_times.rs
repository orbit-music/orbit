//! Fits the times of single words from elsewhere to lyrics that only have times for lines.

use std::ops::Range;

use super::{Line, Sung};

/// How much of the lyrics has to be the same, or they are of something else.
const SAME: f32 = 0.4;
/// The same for a single line. The times of other words are filled in from those around them.
const SAME_IN_LINE: f32 = 0.7;
/// How far apart the same line may be once the start of the song is lined up, in seconds.
const APART: f32 = 1.;
/// Other recordings may have more or less silence at the start, but not this much.
const MOST_SHIFT: f32 = 6.;
/// Comparing even longer lyrics would take too long.
const MOST_WORDS: usize = 4000;

struct Word {
    /// How it is compared, without what is often written differently.
    key: String,
    line: usize,
    bytes: Range<usize>,
}

/// `ours` with the word times of `theirs`, unless they are too different. The lines may be split in
/// other places.
pub fn fit(ours: &[Line], theirs: &[Line]) -> Option<Vec<Line>> {
    let (our_words, their_words) = (words(ours), words(theirs));
    if our_words.len().max(their_words.len()) > MOST_WORDS {
        return None;
    }
    let matches = align(&our_words, &their_words);
    let matched = matches.iter().flatten().count();
    if matched == 0 || (matched as f32) < our_words.len() as f32 * SAME {
        return None;
    }
    // The parts of each of our words, where theirs is the same.
    let times: Vec<Vec<Sung>> = our_words
        .iter()
        .zip(&matches)
        .map(|(word, other)| {
            let Some(other) = other.map(|ix| &their_words[ix]) else {
                return Vec::new();
            };
            let (text, line) = (&ours[word.line].text, &theirs[other.line]);
            parts(&text[word.bytes.clone()], word, other, line)
        })
        .collect();

    let mut lines = ours.to_vec();
    let mut firsts: Vec<Range<usize>> = Vec::new();
    for (ix, word) in our_words.iter().enumerate() {
        match firsts.last_mut() {
            Some(range) if our_words[range.start].line == word.line => range.end = ix + 1,
            _ => firsts.push(ix..ix + 1),
        }
    }
    let mut shifts: Vec<f32> = firsts
        .iter()
        .filter_map(|range| {
            let line = &ours[our_words[range.start].line];
            Some(line.start - times[range.start].first()?.start)
        })
        .collect();
    shifts.sort_by(f32::total_cmp);
    let shift = *shifts.get(shifts.len() / 2)?;
    if shift.abs() > MOST_SHIFT {
        return None;
    }
    let mut any = false;
    for range in firsts {
        let line = &mut lines[our_words[range.start].line];
        if let Some(sung) = fill(&our_words[range.clone()], &times[range], shift)
            && (sung[0].start - line.start).abs() <= APART
        {
            line.sung = sung;
            any = true;
        }
    }
    any.then_some(lines)
}

/// The times of a line, with those that are missing filled in between their neighbors.
fn fill(words: &[Word], times: &[Vec<Sung>], shift: f32) -> Option<Vec<Sung>> {
    let known = times.iter().filter(|parts| !parts.is_empty()).count();
    if (known as f32) < words.len() as f32 * SAME_IN_LINE || times.first()?.is_empty() {
        return None;
    }
    let mut sung: Vec<Sung> = Vec::new();
    for (ix, (word, parts)) in words.iter().zip(times).enumerate() {
        if !parts.is_empty() {
            sung.extend(parts.iter().map(|part| Sung {
                bytes: part.bytes.clone(),
                start: part.start + shift,
                end: part.end + shift,
            }));
            continue;
        }
        let start = sung.last()?.end;
        let missing = times[ix..].iter().take_while(|parts| parts.is_empty());
        let missing = missing.count();
        let next = times.get(ix + missing).and_then(|parts| parts.first());
        let end = next.map_or(start + 0.3 * missing as f32, |part| part.start + shift);
        sung.push(Sung {
            bytes: word.bytes.clone(),
            start,
            end: start + (end - start).max(0.) / missing as f32,
        });
    }
    // Another chorus was meant if time goes backwards.
    let forward = |pair: &[Sung]| pair[1].start >= pair[0].start - 0.05;
    sung.windows(2).all(forward).then_some(sung)
}

/// When our word is sung, as `other` in `line` says. Syllables are kept where both are written the
/// same.
fn parts(text: &str, word: &Word, other: &Word, line: &Line) -> Vec<Sung> {
    let same = *text == line.text[other.bytes.clone()];
    let mut parts: Vec<Sung> = Vec::new();
    for part in &line.sung {
        let from = part.bytes.start.max(other.bytes.start);
        let to = part.bytes.end.min(other.bytes.end);
        if from >= to {
            continue;
        }
        // It may be sung as one with the words beside it.
        let length = part.bytes.len() as f32;
        let at = |byte: usize| {
            let along = (byte - part.bytes.start) as f32 / length;
            part.start + (part.end - part.start) * along
        };
        let (start, end) = (at(from), at(to));
        match parts.last_mut() {
            Some(whole) if !same => whole.end = end,
            _ => parts.push(Sung {
                bytes: if same {
                    let offset = |byte: usize| word.bytes.start + byte - other.bytes.start;
                    offset(from)..offset(to)
                } else {
                    word.bytes.clone()
                },
                start,
                end,
            }),
        }
    }
    parts
}

/// Finds as many of the same words in the same order as there are. Says which of `theirs` each of
/// `ours` is.
fn align(ours: &[Word], theirs: &[Word]) -> Vec<Option<usize>> {
    let width = theirs.len() + 1;
    // How many words are the same from each pair on.
    let mut same = vec![0u16; (ours.len() + 1) * width];
    for a in (0..ours.len()).rev() {
        for b in (0..theirs.len()).rev() {
            same[a * width + b] = if ours[a].key == theirs[b].key {
                same[(a + 1) * width + b + 1] + 1
            } else {
                same[(a + 1) * width + b].max(same[a * width + b + 1])
            };
        }
    }
    let mut matches = vec![None; ours.len()];
    let (mut a, mut b) = (0, 0);
    while a < ours.len() && b < theirs.len() {
        if ours[a].key == theirs[b].key {
            matches[a] = Some(b);
            (a, b) = (a + 1, b + 1);
        } else if same[(a + 1) * width + b] >= same[a * width + b + 1] {
            a += 1;
        } else {
            b += 1;
        }
    }
    matches
}

fn words(lines: &[Line]) -> Vec<Word> {
    let mut words = Vec::new();
    for (ix, line) in lines.iter().enumerate() {
        for bytes in split(&line.text) {
            let letters = line.text[bytes.clone()].chars();
            let letters = letters.filter(|c| c.is_alphanumeric());
            let key: String = letters.flat_map(char::to_lowercase).collect();
            if !key.is_empty() {
                words.push(Word {
                    key,
                    line: ix,
                    bytes,
                });
            }
        }
    }
    words
}

/// Where the words are. Each letter of scripts without spaces counts as one.
fn split(text: &str) -> Vec<Range<usize>> {
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut apart = true;
    for (start, letter) in text.char_indices() {
        let end = start + letter.len_utf8();
        let wide = is_wide(letter);
        match words.last_mut() {
            _ if letter.is_whitespace() => {}
            Some(word) if !apart && !wide => word.end = end,
            _ => words.push(start..end),
        }
        apart = letter.is_whitespace() || wide && !text[end..].starts_with(is_mark);
    }
    words
}

fn is_mark(letter: char) -> bool {
    !letter.is_alphanumeric() && !letter.is_whitespace()
}

/// Chinese, Japanese and Korean letters, each about a syllable.
pub fn is_wide(letter: char) -> bool {
    matches!(letter, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every word starts half a second after the one before.
    fn timed(start: f32, text: &str) -> Line {
        let word = |(ix, bytes)| Sung {
            bytes,
            start: start + ix as f32 * 0.5,
            end: start + ix as f32 * 0.5 + 0.4,
        };
        Line {
            sung: split(text).into_iter().enumerate().map(word).collect(),
            ..Line::new(start, text)
        }
    }

    fn starts(line: &Line) -> Vec<(&str, f32)> {
        let parts = line.sung.iter();
        parts
            .map(|part| (&line.text[part.bytes.clone()], part.start))
            .collect()
    }

    #[test]
    fn times_are_shifted_to_our_recording() {
        let ours = [Line::new(12., "One, two"), Line::new(15., "three")];
        let fitted = fit(&ours, &[timed(10., "one two"), timed(13., "Three")]).unwrap();
        assert_eq!(starts(&fitted[0]), [("One,", 12.), ("two", 12.5)]);
        assert_eq!(starts(&fitted[1]), [("three", 15.)]);
    }

    #[test]
    fn lines_may_be_split_in_other_places() {
        let ours = [
            Line::new(1., "a b"),
            Line::new(2., "c d"),
            Line::new(3., "e"),
        ];
        let fitted = fit(&ours, &[timed(1., "a b c"), timed(2.5, "d e")]).unwrap();
        assert_eq!(starts(&fitted[1]), [("c", 2.), ("d", 2.5)]);
        let ours = [Line::new(1., "日本語")];
        let fitted = fit(&ours, &[timed(1., "日 本語")]).unwrap();
        assert_eq!(starts(&fitted[0]), [("日", 1.), ("本", 1.5), ("語", 2.)]);
    }

    #[test]
    fn parts_of_words_are_kept_where_the_word_is_the_same() {
        let mut other = timed(1., "hello");
        let part = |bytes, start, end| Sung { bytes, start, end };
        other.sung = vec![part(0..3, 1., 1.2), part(3..5, 1.2, 2.)];
        let fitted = fit(&[Line::new(1., "hello")], std::slice::from_ref(&other)).unwrap();
        assert_eq!(starts(&fitted[0]), [("hel", 1.), ("lo", 1.2)]);
        let fitted = fit(&[Line::new(1., "Hello!")], &[other]).unwrap();
        assert_eq!(starts(&fitted[0]), [("Hello!", 1.)]);
    }

    #[test]
    fn a_word_that_differs_is_filled_in() {
        let ours = [Line::new(1., "a b x d")];
        let fitted = fit(&ours, &[timed(1., "a b c d")]).unwrap();
        let part = &fitted[0].sung[2];
        assert_eq!((part.start, part.end), (1.9, 2.5));
    }

    #[test]
    fn other_songs_and_lines_in_other_places_are_not_used() {
        let ours = [
            Line::new(1., "a b"),
            Line::new(5., "c d"),
            Line::new(9., "e"),
        ];
        assert_eq!(fit(&ours, &[timed(1., "x"), timed(5., "y")]), None);
        assert_eq!(fit(&ours, &[]), None);
        let far = [timed(1., "a b"), timed(5., "c d"), timed(20., "e")];
        let fitted = fit(&ours, &far).unwrap();
        assert!(!fitted[1].sung.is_empty() && fitted[2].sung.is_empty());
    }
}
