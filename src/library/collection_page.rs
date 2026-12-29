use std::{collections::HashMap, ops::Range, sync::Arc, time::Duration};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, Context, Div, Entity, EventEmitter, Pixels,
    SharedString, Task, UniformListScrollHandle, Window,
    base::Button as Pressable,
    component::{
        ActiveTheme, Disableable, Icon,
        button::{Button, ButtonVariants},
        h_flex,
        scroll::ScrollableElement,
        v_flex,
    },
    div,
    prelude::*,
    px, retain_all, uniform_list,
};

use super::{
    Library, artwork,
    library_page::{message, try_again},
    song_row::{
        ROW_COVER, current_mark, names_skeleton, song_album, song_cover, song_length, song_names,
        song_row, song_skeleton,
    },
};
use crate::{
    player::{Playback, observe_song},
    spotify::{Collection, Kind, Song, Source},
    ui::{Glyph, heading, icon_button, pulse},
};

const HEADER_COVER: Pixels = px(132.);
/// Titles are fetched for this many songs at a time, as they come into view.
const CHUNK: usize = 50;
/// How long to leave Spotify alone after it did not answer.
const RETRY_AFTER: Duration = Duration::from_secs(5);
const FADE: Duration = Duration::from_millis(200);

/// Someone wants to go back to where they came from.
pub struct Back;

/// A playlist, album or artist: what it is, and its songs.
pub struct CollectionPage {
    library: Entity<Library>,
    playback: Entity<Playback>,
    collection: Collection,
    /// The title of the page this was opened from. The sidebar is not one.
    from: Option<SharedString>,
    songs: Songs,
    /// By position. Absent until loaded, and empty if Spotify no longer has the song.
    details: HashMap<usize, Option<Song>>,
    /// The chunks that were asked for.
    chunks: HashMap<usize, Task<()>>,
    scroll: UniformListScrollHandle,
    loading: Task<()>,
}

enum Songs {
    Loading,
    Failed,
    Ready(Arc<[String]>),
}

impl EventEmitter<Back> for CollectionPage {}

impl CollectionPage {
    pub fn new(
        collection: Collection,
        from: Option<SharedString>,
        library: Entity<Library>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        observe_song(&playback, cx);
        cx.observe(&library, Self::refresh).detach();
        let mut this = Self {
            library,
            playback,
            collection,
            from,
            songs: Songs::Loading,
            details: HashMap::new(),
            chunks: HashMap::new(),
            scroll: UniformListScrollHandle::new(),
            loading: Task::ready(()),
        };
        this.load(cx);
        this
    }

    /// Its cover may have been made since this was opened.
    fn refresh(&mut self, library: Entity<Library>, cx: &mut Context<Self>) {
        let mut playlists = library.read(cx).playlists().collections().iter();
        if let Some(current) = playlists.find(|playlist| **playlist == self.collection) {
            self.collection = current.clone();
            cx.notify();
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.songs = Songs::Loading;
        cx.notify();
        let songs = self
            .library
            .update(cx, |library, cx| library.songs_in(&self.collection, cx));
        self.loading = cx.spawn(async move |this, cx| {
            let songs = songs.await;
            let _ = this.update(cx, |this, cx| {
                this.songs = match songs {
                    Ok(songs) => Songs::Ready(songs),
                    Err(error) => {
                        log::error!("Could not load the songs: {error}");
                        Songs::Failed
                    }
                };
                cx.notify();
            });
        });
    }

    /// Fetches the titles for the songs in view, unless that was done before.
    fn load_details(&mut self, songs: &Arc<[String]>, view: Range<usize>, cx: &mut Context<Self>) {
        for chunk in chunks(view) {
            if self.chunks.contains_key(&chunk) {
                continue;
            }
            let first = chunk * CHUNK;
            let last = (first + CHUNK).min(songs.len());
            let uris = songs[first..last].to_vec();
            let details = self
                .library
                .update(cx, |library, cx| library.songs(uris, cx));
            let task = cx.spawn(async move |this, cx| {
                let details = details.await;
                if let Err(error) = &details {
                    log::error!("Could not load the titles of songs: {error}");
                    cx.background_executor().timer(RETRY_AFTER).await;
                }
                let _ = this.update(cx, |this, cx| {
                    match details {
                        Ok(details) => this.details.extend((first..).zip(details)),
                        // Asked for again if it is still in view.
                        Err(_) => drop(this.chunks.remove(&chunk)),
                    }
                    cx.notify();
                });
            });
            self.chunks.insert(chunk, task);
        }
    }

    /// Plays from this song on, or pauses and resumes it if it is the current one.
    fn play_song(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Songs::Ready(songs) = &self.songs else {
            return;
        };
        let songs = songs.clone();
        self.playback.update(cx, |playback, cx| {
            playback.play_or_pause(songs, ix);
            cx.notify();
        });
    }

    fn play_all(&mut self, cx: &mut Context<Self>) {
        let source = Source::Collection(self.collection.uri.clone());
        self.playback.update(cx, |playback, cx| {
            playback.play(source);
            cx.notify();
        });
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let collection = &self.collection;
        let theme = cx.theme();
        let radius = match collection.kind {
            Kind::Artist => HEADER_COVER / 2.,
            _ => theme.radius_lg,
        };
        let detail = match collection.kind {
            Kind::Artist => "Popular songs".into(),
            _ => SharedString::from(&collection.detail),
        };
        let art = artwork(collection, &collection.cover, HEADER_COVER, radius, cx);
        let playback = self.playback.read(cx);
        let is_empty = matches!(&self.songs, Songs::Ready(songs) if songs.is_empty());
        v_flex()
            .flex_none()
            .px_8()
            .pt(if self.from.is_some() {
                px(12.)
            } else {
                px(32.)
            })
            .pb_5()
            .gap_3()
            .when_some(self.from.as_ref(), |this, from| {
                this.child(
                    h_flex().ml(-px(8.)).child(
                        icon_button("back", Glyph::ArrowLeft, format!("Back to {from}"), cx)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Back))),
                    ),
                )
            })
            .child(
                h_flex().gap_6().child(art).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(heading(&collection.name).truncate())
                        .child(
                            div()
                                .truncate()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(detail),
                        )
                        .child(
                            h_flex().pt_4().child(
                                Button::new("play-all")
                                    .primary()
                                    .icon(Icon::new(Glyph::Play))
                                    .label("Play")
                                    .disabled(!playback.is_connected() || is_empty)
                                    .when(playback.needs_premium(), |this| {
                                        this.tooltip("Playing music needs Spotify Premium")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| this.play_all(cx))),
                            ),
                        ),
                ),
            )
    }

    fn render_songs(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.songs {
            Songs::Loading => {
                // Enough to fill the page, however large it is.
                let rows = (0..24).map(|_| song_skeleton(cx));
                let rows = v_flex().size_full().px_6().overflow_hidden().children(rows);
                pulse("songs-loading", rows).into_any_element()
            }
            Songs::Failed => message("Couldn't load the songs", cx)
                .child(try_again(cx.listener(|this, _, _, cx| this.load(cx))))
                .into_any_element(),
            Songs::Ready(songs) if songs.is_empty() => {
                message("No songs in here yet", cx).into_any_element()
            }
            Songs::Ready(songs) => div()
                .size_full()
                // The covers line up with the header, and their hover reaches past it.
                .px_6()
                .child(
                    uniform_list("songs", songs.len(), cx.processor(Self::render_rows))
                        .size_full()
                        .track_scroll(&self.scroll),
                )
                .into_any_element(),
        }
    }

    fn render_rows(
        &mut self,
        view: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Pressable> {
        let Songs::Ready(songs) = &self.songs else {
            return Vec::new();
        };
        let songs = songs.clone();
        self.load_details(&songs, view.clone(), cx);
        view.map(|ix| self.render_row(ix, &songs[ix], cx)).collect()
    }

    fn render_row(&self, ix: usize, uri: &str, cx: &Context<Self>) -> Pressable {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let playback = self.playback.read(cx);
        let details = self.details.get(&ix);
        let song = details.and_then(Option::as_ref);
        let is_current = playback.is_current(uri);
        let can_play = playback.is_connected() && song.is_some();
        let row = song_row(("song", ix), song, can_play, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.play_song(ix, cx)))
            .child(self.render_leading(ix, song, is_current, cx));
        let Some(song) = song else {
            let gone = details.is_some();
            return row.child(if gone {
                div().text_color(muted).child("No longer on Spotify")
            } else {
                names_skeleton(cx)
            });
        };
        row.child(song_names(song, cx))
            .when(self.collection.kind != Kind::Album, |this| {
                this.child(song_album(song, cx))
            })
            .child(song_length(song, cx))
    }

    /// The song's cover, or its number on an album, where all covers are the same. The current
    /// song is marked here.
    fn render_leading(&self, ix: usize, song: Option<&Song>, is_current: bool, cx: &App) -> Div {
        if self.collection.kind != Kind::Album {
            return song_cover(song, is_current, cx);
        }
        let theme = cx.theme();
        let number = h_flex()
            .flex_none()
            .justify_center()
            .size(ROW_COVER)
            .text_color(theme.muted_foreground);
        if is_current {
            number.child(current_mark(cx))
        } else {
            number.child(SharedString::from((ix + 1).to_string()))
        }
    }
}

impl Render for CollectionPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = SharedString::from(&self.collection.uri);
        v_flex()
            .size_full()
            // Lets go of the covers when the page closes.
            .image_cache(retain_all(id.clone()))
            .child(self.render_header(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_songs(cx))
                    .vertical_scrollbar(&self.scroll),
            )
            .with_animation(id, Animation::new(FADE), |page, shown| page.opacity(shown))
    }
}

fn chunks(view: Range<usize>) -> Range<usize> {
    view.start / CHUNK..view.end.div_ceil(CHUNK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_chunks_in_view_are_loaded() {
        assert_eq!(chunks(0..12), 0..1);
        assert_eq!(chunks(0..CHUNK), 0..1);
        assert_eq!(chunks(CHUNK - 1..CHUNK + 1), 0..2);
        assert!(chunks(0..0).is_empty());
    }
}
