//! The words of a song, and when each line is sung.

use std::{ops::Range, sync::Arc, time::Duration};

use librespot_core::{SpotifyId, error::ErrorKind};
use librespot_protocol::extension_kind::ExtensionKind;
use serde::Deserialize;
use tokio::time::timeout;

use super::{Error, Library, library, runtime, word_times};
use crate::{amll, lrclib};

const PATIENCE: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, PartialEq)]
pub struct Lyrics {
    pub words: Words,
    /// Who provides them.
    pub credit: Arc<str>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Words {
    /// In the order they are sung.
    Timed(Vec<Line>),
    Untimed(Vec<Arc<str>>),
    /// Nobody sings.
    Instrumental,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds into the song.
    pub start: f32,
    /// When it is over, if that is known.
    pub end: Option<f32>,
    /// Empty where nobody sings for a while.
    pub text: Arc<str>,
    /// Its words or syllables in order. Empty if nobody knows when they are sung.
    pub sung: Vec<Sung>,
}

/// A part of a line, and when it is sung.
#[derive(Clone, Debug, PartialEq)]
pub struct Sung {
    /// Which part of the text it is.
    pub bytes: Range<usize>,
    pub start: f32,
    pub end: f32,
}

impl Line {
    pub fn new(start: f32, text: &str) -> Self {
        Self {
            start,
            end: None,
            text: sung(text),
            sung: Vec::new(),
        }
    }
}

impl Lyrics {
    /// Whether it is known when the words are sung, and not only the lines.
    pub fn follows_words(&self) -> bool {
        let Words::Timed(lines) = &self.words else {
            return false;
        };
        lines.iter().any(|line| !line.sung.is_empty())
    }
}

impl Library {
    /// The lyrics of the song with this URI, if anyone has them. Spotify is asked first, and others
    /// if it has none that follow the music.
    pub async fn lyrics(self, uri: String) -> Result<Option<Lyrics>, Error> {
        runtime::spawn(async move {
            let ours = match timeout(PATIENCE, self.spotify_lyrics(&uri)).await {
                Ok(answer) => answer,
                Err(_) => Err(Error::TimedOut),
            };
            if let Ok(Some(lyrics)) = &ours
                && !matches!(lyrics.words, Words::Untimed(_))
            {
                return ours;
            }
            if let Err(error) = &ours {
                log::warn!("Could not get lyrics from Spotify: {error}");
            }
            let (precise, theirs) = tokio::join!(amll_lyrics(&uri), self.lrclib_lyrics(&uri));
            if let Some(precise) = precise {
                return Ok(Some(precise));
            }
            match (ours, theirs) {
                (Ok(Some(untimed)), Ok(Some(other)))
                    if matches!(other.words, Words::Untimed(_)) =>
                {
                    Ok(Some(untimed))
                }
                (_, Ok(Some(lyrics))) => Ok(Some(lyrics)),
                (Ok(ours), Ok(None)) => Ok(ours),
                // Often it only means that Spotify has none for this account.
                (Err(_), Ok(None)) => Ok(None),
                (Ok(Some(untimed)), Err(_)) => Ok(Some(untimed)),
                (_, Err(error)) => Err(error),
            }
        })
        .await
    }

    /// The same lyrics with the times of the words, if anyone has them.
    pub async fn word_times(self, uri: String, ours: Lyrics) -> Result<Option<Lyrics>, Error> {
        runtime::spawn(async move {
            let Words::Timed(lines) = &ours.words else {
                return Ok(None);
            };
            let fit = |theirs: Option<Lyrics>| {
                let theirs = theirs.filter(Lyrics::follows_words)?;
                let Words::Timed(timed) = &theirs.words else {
                    return None;
                };
                Some(Lyrics {
                    words: Words::Timed(word_times::fit(lines, timed)?),
                    credit: t!(
                        "{source}, word times from {other}",
                        source = ours.credit,
                        other = theirs.credit
                    )
                    .into(),
                })
            };
            if let Some(fitted) = fit(amll_lyrics(&uri).await) {
                return Ok(Some(fitted));
            }
            // It would have come with them.
            if &*ours.credit == lrclib::NAME {
                return Ok(None);
            }
            Ok(fit(self.lrclib_lyrics(&uri).await?))
        })
        .await
    }

    async fn spotify_lyrics(&self, uri: &str) -> Result<Option<Lyrics>, Error> {
        let Some(id) = song_id(uri) else {
            return Ok(None);
        };
        let id = SpotifyId::from_base62(id)?;
        match self.0.spclient().get_lyrics(&id).await {
            Ok(answer) => parse(&answer).map(Some),
            Err(error) if error.kind == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    async fn lrclib_lyrics(&self, uri: &str) -> Result<Option<Lyrics>, Error> {
        let uris = [uri.to_owned()];
        let found = self.describe(ExtensionKind::TRACK_V4, &uris, library::song);
        let Some(song) = found.await?.into_iter().next().flatten() else {
            return Ok(None);
        };
        lrclib::find(&song).await.map_err(Error::Unavailable)
    }
}

fn song_id(uri: &str) -> Option<&str> {
    uri.strip_prefix("spotify:track:")
}

async fn amll_lyrics(uri: &str) -> Option<Lyrics> {
    amll::find(song_id(uri)?).await.unwrap_or_else(|error| {
        log::warn!("Could not get lyrics from AMLL: {error}");
        None
    })
}

#[derive(Deserialize)]
struct Answer {
    lyrics: Sheet,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sheet {
    sync_type: String,
    lines: Vec<SheetLine>,
    #[serde(default)]
    provider_display_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SheetLine {
    start_time_ms: String,
    words: String,
}

fn parse(json: &[u8]) -> Result<Lyrics, Error> {
    let answer: Answer =
        serde_json::from_slice(json).map_err(|error| Error::Unavailable(error.to_string()))?;
    let sheet = answer.lyrics;
    let words = if sheet.sync_type == "UNSYNCED" {
        Words::Untimed(sheet.lines.iter().map(|line| sung(&line.words)).collect())
    } else {
        Words::Timed(
            sheet
                .lines
                .iter()
                .map(|line| {
                    let start = line.start_time_ms.parse::<f32>().unwrap_or(0.) / 1000.;
                    Line::new(start, &line.words)
                })
                .collect(),
        )
    };
    let credit = match sheet.provider_display_name.as_str() {
        "" => "Spotify".into(),
        provider => provider.into(),
    };
    Ok(Lyrics { words, credit })
}

/// The text of a line. A lone note stands for a part without words.
pub fn sung(text: &str) -> Arc<str> {
    text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '♪' | '♫' | '♬'))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotify_says_when_each_line_is_sung() {
        let json = r#"{"lyrics":{"syncType":"LINE_SYNCED","providerDisplayName":"Someone","lines":[
            {"startTimeMs":"1500","words":"First line","syllables":[],"endTimeMs":"0"},
            {"startTimeMs":"4000","words":"♪"}]},"colors":{}}"#;
        let lyrics = parse(json.as_bytes()).unwrap();
        assert_eq!(
            lyrics.words,
            Words::Timed(vec![Line::new(1.5, "First line"), Line::new(4., "")])
        );
        assert_eq!(&*lyrics.credit, "Someone");
    }

    #[test]
    fn lyrics_without_times_are_told_apart() {
        let json =
            r#"{"lyrics":{"syncType":"UNSYNCED","lines":[{"startTimeMs":"0","words":"A"}]}}"#;
        let lyrics = parse(json.as_bytes()).unwrap();
        assert_eq!(lyrics.words, Words::Untimed(vec!["A".into()]));
        assert_eq!(&*lyrics.credit, "Spotify");
    }
}
