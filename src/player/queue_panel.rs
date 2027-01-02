//! What plays now and after that, beside the page.

use std::{collections::HashMap, ops::Range, time::Duration};

use gpui_kit::{
    AnyElement, Context, Div, Entity, FontWeight, Pixels, SharedString, Task,
    UniformListScrollHandle, Window,
    base::Button as Pressable,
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

use super::{Playback, ToggleQueue};
use crate::{
    library::{
        Library, Place, SONG_ROW, SongMenu, ask_to_clear_queue, head_start, names_skeleton,
        song_cover, song_names, song_row, unqueue,
    },
    spotify::{Song, Spot, UpNext},
    ui::{Glyph, icon_button},
};

pub const WIDTH: Pixels = px(320.);
/// Every row is as tall as a song's.
const ROW_HEIGHT: Pixels = px(56.);
const HEADER_HEIGHT: Pixels = px(44.);
/// The space beside the backgrounds of the rows, as in the sidebar.
const GUTTER: Pixels = px(16.);
/// Titles are fetched for this many songs at a time.
const CHUNK: usize = 50;
/// How long to leave Spotify alone after it did not answer.
const RETRY_AFTER: Duration = Duration::from_secs(5);

pub struct QueuePanel {
    playback: Entity<Playback>,
    library: Entity<Library>,
    shown: Shown,
    /// By URI, and empty if Spotify no longer has the song.
    songs: HashMap<String, Option<Song>>,
    loading: Option<Task<()>>,
    scroll: UniformListScrollHandle,
}

/// The state of playback that this shows. The rest changes several times a second.
#[derive(Default, PartialEq)]
struct Shown {
    current: Option<SharedString>,
    up_next: UpNext,
    can_play: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Heading(Heading),
    Current,
    Next(Spot),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Heading {
    Now,
    Queued,
    Upcoming,
}

/// A song in the queue that is being dragged to another place.
#[derive(Clone)]
struct Dragged {
    ix: usize,
    title: SharedString,
}

impl Shown {
    fn is_outdated(&self, playback: &Playback) -> bool {
        self.current.as_ref() != playback.track().map(|track| track.uri())
            || self.up_next != *playback.up_next()
            || self.can_play != playback.is_connected()
    }

    fn read(playback: &Playback) -> Self {
        Self {
            current: playback.track().map(|track| track.uri().clone()),
            up_next: playback.up_next().clone(),
            can_play: playback.is_connected(),
        }
    }

    fn rows(&self) -> Vec<Row> {
        let UpNext { queued, upcoming } = &self.up_next;
        let mut rows = Vec::new();
        if self.current.is_some() {
            rows.extend([Row::Heading(Heading::Now), Row::Current]);
        }
        if !queued.is_empty() {
            rows.push(Row::Heading(Heading::Queued));
            rows.extend((0..queued.len()).map(|ix| Row::Next(Spot::Queued(ix))));
        }
        if !upcoming.is_empty() {
            rows.push(Row::Heading(Heading::Upcoming));
            rows.extend((0..upcoming.len()).map(|ix| Row::Next(Spot::Upcoming(ix))));
        }
        rows
    }

    /// The URI of the song in this row.
    fn uri(&self, row: Row) -> Option<&str> {
        match row {
            Row::Heading(_) => None,
            Row::Current => self.current.as_deref(),
            Row::Next(Spot::Queued(ix)) => self.up_next.queued.get(ix).map(String::as_str),
            Row::Next(Spot::Upcoming(ix)) => self.up_next.upcoming.get(ix).map(String::as_str),
        }
    }
}

impl QueuePanel {
    pub fn new(
        playback: Entity<Playback>,
        library: Entity<Library>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&playback, |this, playback, cx| {
            let playback = playback.read(cx);
            if this.shown.is_outdated(playback) {
                this.shown = Shown::read(playback);
                cx.notify();
            }
        })
        .detach();
        Self {
            shown: Shown::read(playback.read(cx)),
            playback,
            library,
            songs: HashMap::new(),
            loading: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// Fetches the titles that are missing in view and right after it.
    fn load_titles(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        if self.loading.is_some() {
            return;
        }
        let mut missing: Vec<String> = Vec::new();
        for uri in rows.iter().filter_map(|row| self.shown.uri(*row)) {
            if !self.songs.contains_key(uri) && !missing.iter().any(|other| other == uri) {
                missing.push(uri.to_owned());
            }
        }
        if missing.is_empty() {
            return;
        }
        let asked = missing.clone();
        let songs = self
            .library
            .update(cx, |library, cx| library.songs(missing, cx));
        self.loading = Some(cx.spawn(async move |this, cx| {
            let songs = songs.await;
            if let Err(error) = &songs {
                log::error!("Could not load the titles of the queue: {error}");
                cx.background_executor().timer(RETRY_AFTER).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.loading = None;
                if let Ok(songs) = songs {
                    this.songs.extend(asked.into_iter().zip(songs));
                }
                // The next ones are asked for if there are any in view.
                cx.notify();
            });
        }));
    }

    fn update_playback(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Playback)) {
        self.playback.update(cx, |playback, cx| {
            change(playback);
            cx.notify();
        });
    }

    fn render_rows(
        &mut self,
        view: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let rows = self.shown.rows();
        let nearby = view.start.min(rows.len())..(view.start + CHUNK).min(rows.len());
        self.load_titles(&rows[nearby], cx);
        let rows = rows.into_iter().enumerate();
        rows.skip(view.start)
            .take(view.len())
            .map(|(ix, row)| match row {
                Row::Heading(heading) => self.render_heading(heading, cx).into_any_element(),
                _ => self.render_song(ix, row, cx),
            })
            .collect()
    }

    fn render_heading(&self, heading: Heading, cx: &mut Context<Self>) -> Div {
        let label = match heading {
            Heading::Now => t!("Now playing"),
            Heading::Queued => t!("Next in queue"),
            Heading::Upcoming => t!("Next up"),
        };
        h_flex()
            .w_full()
            .h(ROW_HEIGHT)
            .items_end()
            .justify_between()
            .child(
                div()
                    .h(px(32.))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(cx.theme().muted_foreground)
                    .flex()
                    .items_center()
                    .child(label),
            )
            .when(heading == Heading::Queued, |this| {
                this.child(
                    Button::new("clear-queue")
                        .ghost()
                        .small()
                        .label(t!("Clear"))
                        .mb(px(4.))
                        .on_click(cx.listener(|this, _, window, cx| {
                            ask_to_clear_queue(&this.library, &this.playback, window, cx);
                        })),
                )
            })
    }

    fn render_song(&self, ix: usize, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let Some(uri) = self.shown.uri(row) else {
            return div().into_any_element();
        };
        let details = self.songs.get(uri);
        let song = details.and_then(Option::as_ref);
        let is_current = row == Row::Current;
        let menu = SongMenu {
            library: self.library.clone(),
            playback: self.playback.clone(),
            uri: uri.to_owned(),
            song: song.cloned(),
            place: match row {
                Row::Next(Spot::Queued(ix)) => Some(Place::Queue(ix)),
                _ => None,
            },
        };
        let contents = song_row(("up-next", ix), song, self.shown.can_play, cx)
            .on_hover(head_start(&self.playback, uri))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.update_playback(cx, |playback| match row {
                    Row::Next(spot) => playback.jump(spot),
                    _ => playback.toggle_play(),
                });
            }))
            .child(song_cover(song, is_current, cx))
            .child(match song {
                Some(song) => song_names(song, &self.library, cx),
                None if details.is_some() => div()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("No longer on Spotify")),
                None => names_skeleton(cx),
            });
        let contents = match row {
            Row::Next(Spot::Queued(ix)) => self.arrangeable(contents, ix, song, cx),
            _ => contents,
        };
        menu.on_row(("swipe-next", ix), contents, cx)
            .into_any_element()
    }

    /// Lets a queued song be dragged to another place, or removed.
    fn arrangeable(
        &self,
        row: Pressable,
        ix: usize,
        song: Option<&Song>,
        cx: &mut Context<Self>,
    ) -> Pressable {
        let line = cx.theme().foreground;
        let title = song.map_or(t!("Song").into(), |song| SharedString::from(&song.title));
        row.on_drag(Dragged { ix, title }, |dragged, _, _, cx| {
            cx.new(|_| dragged.clone())
        })
        // Shows where the song would go.
        .drag_over::<Dragged>(move |style, dragged, _, _| {
            let style = style.rounded_none().border_color(line);
            if dragged.ix > ix {
                style.border_t_2()
            } else {
                style.border_b_2()
            }
        })
        .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
            let from = dragged.ix;
            this.update_playback(cx, |playback| playback.reorder_queue(from, ix));
        }))
        .child(
            div()
                .flex_none()
                .opacity(0.)
                .group_hover(SONG_ROW, |style| style.opacity(1.))
                .child(
                    icon_button("unqueue", Glyph::Close, t!("Remove from the queue"), cx).on_click(
                        cx.listener(move |this, _, _, cx| {
                            // The row would play the song.
                            cx.stop_propagation();
                            unqueue(ix, &this.library, &this.playback, cx);
                        }),
                    ),
                ),
        )
    }

    fn render_empty(&self, cx: &Context<Self>) -> Div {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_1()
            .px_6()
            .pb(HEADER_HEIGHT)
            .text_center()
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(t!("Nothing here yet")),
            )
            .child(div().text_color(cx.theme().muted_foreground).child(t!(
                "Play something, or right-click a song to add it to the queue."
            )))
    }
}

impl Render for QueuePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.shown.rows().len();
        let contents = if rows == 0 {
            self.render_empty(cx).into_any_element()
        } else {
            uniform_list("up-next", rows, cx.processor(Self::render_rows))
                .size_full()
                .px(GUTTER)
                .track_scroll(&self.scroll)
                .into_any_element()
        };
        v_flex()
            .flex_none()
            .w(WIDTH)
            .h_full()
            .bg(cx.theme().sidebar)
            .text_sm()
            .child(
                h_flex()
                    .flex_none()
                    .h(HEADER_HEIGHT)
                    .mx(GUTTER)
                    .justify_between()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("Queue")),
                    )
                    .child(
                        icon_button("close-queue", Glyph::Close, t!("Close"), cx)
                            .tooltip_with_action(t!("Close"), &ToggleQueue, None)
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(ToggleQueue), cx);
                            }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    // The first heading needs less space above it than the others.
                    .mt(-px(8.))
                    .image_cache(retain_all("queue-covers"))
                    .child(contents)
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

/// What follows the pointer.
impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(220.))
            .px_3()
            .py_2()
            .truncate()
            .rounded(cx.theme().radius)
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .shadow_md()
            .child(self.title.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sections_with_songs_are_shown() {
        let mut shown = Shown::default();
        assert!(shown.rows().is_empty());
        shown.current = Some("now".into());
        shown.up_next.upcoming = vec!["a".into()];
        let upcoming = Row::Next(Spot::Upcoming(0));
        assert_eq!(
            shown.rows(),
            [
                Row::Heading(Heading::Now),
                Row::Current,
                Row::Heading(Heading::Upcoming),
                upcoming,
            ]
        );
        assert_eq!(shown.uri(upcoming), Some("a"));
        shown.up_next.queued = vec!["q".into(), "r".into()];
        assert_eq!(shown.rows().len(), 7);
        assert_eq!(shown.uri(shown.rows()[4]), Some("r"));
    }
}
