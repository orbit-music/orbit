//! Lyrics from [LRCLIB](https://lrclib.net), a free collection anyone can ask, for songs that
//! Spotify has no timed lyrics for. It is told the title, artist, album and length, nothing else.

mod word_times;

use std::{sync::LazyLock, time::Duration};

use reqwest::{Client, StatusCode};
use serde::{Deserialize, de::DeserializeOwned};

use crate::spotify::{Line, Lyrics, Song, Words, sung};

pub const NAME: &str = "LRCLIB";
const API: &str = "https://lrclib.net/api";
const PATIENCE: Duration = Duration::from_secs(12);
/// The same recording is as long everywhere, give or take some silence.
const LENGTH_TOLERANCE: f32 = 3.;

static CLIENT: LazyLock<Client> = LazyLock::new(Client::new);

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Entry {
    duration: Option<f32>,
    instrumental: Option<bool>,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
    /// The same once more, for some songs with the times of the words.
    lyricsfile: Option<String>,
}

pub async fn find(song: &Song) -> Result<Option<Lyrics>, String> {
    let artist = song.artists.first().map_or("", |artist| &*artist.name);
    let length = song.duration.round().to_string();
    let exact = [
        ("track_name", &*song.title),
        ("artist_name", artist),
        ("album_name", &*song.album.name),
        ("duration", &length),
    ];
    let similar = [
        ("track_name", bare_title(&song.title)),
        ("artist_name", artist),
    ];
    // Another entry for the same recording may know more.
    let (exact, similar) = tokio::join!(
        ask::<Entry>("get", &exact),
        ask::<Vec<Entry>>("search", &similar)
    );
    let (exact, similar) = match (exact, similar) {
        (Err(error), Err(_)) => return Err(error),
        (exact, similar) => (exact.ok().flatten(), similar.ok().flatten()),
    };
    let entries: Vec<Entry> = exact
        .into_iter()
        .chain(similar.unwrap_or_default())
        .collect();
    Ok(best(&entries, song.duration))
}

/// The answer, or nothing if there is none.
async fn ask<T: DeserializeOwned>(
    what: &str,
    question: &[(&str, &str)],
) -> Result<Option<T>, String> {
    let answer = async {
        let request = CLIENT.get(format!("{API}/{what}")).query(question);
        let response = request.timeout(PATIENCE).send().await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let bytes = response.error_for_status()?.bytes().await?;
        Ok(Some(bytes))
    };
    let bytes = answer
        .await
        // Without the address, which says what the person listens to.
        .map_err(|error: reqwest::Error| error.without_url().to_string())?;
    let read = |bytes: &[u8]| serde_json::from_slice(bytes).map_err(|error| error.to_string());
    bytes.as_deref().map(read).transpose()
}

/// Lyrics of the same recording, preferably with times, and best with those of the words.
fn best(entries: &[Entry], duration: f32) -> Option<Lyrics> {
    let same = entries.iter().filter(|entry| {
        let length = entry.duration;
        length.is_some_and(|length| (length - duration).abs() <= LENGTH_TOLERANCE)
    });
    same.filter_map(lyrics)
        .min_by_key(|lyrics| match lyrics.words {
            Words::Timed(_) if lyrics.follows_words() => 0,
            Words::Timed(_) => 1,
            Words::Untimed(_) => 2,
            Words::Instrumental => 3,
        })
}

fn lyrics(entry: &Entry) -> Option<Lyrics> {
    let timed = entry.synced_lyrics.as_deref().map(timed_lines);
    let words = match (timed, &entry.plain_lyrics) {
        (Some(mut lines), _) if !lines.is_empty() => {
            if let Some(file) = &entry.lyricsfile {
                word_times::add(&mut lines, file);
            }
            Words::Timed(lines)
        }
        (_, Some(plain)) if !plain.trim().is_empty() => {
            Words::Untimed(plain.trim().lines().map(sung).collect())
        }
        _ if entry.instrumental == Some(true) => Words::Instrumental,
        _ => return None,
    };
    Some(Lyrics {
        words,
        credit: NAME.into(),
    })
}

/// Reads the LRC format: `[mm:ss.xx] text`, where a line that repeats has several times.
fn timed_lines(lrc: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for line in lrc.lines() {
        let (mut rest, mut times) = (line.trim(), Vec::new());
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some(time) = seconds(tag) else { break };
            times.push(time);
            rest = after.trim_start();
        }
        lines.extend(times.into_iter().map(|start| Line::new(start, rest)));
    }
    lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    lines
}

fn seconds(tag: &str) -> Option<f32> {
    let (minutes, seconds) = tag.split_once(':')?;
    Some(minutes.parse::<u32>().ok()? as f32 * 60. + seconds.parse::<f32>().ok()?)
}

/// The title without what only some collections add, like the year of a remaster or guests.
fn bare_title(title: &str) -> &str {
    let end = [" - ", " (feat", " (with", " [feat"]
        .iter()
        .filter_map(|addition| title.find(addition))
        .min();
    title[..end.unwrap_or(title.len())].trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_and_put_in_order() {
        let lines =
            timed_lines("[ar:Someone]\n[01:02.50] Later\n[00:01.00][02:00.00] Twice\n[00:09.10]");
        let read: Vec<_> = lines.iter().map(|line| (line.start, &*line.text)).collect();
        assert_eq!(
            read,
            [(1., "Twice"), (9.1, ""), (62.5, "Later"), (120., "Twice")]
        );
    }

    #[test]
    fn only_lyrics_of_the_same_recording_count_and_times_are_better() {
        let entry = |duration, timed: bool| Entry {
            duration: Some(duration),
            plain_lyrics: Some("Plain".into()),
            synced_lyrics: timed.then(|| "[00:01.00] Timed".into()),
            ..Default::default()
        };
        let entries = [entry(200., false), entry(202., true)];
        assert!(matches!(
            best(&entries, 201.).unwrap().words,
            Words::Timed(_)
        ));
        assert!(matches!(
            best(&entries, 198.).unwrap().words,
            Words::Untimed(_)
        ));
        assert_eq!(best(&entries, 300.), None);
    }

    #[test]
    fn missing_details_do_not_spoil_the_answer() {
        let json = r#"[{"duration":null,"instrumental":null,"syncedLyrics":null},
            {"duration":10.0,"instrumental":false,"syncedLyrics":"[00:01.00] A"}]"#;
        let entries: Vec<Entry> = serde_json::from_str(json).unwrap();
        assert!(best(&entries, 10.).is_some());
    }

    #[test]
    fn additions_to_a_title_are_left_out() {
        assert_eq!(bare_title("Song - Remastered 2011"), "Song");
        assert_eq!(bare_title("Song (feat. Someone) - Edit"), "Song");
        assert_eq!(bare_title("(Not) A Song"), "(Not) A Song");
    }
}
