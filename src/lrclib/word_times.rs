//! Reads the times of the words from LRCLIB's own format. It is YAML, of which this only knows as
//! much as the format uses:
//!
//! ```yaml
//! lines:
//! - text: Two words
//!   start_ms: 1000
//!   end_ms: 2000
//!   words:
//!   - text: 'Two '
//!     start_ms: 1000
//!   - text: words
//!     start_ms: 1500
//! ```

use crate::spotify::{Line, Sung};

/// Nobody sings more letters in a second. Many of the times are made by programs, and some are off.
const MOST_LETTERS: f32 = 32.;
/// How many of the lines have to make sense for any of them to count.
const SOUND: f32 = 0.5;
/// How long a word lights up at most, as only the next one says when it is over.
const LONGEST: f32 = 1.8;
/// How far apart times may be that stand for the same moment.
const SAME: f32 = 0.02;

#[derive(Default)]
struct Entry {
    start: Option<f32>,
    end: Option<f32>,
    /// The text of each word, and when it starts.
    words: Vec<(String, f32)>,
}

/// Adds the times of the words to the lines they belong to, if they can be true.
pub fn add(lines: &mut [Line], file: &str) {
    let entries = read(file);
    let mut found = Vec::new();
    let mut next = 0;
    for (ix, line) in lines.iter().enumerate() {
        let same = |entry: &Entry| entry.start.is_some_and(|at| (at - line.start).abs() < SAME);
        let Some(at) = entries[next..].iter().position(same) else {
            continue;
        };
        next += at + 1;
        let entry = &entries[next - 1];
        if let Some(sung) = sung(&line.text, entry) {
            found.push((ix, sung, entry.end));
        }
    }
    let all = lines.iter().filter(|line| !line.text.is_empty()).count();
    if (found.len() as f32) < all as f32 * SOUND {
        return;
    }
    for (ix, sung, end) in found {
        (lines[ix].sung, lines[ix].end) = (sung, end);
    }
}

fn sung(text: &str, entry: &Entry) -> Option<Vec<Sung>> {
    let whole: String = entry.words.iter().map(|(word, _)| word.as_str()).collect();
    let end = entry.end?;
    if text.is_empty() || whole.trim() != text {
        return None;
    }
    // The line starts at the first letter.
    let skipped = whole.len() - whole.trim_start().len();
    let mut at = 0;
    let mut sung = Vec::new();
    for (ix, (word, start)) in entry.words.iter().enumerate() {
        let from = at + (word.len() - word.trim_start().len());
        let to = at + word.trim_end().len();
        at += word.len();
        let next = entry.words.get(ix + 1).map_or(end, |(_, start)| *start);
        if next < *start {
            return None;
        }
        if from < to {
            sung.push(Sung {
                bytes: from.checked_sub(skipped)?..to.checked_sub(skipped)?,
                start: *start,
                end: next.min(start + LONGEST),
            });
        }
    }
    let lasts = end - sung.first()?.start;
    (text.chars().count() as f32 <= lasts * MOST_LETTERS).then_some(sung)
}

fn read(file: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut word: Option<String> = None;
    let rows = file.lines().skip_while(|row| row.trim_end() != "lines:");
    for row in rows.skip(1) {
        // What comes after the lines.
        if !row.starts_with([' ', '-']) {
            break;
        }
        if row.starts_with('-') {
            entries.push(Entry::default());
            word = None;
        }
        let Some(entry) = entries.last_mut() else {
            continue;
        };
        if let Some(text) = row.strip_prefix("  - text:") {
            word = scalar(text);
            if word.is_none() {
                // One missing word would shift the others.
                entry.end = None;
                entry.words.clear();
            }
        } else if let Some(at) = row.strip_prefix("    start_ms:").and_then(seconds) {
            if let Some(word) = word.take() {
                entry.words.push((word, at));
            }
        } else if let Some(at) = row.strip_prefix("  start_ms:").and_then(seconds) {
            entry.start = Some(at);
        } else if let Some(at) = row.strip_prefix("  end_ms:").and_then(seconds) {
            entry.end = Some(at);
        }
    }
    entries
}

fn seconds(milliseconds: &str) -> Option<f32> {
    Some(milliseconds.trim().parse::<f32>().ok()? / 1000.)
}

/// The text of a value on one line.
fn scalar(value: &str) -> Option<String> {
    let value = value.trim();
    if let Some(quoted) = value.strip_prefix('\'') {
        return Some(quoted.strip_suffix('\'')?.replace("''", "'"));
    }
    if value.starts_with('"') {
        // JSON writes them the same way.
        return serde_json::from_str(value).ok();
    }
    (!value.is_empty() && !value.starts_with(['|', '>'])).then(|| value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "version: '1.0'
metadata:
  title: lines
lines:
- text: Don't stop
  start_ms: 1000
  end_ms: 2000
  words:
  - text: 'Don''t '
    start_ms: 1000
  - text: stop
    start_ms: 1600
- text: \"\\\"So\\\" far\"
  start_ms: 3000
  end_ms: 4000
  words:
  - text: \"\\\"So\\\" \"
    start_ms: 3000
  - text: far
    start_ms: 3500
plain: |
  - text: Not a line
";

    #[test]
    fn words_are_read_with_their_times() {
        let mut lines = [Line::new(1., "Don't stop"), Line::new(3., "\"So\" far")];
        add(&mut lines, FILE);
        let sung = |line: &Line| -> Vec<(String, f32, f32)> {
            let parts = line.sung.iter();
            parts
                .map(|part| {
                    (
                        line.text[part.bytes.clone()].to_owned(),
                        part.start,
                        part.end,
                    )
                })
                .collect()
        };
        assert_eq!(
            sung(&lines[0]),
            [("Don't".into(), 1., 1.6), ("stop".into(), 1.6, 2.)]
        );
        assert_eq!(sung(&lines[1])[0].0, "\"So\"");
        assert_eq!(lines[1].end, Some(4.));
    }

    #[test]
    fn impossible_times_and_other_words_do_not_count() {
        let hasty = FILE
            .replace("end_ms: 2000", "end_ms: 1100")
            .replace("1600", "1050");
        let mut lines = [Line::new(1., "Don't stop"), Line::new(3., "Something else")];
        add(&mut lines, &hasty);
        assert!(lines.iter().all(|line| line.sung.is_empty()));
        add(&mut lines, "");
        assert!(lines.iter().all(|line| line.sung.is_empty()));
    }
}
