mod artist;
mod finder;

use std::{collections::HashMap, ops::Range, sync::Arc, time::Duration};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, Context, Div, Entity, EventEmitter, Pixels,
    SharedString, Task, UniformListScrollHandle, Window,
    base::Button as Pressable,
    black,
    component::{
        ActiveTheme, Disableable, Icon,
        button::{Button, ButtonVariants},
        h_flex,
        menu::DropdownMenu,
        scroll::ScrollableElement,
        v_flex,
    },
    div,
    prelude::*,
    px, retain_all, uniform_list, white,
};

pub use self::finder::Sort;
use self::{artist::Artist, finder::Finder};
use super::{
    Library, artist_links, artwork,
    library_page::{message, try_again},
    like_button::song_like,
    menus::{CollectionMenu, Place, SongMenu},
    more_button::song_length,
    playlist_dialog::{self, Subject},
    song_row::{
        ROW_COVER, current_mark, head_start, names_skeleton, song_album, song_cover, song_names,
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
    artist: Artist,
    finder: Finder,
    /// By position. Absent until loaded, and empty if Spotify no longer has the song.
    details: HashMap<usize, Option<Song>>,
    /// The chunks that were asked for.
    chunks: HashMap<usize, Task<()>>,
    scroll: UniformListScrollHandle,
    loading: Task<()>,
    /// Looking up the cover, if only the name was known.
    looking_up: Task<()>,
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        observe_song(&playback, cx);
        cx.observe(&library, Self::refresh).detach();
        let sort = library.read(cx).sorts.get(&collection.uri).copied();
        let finder = Finder::new(&collection, sort.unwrap_or_default(), window, cx);
        let mut this = Self {
            library,
            playback,
            collection,
            from,
            songs: Songs::Loading,
            artist: Artist::new(),
            finder,
            details: HashMap::new(),
            chunks: HashMap::new(),
            scroll: UniformListScrollHandle::new(),
            loading: Task::ready(()),
            looking_up: Task::ready(()),
        };
        this.recognize(cx);
        this.load(cx);
        this.load_releases(cx);
        this.look_up(cx);
        this
    }

    /// Its cover may have been made since this was opened, or a song liked.
    fn refresh(&mut self, library: Entity<Library>, cx: &mut Context<Self>) {
        if self.collection.kind == Kind::LikedSongs
            && !library.read(cx).is_heart_breaking()
            && let Some(songs) = library.read(cx).liked_songs()
        {
            self.follow_songs(songs.clone(), cx);
        }
        if let Some(songs) = library.read(cx).changed_songs(&self.collection) {
            self.follow_songs(songs.clone(), cx);
        }
        self.recognize(cx);
        cx.notify();
    }

    /// More is known about a playlist if it is in the library.
    fn recognize(&mut self, cx: &App) {
        let mut playlists = self.library.read(cx).playlists().collections().iter();
        if let Some(current) = playlists.find(|playlist| **playlist == self.collection) {
            self.collection = current.clone();
        }
    }

    /// Completes an album or artist that was opened by its name.
    fn look_up(&mut self, cx: &mut Context<Self>) {
        let known = &self.collection;
        if !matches!(known.kind, Kind::Album | Kind::Artist) || !known.cover.is_empty() {
            return;
        }
        let known = known.clone();
        let found = self
            .library
            .update(cx, |library, cx| library.look_up(known, cx));
        self.looking_up = cx.spawn(async move |this, cx| match found.await {
            Ok(found) => {
                let _ = this.update(cx, |this, cx| {
                    this.collection = found;
                    cx.notify();
                });
            }
            Err(error) => log::error!("Could not look up an album or artist: {error}"),
        });
    }

    /// Shows other songs, and keeps the titles of those that stay.
    fn follow_songs(&mut self, songs: Arc<[String]>, cx: &mut Context<Self>) {
        let Songs::Ready(old) = &self.songs else {
            return;
        };
        if *old == songs {
            return;
        }
        self.details = moved(std::mem::take(&mut self.details), old, &songs);
        self.chunks.clear();
        self.songs = Songs::Ready(songs);
        self.arrange(cx);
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
                this.arrange(cx);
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
            if (first..last).all(|ix| self.details.contains_key(&ix)) {
                continue;
            }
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
    fn play_song(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Songs::Ready(songs) = &self.songs else {
            return;
        };
        let (songs, ix) = (self.sorted_songs(ix)).unwrap_or_else(|| (songs.clone(), ix));
        // Typing is over, so Space is for the music again.
        window.blur(cx);
        self.playback.update(cx, |playback, cx| {
            playback.play_or_pause(songs, ix);
            cx.notify();
        });
    }

    fn play_all(&mut self, cx: &mut Context<Self>) {
        let differs = self.library.read(cx).has_other_songs(&self.collection, cx);
        let sorted = self.sorted_songs(0).map(|(songs, _)| songs);
        let songs = match &self.songs {
            _ if sorted.is_some() => sorted,
            Songs::Ready(songs) if differs => Some(songs.clone()),
            // They play as soon as they are there and this is pressed again.
            _ if differs => return,
            _ => None,
        };
        let source = Source::Collection(self.collection.uri.clone());
        self.playback.update(cx, |playback, cx| {
            match songs {
                Some(songs) => playback.play_all(songs),
                None => playback.play(source),
            }
            cx.notify();
        });
    }

    /// The cover of the person's own playlist, which can be pressed to change it.
    fn editable(&self, art: Div, radius: Pixels, cx: &App) -> Pressable {
        const COVER: &str = "edit-cover";
        let (library, playlist) = (self.library.clone(), self.collection.clone());
        let ring = cx.theme().ring;
        Pressable::new(COVER)
            .accessibility_label(t!("Edit playlist"))
            .group(COVER)
            // Clicking must not take focus, or Space would press this instead of playing.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_click(move |_, window, cx| {
                let subject = Subject::Known(playlist.clone());
                playlist_dialog::open(subject, library.clone(), window, cx);
            })
            .relative()
            .flex_none()
            .size(HEADER_COVER)
            .rounded(radius)
            .cursor_pointer()
            .child(art)
            .child(
                h_flex()
                    .absolute()
                    .inset_0()
                    .justify_center()
                    .rounded(radius)
                    // Covers are what they are in every theme, and so is what lies on them.
                    .bg(black().opacity(0.6))
                    .text_color(white())
                    .opacity(0.)
                    .group_hover(COVER, |style| style.opacity(1.))
                    .child(Icon::new(Glyph::Pencil).size(px(24.))),
            )
            .focus_visible(move |style| style.border_2().border_color(ring))
    }

    fn render_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let collection = &self.collection;
        let theme = cx.theme();
        let radius = match collection.kind {
            Kind::Artist => HEADER_COVER / 2.,
            _ => theme.radius_lg,
        };
        let detail = match collection.kind {
            Kind::Artist => t!("Artist").into(),
            _ => SharedString::from(&collection.detail),
        };
        let art = artwork(collection, &collection.cover, HEADER_COVER, radius, cx);
        let art = if collection.rights.details {
            self.editable(art, radius, cx).into_any_element()
        } else {
            art.into_any_element()
        };
        let playback = self.playback.read(cx);
        let menu = CollectionMenu {
            library: self.library.clone(),
            playback: self.playback.clone(),
            collection: collection.clone(),
        };
        let is_empty = matches!(&self.songs, Songs::Ready(songs) if songs.is_empty());
        let first = match &self.songs {
            // Shuffled, it could be any of them.
            Songs::Ready(songs) if !playback.is_shuffled() => match self.finder.order() {
                Some(_) if self.finder.is_searching() => None,
                Some(order) => order.first().map(|&ix| &songs[ix]),
                None => songs.first(),
            },
            _ => None,
        };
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
                        icon_button(
                            "back",
                            Glyph::ArrowLeft,
                            t!("Back to {page}", page = from),
                            cx,
                        )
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
                                .map(|this| match &*collection.artists {
                                    [] => this.child(detail),
                                    artists => this.child(artist_links(artists, &self.library, cx)),
                                }),
                        )
                        .child(
                            h_flex()
                                .pt_4()
                                .gap_2()
                                .child(
                                    Button::new("play-all")
                                        .primary()
                                        .icon(Icon::new(Glyph::Play))
                                        .label(t!("Play"))
                                        .disabled(!playback.can_play() || is_empty)
                                        // One or the other: a tooltip also listens for the
                                        // pointer, and only one can.
                                        .map(|this| match (playback.obstacle(), first) {
                                            (Some(obstacle), _) => {
                                                this.tooltip(obstacle.explanation())
                                            }
                                            (None, Some(uri)) => {
                                                this.on_hover(head_start(&self.playback, uri))
                                            }
                                            (None, None) => this,
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| this.play_all(cx))),
                                )
                                .child(
                                    h_flex()
                                        .flex_none()
                                        // Icons are smaller than their buttons. Like this, there is
                                        // as much space to see on both sides of the heart.
                                        .when(collection.kind == Kind::Artist, |this| {
                                            this.ml_1().gap(px(2.))
                                        })
                                        .children(self.render_follow(cx))
                                        .child(
                                            icon_button(
                                                "collection-menu",
                                                Glyph::Ellipsis,
                                                t!("More"),
                                                cx,
                                            )
                                            .dropdown_menu(move |view, window, cx| {
                                                menu.fill(view, window, cx)
                                            }),
                                        ),
                                )
                                .children(self.render_finder(window, cx)),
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
            Songs::Failed => message(t!("Couldn't load the songs"), cx)
                .child(try_again(cx.listener(|this, _, _, cx| this.load(cx))))
                .into_any_element(),
            Songs::Ready(songs) if songs.is_empty() => {
                message(t!("No songs in here yet"), cx).into_any_element()
            }
            Songs::Ready(_) if self.finder.order().is_some_and(|order| order.is_empty()) => {
                let text = if self.finder.is_gathering() {
                    ""
                } else {
                    t!("No songs found")
                };
                message(text, cx).into_any_element()
            }
            Songs::Ready(songs) => div()
                .size_full()
                // The covers line up with the header, and their hover reaches past it.
                .px_6()
                .child(
                    uniform_list(
                        "songs",
                        self.finder.order().map_or(songs.len(), |order| order.len()),
                        cx.processor(Self::render_rows),
                    )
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
    ) -> Vec<AnyElement> {
        let Songs::Ready(songs) = &self.songs else {
            return Vec::new();
        };
        let songs = songs.clone();
        if let Some(order) = self.finder.order().cloned() {
            let rows = order.iter().skip(view.start).take(view.len());
            let rows = rows.filter(|ix| **ix < songs.len());
            return rows
                .map(|&ix| self.render_row(ix, &songs[ix], cx).into_any_element())
                .collect();
        }
        self.load_details(&songs, view.clone(), cx);
        view.map(|ix| self.render_row(ix, &songs[ix], cx).into_any_element())
            .collect()
    }

    fn render_row(&self, ix: usize, uri: &str, cx: &Context<Self>) -> impl IntoElement + use<> {
        let place = match &self.songs {
            Songs::Ready(songs) if self.collection.kind == Kind::Playlist => {
                Some(Place::Playlist(self.collection.clone(), songs.clone(), ix))
            }
            _ => None,
        };
        let menu = SongMenu {
            library: self.library.clone(),
            playback: self.playback.clone(),
            uri: uri.to_owned(),
            song: self.details.get(&ix).cloned().flatten(),
            place,
        };
        let row = self.render_song(ix, uri, menu.clone(), cx);
        menu.on_row(("swipe-song", ix), row, cx)
    }

    fn render_song(&self, ix: usize, uri: &str, menu: SongMenu, cx: &Context<Self>) -> Pressable {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let playback = self.playback.read(cx);
        let details = self.details.get(&ix);
        let song = details.and_then(Option::as_ref);
        let is_current = playback.is_current(uri);
        let can_play = playback.can_play() && song.is_some();
        let row = song_row(("song", ix), song, can_play, cx)
            .on_click(cx.listener(move |this, _, window, cx| this.play_song(ix, window, cx)))
            .on_hover(head_start(&self.playback, uri))
            .child(self.render_leading(ix, song, is_current, cx));
        let Some(song) = song else {
            let gone = details.is_some();
            return row.child(if gone {
                div().text_color(muted).child(t!("No longer on Spotify"))
            } else {
                names_skeleton(cx)
            });
        };
        row.child(song_names(song, &self.library, cx))
            .when(self.collection.kind != Kind::Album, |this| {
                this.child(song_album(song, &self.library, cx))
            })
            .child(song_like(&self.library, uri, cx))
            .child(song_length(song, menu, cx))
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = SharedString::from(&self.collection.uri);
        let contents = div().flex_1().min_h_0();
        let contents = if self.collection.kind == Kind::Artist {
            contents
                .child(self.render_artist(cx))
                .vertical_scrollbar(&self.artist.list)
                .into_any_element()
        } else {
            contents
                .child(self.render_songs(cx))
                .vertical_scrollbar(&self.scroll)
                .into_any_element()
        };
        v_flex()
            .size_full()
            // Lets go of the covers when the page closes.
            .image_cache(retain_all(id.clone()))
            .child(self.render_header(window, cx))
            .child(contents)
            .with_animation(id, Animation::new(FADE), |page, shown| page.opacity(shown))
    }
}

/// What is known about the songs, by where they are now instead of where they were.
fn moved<T>(mut details: HashMap<usize, T>, old: &[String], new: &[String]) -> HashMap<usize, T> {
    let old: HashMap<_, _> = old.iter().enumerate().map(|(ix, uri)| (uri, ix)).collect();
    let new = new.iter().enumerate();
    new.filter_map(|(ix, uri)| Some((ix, details.remove(old.get(uri)?)?)))
        .collect()
}

fn chunks(view: Range<usize>) -> Range<usize> {
    view.start / CHUNK..view.end.div_ceil(CHUNK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_move_along_with_their_songs() {
        let uris = |uris: &[&str]| uris.iter().map(|&uri| uri.to_owned()).collect::<Vec<_>>();
        let details = HashMap::from([(0, 'a'), (1, 'b')]);
        let moved = moved(details, &uris(&["a", "b", "c"]), &uris(&["d", "b", "c"]));
        assert_eq!(moved, HashMap::from([(1, 'b')]));
    }

    #[test]
    fn only_the_chunks_in_view_are_loaded() {
        assert_eq!(chunks(0..12), 0..1);
        assert_eq!(chunks(0..CHUNK), 0..1);
        assert_eq!(chunks(CHUNK - 1..CHUNK + 1), 0..2);
        assert!(chunks(0..0).is_empty());
    }
}
