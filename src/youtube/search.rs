//! Finding the YouTube video that is the same recording as a song.

use std::{collections::HashSet, sync::LazyLock, time::Duration};

use reqwest::Client;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::Error;

const SEARCH: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
const CLIENT_VERSION: &str = "1.20260707.12.00";
/// Limits results to songs, which leaves out music videos with their intros and noises.
const ONLY_SONGS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA==";
const PATIENCE: Duration = Duration::from_secs(15);
/// The same recording is as long everywhere, give or take some silence.
const LENGTH_TOLERANCE: f32 = 8.;
/// These make it another recording, unless both titles have them.
const VERSIONS: [&str; 12] = [
    "live",
    "remix",
    "karaoke",
    "instrumental",
    "acoustic",
    "cover",
    "sped",
    "slowed",
    "nightcore",
    "demo",
    "acapella",
    "mix",
];

static CLIENT: LazyLock<Client> = LazyLock::new(Client::new);

/// The song to find.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    /// Length in seconds.
    pub duration: f32,
}

#[derive(Debug, PartialEq)]
struct Candidate {
    video: String,
    title: String,
    artists: String,
    album: String,
    duration: f32,
}

/// The ID of the video.
pub async fn find(wanted: &Wanted) -> Result<String, Error> {
    let mut queries = queries(wanted).into_iter();
    let first = queries.next().unwrap_or_default();
    if let Some(found) = best(wanted, search(&first).await?) {
        return Ok(found.video);
    }
    // The first one is nearly always enough. The others are asked at the same time.
    let others: Vec<_> = queries
        .map(|query| Asking(tokio::spawn(async move { search(&query).await })))
        .collect();
    for mut other in others {
        let results = (&mut other.0).await;
        let results = results.map_err(|error| Error::Failed(error.to_string()))??;
        if let Some(found) = best(wanted, results) {
            return Ok(found.video);
        }
    }
    Err(Error::NotFound)
}

/// Stops asking once the answer does not matter any more.
struct Asking(JoinHandle<Result<Vec<Candidate>, Error>>);

impl Drop for Asking {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// What to search for until the song is among the results, the most promising first.
///
/// For "Someone (Old Name)" YouTube can leave out the very song, but it finds it with either name.
fn queries(wanted: &Wanted) -> Vec<String> {
    let title = &wanted.title;
    let artist = wanted.artists.first().map_or("", String::as_str);
    let mut queries = vec![format!("{artist} {title}")];
    if let Some((name, other)) = artist.split_once(" (") {
        queries.push(format!("{name} {title}"));
        queries.push(format!("{} {title}", other.trim_end_matches(')')));
    }
    if !wanted.album.is_empty() {
        queries.push(format!("{title} {}", wanted.album));
    }
    queries
}

async fn search(query: &str) -> Result<Vec<Candidate>, Error> {
    let question = json!({
        "context": { "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": CLIENT_VERSION,
            "hl": "en",
        } },
        "query": query,
        "params": ONLY_SONGS,
    });
    let request = CLIENT
        .post(SEARCH)
        .header("Content-Type", "application/json")
        .timeout(PATIENCE)
        .body(question.to_string());
    let answer = async { request.send().await?.error_for_status()?.bytes().await }
        .await
        .map_err(|error| Error::Failed(format!("YouTube search failed: {error}")))?;
    let answer = serde_json::from_slice(&answer)
        .map_err(|error| Error::Failed(format!("YouTube search made no sense: {error}")))?;
    let mut candidates = Vec::new();
    collect(&answer, &mut candidates);
    Ok(candidates)
}

/// Finds the results wherever they are, since the page around them changes now and then.
fn collect(answer: &Value, found: &mut Vec<Candidate>) {
    match answer {
        Value::Object(fields) => {
            for (name, value) in fields {
                if name == "musicResponsiveListItemRenderer" {
                    found.extend(candidate(value));
                } else {
                    collect(value, found);
                }
            }
        }
        Value::Array(values) => values.iter().for_each(|value| collect(value, found)),
        _ => {}
    }
}

fn candidate(row: &Value) -> Option<Candidate> {
    let column = |index: usize| -> Option<String> {
        let column = &row["flexColumns"][index]["musicResponsiveListItemFlexColumnRenderer"];
        let runs = column["text"]["runs"].as_array()?;
        Some(runs.iter().filter_map(|run| run["text"].as_str()).collect())
    };
    // Reads "Artist & Artist • Album • 3:45".
    let details = column(1)?;
    let mut details: Vec<&str> = details.split(" • ").collect();
    let duration = seconds(details.pop()?)?;
    Some(Candidate {
        video: row["playlistItemData"]["videoId"].as_str()?.to_owned(),
        title: column(0)?,
        artists: details.first()?.to_string(),
        album: details.get(1).copied().unwrap_or_default().to_owned(),
        duration,
    })
}

/// Reads "3:45" and "1:02:03".
fn seconds(text: &str) -> Option<f32> {
    if !text.contains(':') {
        return None;
    }
    let total = text.split(':').try_fold(0u32, |total, part| {
        Some(total.checked_mul(60)? + part.trim().parse::<u32>().ok()?)
    });
    total.map(|total| total as f32)
}

fn best(wanted: &Wanted, candidates: Vec<Candidate>) -> Option<Candidate> {
    let mut best = None;
    for (rank, candidate) in candidates.into_iter().enumerate() {
        // YouTube's own order only settles what is otherwise the same.
        let Some(score) = score(wanted, &candidate).map(|score| score - rank as f32 * 0.01) else {
            continue;
        };
        if best.as_ref().is_none_or(|(highest, _)| score > *highest) {
            best = Some((score, candidate));
        }
    }
    best.map(|(_, candidate)| candidate)
}

/// How sure it is that both are the same recording, or nothing if they are not.
fn score(wanted: &Wanted, candidate: &Candidate) -> Option<f32> {
    let difference = (wanted.duration - candidate.duration).abs();
    if difference > LENGTH_TOLERANCE {
        return None;
    }
    let title = similarity(&words(main(&wanted.title)), &words(main(&candidate.title)));
    if title < 0.5 {
        return None;
    }
    let (all, theirs) = (words(&wanted.title), words(&candidate.title));
    if VERSIONS
        .iter()
        .any(|&version| all.contains(version) != theirs.contains(version))
    {
        return None;
    }
    let artists = words(&candidate.artists);
    let same_artist = wanted.artists.iter().any(|artist| {
        let artist = words(artist);
        !artist.is_empty() && artist.is_subset(&artists)
    });
    // Names in another script never match, so then everything else has to.
    if !same_artist && (title < 1. || difference > 2.) {
        return None;
    }
    let album = similarity(&words(&wanted.album), &words(&candidate.album));
    Some(title + f32::from(same_artist) + album * 0.3 - difference * 0.1)
}

/// The title without "(feat. Someone)", "[Remastered]" or "- Radio Edit".
fn main(title: &str) -> &str {
    let end = [" (", " [", " - "]
        .iter()
        .filter_map(|start| title.find(start))
        .min();
    &title[..end.unwrap_or(title.len())]
}

fn words(text: &str) -> HashSet<String> {
    text.to_lowercase()
        .replace(['\'', '’'], "")
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// From 0 for nothing in common to 1 for the same words.
fn similarity(a: &HashSet<String>, b: &HashSet<String>) -> f32 {
    let all = a.union(b).count();
    if all == 0 {
        return 0.;
    }
    a.intersection(b).count() as f32 / all as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(title: &str, artist: &str, duration: f32) -> Wanted {
        Wanted {
            title: title.into(),
            artists: vec![artist.into()],
            album: "Album".into(),
            duration,
        }
    }

    fn result(title: &str, artists: &str, duration: f32) -> Candidate {
        Candidate {
            video: format!("{title}/{artists}/{duration}"),
            title: title.into(),
            artists: artists.into(),
            album: "Album".into(),
            duration,
        }
    }

    fn picked(wanted: &Wanted, results: Vec<Candidate>) -> Option<String> {
        best(wanted, results).map(|best| best.video)
    }

    #[test]
    fn results_are_read_from_wherever_they_are() {
        let text = |text: &str| {
            json!({ "musicResponsiveListItemFlexColumnRenderer":
                { "text": { "runs": [{ "text": text }] } } })
        };
        let answer = json!({ "some": [{ "where": { "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": "id" },
            "flexColumns": [text("Song"), text("A & B • Album • 1:02:03")],
        } } }, { "musicResponsiveListItemRenderer": { "flexColumns": [text("An artist")] } }] });
        let mut found = Vec::new();
        collect(&answer, &mut found);
        assert_eq!(
            found,
            [Candidate {
                video: "id".into(),
                title: "Song".into(),
                artists: "A & B".into(),
                album: "Album".into(),
                duration: 3723.,
            }]
        );
    }

    #[test]
    fn both_names_of_an_artist_are_searched_for() {
        assert_eq!(
            queries(&wanted("Song", "Someone (Old Name)", 200.)),
            [
                "Someone (Old Name) Song",
                "Someone Song",
                "Old Name Song",
                "Song Album"
            ]
        );
        assert_eq!(
            queries(&wanted("Song", "Band", 200.)),
            ["Band Song", "Song Album"]
        );
    }

    #[test]
    fn other_versions_and_other_artists_are_not_the_song() {
        let wanted = wanted("One More Time", "Daft Punk", 320.);
        let results = vec![
            result("One More Time (Live)", "Daft Punk", 320.),
            result("One More Time", "Tribute Band", 326.),
            result("One More Time", "Daft Punk", 230.),
            result("Aerodynamic", "Daft Punk", 320.),
            result("One More Time (Radio Edit)", "Daft Punk", 321.),
        ];
        assert_eq!(
            picked(&wanted, results).as_deref(),
            Some("One More Time (Radio Edit)/Daft Punk/321")
        );
    }

    #[test]
    fn a_live_song_stays_live() {
        let wanted = wanted("Song - Live at Home", "Band", 200.);
        let results = vec![
            result("Song", "Band", 200.),
            result("Song (Live)", "Band", 201.),
        ];
        assert_eq!(
            picked(&wanted, results).as_deref(),
            Some("Song (Live)/Band/201")
        );
    }

    #[test]
    fn a_name_in_another_script_needs_everything_else_to_match() {
        let wanted = wanted("夜に駆ける", "YOASOBI", 260.);
        assert!(picked(&wanted, vec![result("夜に駆ける", "ヨアソビ", 261.)]).is_some());
        assert!(picked(&wanted, vec![result("夜に駆ける", "ヨアソビ", 265.)]).is_none());
    }

    #[test]
    fn nothing_similar_means_nothing() {
        assert_eq!(picked(&wanted("Song", "Band", 200.), Vec::new()), None);
        assert_eq!(seconds("2B plays"), None);
        assert_eq!(seconds("3:45"), Some(225.));
    }
}
