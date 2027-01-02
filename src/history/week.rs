//! What the last seven days sounded like.

use std::{cmp::Reverse, collections::HashMap};

use chrono::{Days, NaiveDate};

use super::plays::Play;
use crate::spotify::{Credit, Song};

pub const DAYS: usize = 7;

#[derive(Debug, Default, PartialEq)]
pub struct Week {
    /// How long the person listened on each day, in seconds. Today is last.
    pub days: [f32; DAYS],
    /// How often each song was played, the most played first.
    pub songs: Vec<(String, usize)>,
    /// How long they listened in the week before, if that was noted from its first day on.
    pub before: Option<f32>,
}

impl Week {
    /// The week that ends `today`, from plays of which the latest are last.
    pub fn of(plays: &[Play], today: NaiveDate) -> Self {
        let mut days = [0.; DAYS];
        let mut songs: HashMap<&str, (usize, usize)> = HashMap::new();
        let (mut before, mut is_noted) = (0., false);
        for (ix, play) in plays.iter().enumerate() {
            let ago = (today - play.day()).num_days();
            let Ok(ago) = usize::try_from(ago) else {
                continue;
            };
            is_noted |= ago >= 2 * DAYS - 1;
            if ago >= DAYS {
                if ago < 2 * DAYS {
                    before += play.heard;
                }
                continue;
            }
            days[DAYS - 1 - ago] += play.heard;
            let (count, last) = songs.entry(&play.uri).or_default();
            *count += 1;
            *last = ix;
        }
        let mut songs: Vec<_> = songs.into_iter().collect();
        // Of those played as often, the one that was on last.
        songs.sort_by_key(|(_, order)| Reverse(*order));
        let songs = songs.into_iter();
        Self {
            days,
            songs: songs
                .map(|(uri, (count, _))| (uri.to_owned(), count))
                .collect(),
            before: is_noted.then_some(before),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.songs.is_empty()
    }

    /// In seconds.
    pub fn total(&self) -> f32 {
        self.days.iter().sum()
    }

    /// How that compares to the week before, in words.
    pub fn comparison(&self) -> Option<String> {
        let more = self.total() - self.before?;
        Some(if more.abs() < 60. {
            t!("the same as last week").into()
        } else if more > 0. {
            t!("{time} more than last week", time = spoken(more))
        } else {
            t!("{time} less than last week", time = spoken(-more))
        })
    }

    /// How often each artist was played, the most played first. `songs` has what is known.
    pub fn artists(&self, songs: &HashMap<String, Option<Song>>) -> Vec<(Credit, usize)> {
        let mut artists: Vec<(Credit, usize)> = Vec::new();
        let mut places = HashMap::new();
        for (uri, count) in &self.songs {
            let Some(Some(song)) = songs.get(uri) else {
                continue;
            };
            for artist in &song.artists {
                let place = *places.entry(artist.name.clone()).or_insert_with(|| {
                    artists.push((artist.clone(), 0));
                    artists.len() - 1
                });
                artists[place].1 += count;
            }
        }
        artists.sort_by_key(|(_, count)| Reverse(*count));
        artists
    }
}

/// The first day of the week that ends `today`.
pub fn first_day(today: NaiveDate) -> NaiveDate {
    today - Days::new(DAYS as u64 - 1)
}

/// How long that is, in words.
pub fn spoken(seconds: f32) -> String {
    let in_minutes = |count: u32| match count {
        1 => t!("1 minute").to_owned(),
        _ => t!("{count} minutes", count),
    };
    let in_hours = |count: u32| match count {
        1 => t!("1 hour").to_owned(),
        _ => t!("{count} hours", count),
    };
    let minutes = (seconds / 60.).round() as u32;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => in_minutes(minutes),
        (hours, 0) => in_hours(hours),
        (hours, minutes) => format!("{} {}", in_hours(hours), in_minutes(minutes)),
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Local, TimeZone};

    use super::*;

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    /// At noon.
    fn play(uri: &str, on: u32, heard: f32) -> Play {
        let noon = day(on).and_hms_opt(12, 0, 0).unwrap();
        Play {
            uri: uri.into(),
            at: Local.from_local_datetime(&noon).unwrap().timestamp(),
            heard,
        }
    }

    #[test]
    fn a_week_is_today_and_the_six_days_before() {
        let plays = [
            play("old", 24, 500.),
            play("a", 25, 60.),
            play("b", 30, 100.),
            play("a", 31, 40.),
            play("c", 31, 5.),
        ];
        let week = Week::of(&plays, day(31));
        assert_eq!(week.days, [60., 0., 0., 0., 0., 100., 45.]);
        assert_eq!(week.total(), 205.);
        let songs = [("a".into(), 2), ("c".into(), 1), ("b".into(), 1)];
        assert_eq!(week.songs, songs);
        assert_eq!(first_day(day(31)), day(25));
        assert!(Week::of(&[], day(31)).is_empty());
    }

    #[test]
    fn a_week_is_compared_to_a_whole_one() {
        let mut plays = vec![play("a", 19, 600.), play("a", 31, 900.)];
        let comparison = |plays: &[Play]| Week::of(plays, day(31)).comparison();
        // Nobody knows what was played on the 18th.
        assert_eq!(comparison(&plays), None);
        plays.insert(0, play("a", 18, 1200.));
        let less = "15 minutes less than last week";
        assert_eq!(comparison(&plays).as_deref(), Some(less));
        plays.push(play("b", 31, 960.));
        let more = "1 minute more than last week";
        assert_eq!(comparison(&plays).as_deref(), Some(more));
    }

    #[test]
    fn everyone_on_a_song_gets_its_plays() {
        let credit = |name: &str| Credit {
            name: name.into(),
            uri: None,
        };
        let song = |artists: &[&str]| {
            Some(Song {
                title: "Song".into(),
                artists: artists.iter().map(|name| credit(name)).collect(),
                album: Credit::default(),
                duration: 100.,
                thumbnail: None,
                cover: None,
            })
        };
        let week = Week {
            songs: vec![("a".into(), 3), ("b".into(), 2), ("gone".into(), 1)],
            ..Week::default()
        };
        let songs = HashMap::from([
            ("a".into(), song(&["Queen"])),
            ("b".into(), song(&["Queen", "Bowie"])),
            ("gone".into(), None),
        ]);
        let artists = [(credit("Queen"), 5), (credit("Bowie"), 2)];
        assert_eq!(week.artists(&songs), artists);
    }

    #[test]
    fn times_are_said_in_words() {
        assert_eq!(spoken(20.), "0 minutes");
        assert_eq!(spoken(60.), "1 minute");
        assert_eq!(spoken(3600.), "1 hour");
        assert_eq!(spoken(2. * 3600. + 5. * 60.), "2 hours 5 minutes");
    }
}
