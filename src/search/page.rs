use std::time::Duration;

use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, Entity, EventEmitter, Focusable, Pixels, SharedString,
    Task, Window,
    component::{
        ActiveTheme, Icon, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
        v_flex,
    },
    div,
    prelude::*,
    px, retain_all,
};

use crate::{
    library::{
        CARD_PADDING, CollectionMenu, Library, OUT_OF_REACH, Open, SongMenu, card, columns,
        head_start, message, song_album, song_cover, song_length, song_like, song_names, song_row,
        try_again, two_columns,
    },
    player::{Playback, observe_song},
    spotify::{Collection, Found},
    ui::{Glyph, heading, loading_ring, section_title, track_width},
};

/// How long to wait for more typing before asking Spotify.
const PAUSE: Duration = Duration::from_millis(300);
/// How many songs to show next to the other results, in two columns.
const BEST_SONGS: usize = 6;

/// A field to type in, and what Spotify has for it.
pub struct SearchPage {
    library: Entity<Library>,
    playback: Entity<Playback>,
    field: Entity<InputState>,
    /// What is being searched for, or was last.
    text: SharedString,
    /// The results stay until the next ones are there.
    found: Option<Found>,
    status: Status,
    tab: Tab,
    /// Replacing it cancels the search.
    searching: Task<()>,
    /// The width for cards, once it has been laid out.
    width: Pixels,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Idle,
    Searching,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Songs,
    Artists,
    Albums,
    Playlists,
}

impl Tab {
    const ALL: [Tab; 5] = [
        Tab::All,
        Tab::Songs,
        Tab::Artists,
        Tab::Albums,
        Tab::Playlists,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::All => "All",
            Tab::Songs => "Songs",
            Tab::Artists => "Artists",
            Tab::Albums => "Albums",
            Tab::Playlists => "Playlists",
        }
    }

    fn is_empty(self, found: &Found) -> bool {
        match self {
            Tab::All => found.is_empty(),
            Tab::Songs => found.songs.is_empty(),
            _ => self.collections(found).is_empty(),
        }
    }

    fn collections(self, found: &Found) -> &[Collection] {
        match self {
            Tab::All | Tab::Songs => &[],
            Tab::Artists => &found.artists,
            Tab::Albums => &found.albums,
            Tab::Playlists => &found.playlists,
        }
    }
}

impl EventEmitter<Open> for SearchPage {}

impl SearchPage {
    pub fn new(
        library: Entity<Library>,
        playback: Entity<Playback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Songs, artists, albums, or playlists")
        });
        cx.subscribe(&field, |this, field, event, cx| match event {
            InputEvent::Change => {
                let text = field.read(cx).value().trim().to_owned();
                if this.text != text {
                    this.search(text.into(), PAUSE, cx);
                }
            }
            InputEvent::PressEnter { .. } if this.status == Status::Failed => this.retry(cx),
            _ => {}
        })
        .detach();
        cx.observe_in(&library, window, |this, library, window, cx| {
            // Whoever signed out takes their search along.
            if !library.read(cx).is_connected() && !this.text.is_empty() {
                this.search("".into(), PAUSE, cx);
                this.field
                    .update(cx, |field, cx| field.set_value("", window, cx));
            }
            cx.notify();
        })
        .detach();
        observe_song(&playback, cx);
        Self {
            library,
            playback,
            field,
            text: "".into(),
            found: None,
            status: Status::Idle,
            tab: Tab::All,
            searching: Task::ready(()),
            width: px(0.),
        }
    }

    /// Puts the cursor in the field.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.field.read(cx).focus_handle(cx);
        focus.focus(window, cx);
    }

    fn search(&mut self, text: SharedString, pause: Duration, cx: &mut Context<Self>) {
        cx.notify();
        self.text = text.clone();
        if text.is_empty() {
            self.found = None;
            self.status = Status::Idle;
            self.tab = Tab::All;
            self.searching = Task::ready(());
            return;
        }
        self.status = Status::Searching;
        self.searching = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            let Ok(search) = this.update(cx, |this, cx| {
                this.library
                    .update(cx, |library, cx| library.search(text.to_string(), cx))
            }) else {
                return;
            };
            let found = search.await;
            let _ = this.update(cx, |this, cx| {
                (this.found, this.status) = match found {
                    Ok(found) => (Some(found), Status::Idle),
                    Err(error) => {
                        log::error!("Could not search: {error}");
                        (None, Status::Failed)
                    }
                };
                cx.notify();
            });
        });
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.search(self.text.clone(), Duration::ZERO, cx);
    }

    fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    /// Plays the found songs from this one on, or pauses and resumes it if it is the current one.
    fn play_song(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = &self.found else {
            return;
        };
        let songs = found.song_uris.clone();
        self.playback.update(cx, |playback, cx| {
            playback.play_or_pause(songs, ix);
            cx.notify();
        });
        // Typing is over, so Space is for the music again.
        window.blur(cx);
    }

    fn render_field(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let icon = Icon::new(Glyph::Search)
            .size(px(18.))
            .text_color(cx.theme().muted_foreground);
        Input::new(&self.field)
            .aria_label("Search")
            .large()
            .max_w(px(480.))
            .px_4()
            .rounded_full()
            .bg(cx.theme().secondary)
            .bordered(false)
            .focus_bordered(false)
            .prefix(div().pr_1().child(icon))
            .when(self.status == Status::Searching, |this| {
                this.suffix(loading_ring("searching", cx.theme().muted_foreground, cx).small())
            })
            .cleanable(true)
    }

    fn render_tabs(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        h_flex().gap_1().ml(-px(10.)).children(Tab::ALL.map(|tab| {
            Button::new(tab.label())
                .ghost()
                .label(tab.label())
                .selected(self.tab == tab)
                .on_click(cx.listener(move |this, _, _, cx| this.show(tab, cx)))
        }))
    }

    fn render_contents(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.library.read(cx).is_connected() {
            let text = if self.library.read(cx).is_connecting() {
                "Connecting to Spotify…"
            } else if self.library.read(cx).is_out_of_reach() {
                OUT_OF_REACH
            } else {
                "Sign in with Spotify to search"
            };
            return message(text, cx).into_any_element();
        }
        if self.text.is_empty() {
            return message("Find something to listen to", cx).into_any_element();
        }
        if self.status == Status::Failed {
            return message("Couldn't search Spotify", cx)
                .child(try_again(cx.listener(|this, _, _, cx| this.retry(cx))))
                .into_any_element();
        }
        match &self.found {
            // The field shows that it is searching.
            None => div().into_any_element(),
            Some(found) if self.tab.is_empty(found) => {
                let text = match self.status {
                    Status::Searching => "".into(),
                    _ => format!("Nothing found for “{}”", self.text),
                };
                message(text, cx).into_any_element()
            }
            Some(found) => self.render_found(found, cx).into_any_element(),
        }
    }

    fn render_found(&self, found: &Found, cx: &Context<Self>) -> impl IntoElement + use<> {
        let contents = track_width(v_flex(), |this| &mut this.width, cx)
            .w_full()
            .gap_6();
        let contents = match self.tab {
            Tab::All => {
                let mut songs = Some(two_columns(self.render_songs(found, BEST_SONGS, false, cx)));
                let sections = Tab::ALL.into_iter().filter(|tab| *tab != Tab::All);
                contents.children(sections.filter(|tab| !tab.is_empty(found)).map(|tab| {
                    let see_all =
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.show(tab, cx));
                    v_flex()
                        .flex_none()
                        .child(section_title(tab.label(), cx).on_click(see_all))
                        .child(match tab {
                            Tab::Songs => songs.take().unwrap_or_else(div),
                            _ => {
                                let row = columns(self.width);
                                self.render_cards(tab.collections(found), row, cx)
                            }
                        })
                }))
            }
            Tab::Songs => {
                contents.child(v_flex().children(self.render_songs(found, usize::MAX, true, cx)))
            }
            tab => contents.child(self.render_cards(tab.collections(found), usize::MAX, cx)),
        };
        div()
            // Lets go of the covers when others are found.
            .image_cache(retain_all("search-covers"))
            // Each tab has its own place to scroll to.
            .id(self.tab.label())
            .size_full()
            .overflow_y_scrollbar()
            .child(
                // The covers line up with the field, and their hover reaches past it.
                div().px(px(32.) - CARD_PADDING).pb_8().child(contents),
            )
    }

    fn render_songs(
        &self,
        found: &Found,
        count: usize,
        with_album: bool,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let playback = self.playback.read(cx);
        let can_play = playback.can_play();
        let songs = found.songs.iter().zip(&*found.song_uris).take(count);
        songs
            .enumerate()
            .map(|(ix, (song, uri))| {
                let menu = SongMenu {
                    library: self.library.clone(),
                    playback: self.playback.clone(),
                    uri: uri.to_owned(),
                    song: Some(song.clone()),
                    place: None,
                };
                let row = song_row(("found", ix), Some(song), can_play, cx)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.play_song(ix, window, cx);
                    }))
                    .on_hover(head_start(&self.playback, uri))
                    .child(song_cover(Some(song), playback.is_current(uri), cx))
                    .child(song_names(song, &self.library, cx))
                    .when(with_album, |this| {
                        this.child(song_album(song, &self.library, cx))
                    })
                    .child(song_like(&self.library, uri, cx))
                    .child(song_length(song, menu.clone(), cx));
                menu.on_row(("swipe-found", ix), row, cx).into_any_element()
            })
            .collect()
    }

    fn render_cards(&self, collections: &[Collection], count: usize, cx: &Context<Self>) -> Div {
        // The width is known from the second time on.
        if self.width == px(0.) {
            return div();
        }
        let width = self.width / columns(self.width) as f32;
        let cards = collections.iter().take(count).map(|collection| {
            let opened = collection.clone();
            let menu = CollectionMenu {
                library: self.library.clone(),
                playback: self.playback.clone(),
                collection: collection.clone(),
            };
            let card = card(collection, width, cx)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Open(opened.clone()))));
            menu.on(card)
        });
        h_flex().flex_wrap().children(cards)
    }
}

impl Render for SearchPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .pt_8()
            .child(
                v_flex()
                    .flex_none()
                    .px_8()
                    .pb_4()
                    .gap_4()
                    .child(heading("Search"))
                    .child(self.render_field(cx))
                    .when(self.found.is_some(), |this| {
                        this.child(self.render_tabs(cx))
                    }),
            )
            .child(div().flex_1().min_h_0().child(self.render_contents(cx)))
    }
}
