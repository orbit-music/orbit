//! What the screen shows of timed lyrics, and which part of it is being sung.

use gpui_kit::SharedString;

use super::timing::estimate;
use crate::spotify::{Line, Sung};

/// Shorter breaks are not worth pointing out.
const SHORTEST_BREAK: f32 = 4.;
/// A line lights up this much early, so it is there when it is sung.
pub const LEAD: f32 = 0.2;

#[derive(Clone, Debug, PartialEq)]
pub struct Verse {
    /// When it begins and ends, in seconds.
    pub start: f32,
    pub end: f32,
    /// Missing while nobody sings for a while.
    pub text: Option<SharedString>,
    /// When its words are sung, or else a guess.
    pub sung: Vec<Sung>,
}

pub fn verses(lines: &[Line], duration: f32) -> Vec<Verse> {
    let mut verses: Vec<Verse> = Vec::new();
    let mut add = |start: f32, end: f32, text: Option<SharedString>, sung| {
        verses.push(Verse {
            start,
            end,
            text,
            sung,
        });
    };
    let first = lines.iter().find(|line| !line.text.is_empty());
    let Some(first) = first.map(|line| line.start) else {
        return Vec::new();
    };
    if first >= SHORTEST_BREAK {
        add(0., first, None, Vec::new());
    }
    // When the break that is going on began.
    let mut silent_since = None;
    for (ix, line) in lines.iter().enumerate() {
        if line.start < first {
            continue;
        }
        if line.text.is_empty() {
            silent_since.get_or_insert(line.start);
            continue;
        }
        if let Some(since) = silent_since.take()
            && line.start - since >= SHORTEST_BREAK
        {
            add(since, line.start, None, Vec::new());
        }
        let end = lines.get(ix + 1).map_or(duration, |next| next.start);
        let sung = if line.sung.is_empty() {
            estimate(&line.text, line.start, end - line.start)
        } else {
            line.sung.clone()
        };
        let text = Some((&line.text).into());
        add(line.start, end.max(line.start), text, sung);
        silent_since = line.end;
    }
    verses
}

/// The verse to follow at this position, if it has come to one yet.
pub fn current(verses: &[Verse], position: f32) -> Option<usize> {
    verses
        .partition_point(|verse| verse.start <= position + LEAD)
        .checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: f32, text: &str) -> Line {
        Line::new(start, text)
    }

    fn shown(lines: &[Line]) -> Vec<(f32, f32, Option<String>)> {
        verses(lines, 60.)
            .into_iter()
            .map(|verse| {
                (
                    verse.start,
                    verse.end,
                    verse.text.map(|text| text.to_string()),
                )
            })
            .collect()
    }

    #[test]
    fn long_breaks_are_shown_and_short_ones_are_not() {
        let lines = [
            line(0., ""),
            line(10., "a"),
            line(12., ""),
            line(13., "b"),
            line(15., ""),
            line(16., ""),
            line(30., "c"),
        ];
        assert_eq!(
            shown(&lines),
            [
                (0., 10., None),
                (10., 12., Some("a".into())),
                (13., 15., Some("b".into())),
                (15., 30., None),
                (30., 60., Some("c".into())),
            ]
        );
    }

    #[test]
    fn a_break_also_begins_where_a_line_is_known_to_end() {
        let mut lines = [line(0., "a"), line(9., "b")];
        lines[0].end = Some(3.);
        assert_eq!(shown(&lines)[1], (3., 9., None));
        lines[0].end = Some(8.);
        assert_eq!(shown(&lines).len(), 2);
    }

    #[test]
    fn lyrics_without_words_show_nothing() {
        assert_eq!(shown(&[line(3., "")]), []);
        assert_eq!(shown(&[]), []);
    }

    #[test]
    fn the_current_verse_is_the_last_that_began() {
        let verses = verses(&[line(2., "a"), line(5., "b")], 60.);
        assert_eq!(current(&verses, 0.), None);
        assert_eq!(current(&verses, 2.), Some(0));
        assert_eq!(current(&verses, 4.7), Some(0));
        assert_eq!(current(&verses, 4.9), Some(1));
        assert_eq!(current(&verses, 59.), Some(1));
    }
}
