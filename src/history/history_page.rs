use std::{ops::Range, sync::Arc};

use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike};
use gpui_kit::{
    AnyElement, Context, Div, Entity, FontWeight, SharedString, UniformListScrollHandle, Window,
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        scroll::ScrollableElement,
        v_flex,
    },
    div,
    prelude::*,
    px, retain_all, uniform_list,
};

use super::{History, plays::Play};
use crate::{
    library::{
        Library, SongMenu, head_start, message, names_skeleton, row_end, sign_in_first, song_album,
        song_cover, song_like, song_names, song_row, try_again,
    },
    player::{Playback, observe_song},
    ui::heading,
};

/// Titles are fetched for this many rows at a time.
const CHUNK: usize = 50;
/// How many songs play on after the one that was pressed.
const MOST_AT_ONCE: usize = 500;

/// Everything that was played, the latest first.
pub struct HistoryPage {
    history: Entity<History>,
    library: Entity<Library>,
    playback: Entity<Playback>,
    rows: Vec<Row>,
    /// Something played since. It is only looked at when the page is in view.
    is_stale: bool,
    scroll: UniformListScrollHandle,
}

enum Row {
    Day(SharedString),
    Song(Play),
}

impl HistoryPage {
    pub fn new(
        history: Entity<History>,
        library: Entity<Library>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        observe_song(&playback, cx);
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        cx.observe(&history, |this, _, cx| this.recount(cx))
            .detach();
        Self {
            history,
            library,
            playback,
            rows: Vec::new(),
            is_stale: true,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// Shows it from the top, for when someone comes here.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.scroll = UniformListScrollHandle::new();
        self.history.update(cx, |history, _| history.ask_again());
        self.recount(cx);
    }

    fn recount(&mut self, cx: &mut Context<Self>) {
        self.is_stale = true;
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.rows = rows(self.history.read(cx).plays(), Local::now().date_naive());
    }

    /// Plays from this song on, or pauses and resumes it if it is the current one.
    fn play_song(&mut self, row: usize, cx: &mut Context<Self>) {
        let songs = self.rows[row..].iter().filter_map(|row| match row {
            Row::Song(play) => Some(play.uri.clone()),
            Row::Day(_) => None,
        });
        let songs: Arc<[String]> = songs.take(MOST_AT_ONCE).collect();
        if songs.is_empty() {
            return;
        }
        self.playback.update(cx, |playback, cx| {
            playback.play_or_pause(songs, 0);
            cx.notify();
        });
    }

    fn look_up(&self, view: &Range<usize>, cx: &mut Context<Self>) {
        let first = view.start / CHUNK * CHUNK;
        let last = view.end.next_multiple_of(CHUNK).min(self.rows.len());
        let rows = &self.rows[first.min(last)..last];
        let uris = rows.iter().filter_map(|row| match row {
            Row::Song(play) => Some(&*play.uri),
            Row::Day(_) => None,
        });
        self.history.update(cx, |history, cx| {
            if !history.has_failed() {
                history.look_up(uris, cx);
            }
        });
    }

    fn render_rows(
        &mut self,
        view: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.look_up(&view, cx);
        view.filter_map(|ix| Some((ix, self.rows.get(ix)?)))
            .map(|(ix, row)| match row {
                Row::Day(day) => render_day(day.clone()).into_any_element(),
                Row::Song(play) => self.render_song(ix, play, cx),
            })
            .collect()
    }

    fn render_song(&self, ix: usize, play: &Play, cx: &Context<Self>) -> AnyElement {
        let details = self.history.read(cx).songs().get(&play.uri);
        let song = details.and_then(Option::as_ref);
        let playback = self.playback.read(cx);
        let can_play = playback.can_play() && song.is_some();
        let row = song_row(("played", ix), song, can_play, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.play_song(ix, cx)))
            .on_hover(head_start(&self.playback, &play.uri))
            .child(song_cover(song, playback.is_current(&play.uri), cx));
        let menu = SongMenu {
            library: self.library.clone(),
            playback: self.playback.clone(),
            uri: play.uri.clone(),
            song: song.cloned(),
            place: None,
        };
        let row = match song {
            Some(song) => row
                .child(song_names(song, &self.library, cx))
                .child(song_album(song, &self.library, cx))
                .child(song_like(&self.library, &play.uri, cx))
                .child(row_end(time(play.at), px(64.), menu.clone(), cx)),
            None if details.is_some() => row.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child("No longer on Spotify"),
            ),
            None => row.child(names_skeleton(cx)),
        };
        menu.on_row(("swipe-played", ix), row, cx)
            .into_any_element()
    }

    fn render_contents(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.library.read(cx).is_connected() {
            return sign_in_first(
                "Sign in with Spotify to see your history",
                &self.library,
                cx,
            )
            .into_any_element();
        }
        if self.rows.is_empty() {
            return message("Songs you play show up here", cx).into_any_element();
        }
        let history = self.history.read(cx);
        if history.has_failed() && history.songs().is_empty() {
            return message("Couldn't load your history", cx)
                .child(try_again(cx.listener(|this, _, _, cx| this.open(cx))))
                .into_any_element();
        }
        let rows = cx.processor(Self::render_rows);
        div()
            .size_full()
            // The covers line up with the title, and their hover reaches past it.
            .px_6()
            .child(
                uniform_list("history", self.rows.len(), rows)
                    .size_full()
                    .track_scroll(&self.scroll),
            )
            .into_any_element()
    }
}

impl Render for HistoryPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.is_stale) {
            self.refresh(cx);
        }
        let has_songs = !self.rows.is_empty() && self.library.read(cx).is_connected();
        v_flex()
            .size_full()
            .pt_8()
            // Lets go of the covers when the page closes.
            .image_cache(retain_all("history-covers"))
            .child(
                h_flex()
                    .px_8()
                    .justify_between()
                    .child(heading("History"))
                    .when(has_songs, |this| {
                        this.child(
                            Button::new("clear-history")
                                .ghost()
                                .small()
                                .label("Clear")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    History::ask_to_clear(&this.history, window, cx);
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_contents(cx))
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

/// As tall as a song, as every row of the list has to be.
fn render_day(day: SharedString) -> Div {
    h_flex()
        .h(px(56.))
        .px_2()
        .pb_2()
        .items_end()
        .line_height(px(24.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(day)
}

/// The plays below the days they were on. The latest play is last in `plays`, and first here.
fn rows(plays: &[Play], today: NaiveDate) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut last = None;
    for play in plays.iter().rev() {
        let day = play.day();
        if last.replace(day) != Some(day) {
            rows.push(Row::Day(name(day, today).into()));
        }
        rows.push(Row::Song(play.clone()));
    }
    rows
}

fn name(day: NaiveDate, today: NaiveDate) -> String {
    match (today - day).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..7 => day.format("%A").to_string(),
        _ if day.year() == today.year() => day.format("%B %-d").to_string(),
        _ => day.format("%B %-d, %Y").to_string(),
    }
}

/// The time of day where the person is.
fn time(at: i64) -> SharedString {
    let at = DateTime::from_timestamp(at, 0).unwrap_or_default();
    clock(at.with_timezone(&Local).time()).into()
}

fn clock(time: impl Timelike) -> String {
    let (is_afternoon, hour) = time.hour12();
    let half = if is_afternoon { "PM" } else { "AM" };
    format!("{hour}:{:02} {half}", time.minute())
}

#[cfg(test)]
mod tests {
    use chrono::NaiveTime;

    use super::*;

    #[test]
    fn days_have_the_names_people_use() {
        let day = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
        let name = |then| name(then, day(2026, 12, 31));
        assert_eq!(name(day(2026, 12, 31)), "Today");
        assert_eq!(name(day(2026, 12, 30)), "Yesterday");
        assert_eq!(name(day(2026, 12, 25)), "Friday");
        assert_eq!(name(day(2026, 12, 24)), "December 24");
        assert_eq!(name(day(2025, 12, 31)), "December 31, 2025");
    }

    #[test]
    fn noon_and_midnight_are_twelve() {
        let clock = |hour, minute| clock(NaiveTime::from_hms_opt(hour, minute, 0).unwrap());
        assert_eq!(clock(0, 5), "12:05 AM");
        assert_eq!(clock(12, 0), "12:00 PM");
        assert_eq!(clock(23, 59), "11:59 PM");
    }

    #[test]
    fn each_day_is_named_once() {
        let play = |at| Play {
            uri: format!("{at}"),
            at,
            heard: 30.,
        };
        // Two days apart, so that they are other days everywhere.
        let plays = [play(0), play(60), play(2 * 86400)];
        let rows = rows(&plays, plays[2].day());
        let shown = rows.iter().map(|row| match row {
            Row::Day(day) => day.to_string(),
            Row::Song(play) => play.uri.clone(),
        });
        let shown: Vec<_> = shown.collect();
        assert_eq!(shown[..2], ["Today", "172800"]);
        assert_eq!(shown[3..], ["60", "0"]);
    }
}
