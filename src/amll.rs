//! Lyrics with a time for every syllable from the
//! [AMLL TTML DB](https://github.com/amll-dev/amll-ttml-db), which people made by hand and gave to
//! the public. It has few songs, but precise ones. It is told the song's Spotify ID, nothing else.

use std::{sync::LazyLock, time::Duration};

use reqwest::{Client, StatusCode};
use roxmltree::{Document, Node};

use crate::spotify::{Line, Lyrics, Sung, Words};

const FILES: &str = "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/main/spotify-lyrics";
const PATIENCE: Duration = Duration::from_secs(8);
pub const NAME: &str = "AMLL";

static CLIENT: LazyLock<Client> = LazyLock::new(Client::new);

/// The lyrics of the song with this Spotify ID.
pub async fn find(id: &str) -> Result<Option<Lyrics>, String> {
    let answer = async {
        let request = CLIENT.get(format!("{FILES}/{id}.ttml"));
        let response = request.timeout(PATIENCE).send().await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let text = response.error_for_status()?.text().await?;
        Ok(Some(text))
    };
    let text = answer
        .await
        // Without the address, which says what the person listens to.
        .map_err(|error: reqwest::Error| error.without_url().to_string())?;
    let Some(text) = text else { return Ok(None) };
    let lines = read(&text).ok_or("the lyrics make no sense")?;
    Ok((!lines.is_empty()).then(|| Lyrics {
        words: Words::Timed(lines),
        credit: NAME.into(),
    }))
}

/// Reads TTML, where a paragraph is a line and holds a span for each syllable.
fn read(ttml: &str) -> Option<Vec<Line>> {
    let document = Document::parse(ttml).ok()?;
    let paragraphs = document
        .descendants()
        .filter(|node| node.tag_name().name() == "p");
    let mut lines: Vec<Line> = paragraphs.filter_map(line).collect();
    lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    Some(lines)
}

fn line(paragraph: Node) -> Option<Line> {
    let (mut text, mut sung) = (String::new(), Vec::new());
    for node in paragraph.children() {
        // Background voices, translations and pronunciations have a role.
        if node
            .attributes()
            .any(|attribute| attribute.name() == "role")
        {
            continue;
        }
        let words = node.text().unwrap_or_default();
        // Line breaks only format the file.
        if words.trim().is_empty() && words.contains('\n') {
            continue;
        }
        let words = if text.is_empty() || text.ends_with(' ') {
            words.trim_start()
        } else {
            words
        };
        let start = text.len() + (words.len() - words.trim_start().len());
        let end = text.len() + words.trim_end().len();
        text.push_str(words);
        if let (Some(from), Some(to)) = (time(node, "begin"), time(node, "end"))
            && start < end
        {
            sung.push(Sung {
                bytes: start..end,
                start: from,
                end: to,
            });
        }
    }
    text.truncate(text.trim_end().len());
    let start = time(paragraph, "begin")?;
    (!text.is_empty()).then(|| Line {
        end: time(paragraph, "end"),
        sung,
        ..Line::new(start, &text)
    })
}

/// Reads "1:02:03.4", "02:03.4" and "3.4".
fn time(node: Node, name: &str) -> Option<f32> {
    let parts = node.attribute(name)?.trim_end_matches('s').split(':');
    let mut total = 0.;
    for part in parts {
        total = total * 60. + part.parse::<f32>().ok()?;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllables_are_read_and_other_voices_left_out() {
        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
            <p begin="01:10.500" end="01:12"><span begin="01:10.500" end="01:11">Test</span><span begin="01:11" end="01:11.5">ing </span><span begin="01:11.5" end="01:12">it</span><span ttm:role="x-bg" begin="1:11" end="1:12"><span begin="1:11" end="1:12">(echo)</span></span></p>
            <p begin="5.5" end="6"><span begin="5.5" end="6">First</span> <span begin="6" end="6.5">one</span></p>
        </div></body></tt>"#;
        let lines = read(ttml).unwrap();
        assert_eq!(&*lines[0].text, "First one");
        assert_eq!(&*lines[1].text, "Testing it");
        assert_eq!((lines[1].start, lines[1].end), (70.5, Some(72.)));
        let sung = |line: &Line| -> Vec<String> {
            let parts = line.sung.iter().map(|part| part.bytes.clone());
            parts.map(|bytes| line.text[bytes].to_owned()).collect()
        };
        assert_eq!(sung(&lines[0]), ["First", "one"]);
        assert_eq!(sung(&lines[1]), ["Test", "ing", "it"]);
        assert_eq!(read("nonsense"), None);
    }
}
