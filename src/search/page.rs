use std::time::Duration;

use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, Focusable, FontWeight,
    MouseButton, Pixels, ScrollHandle, SharedString, Task, Window,
    base::Button as Pressable,
    component::{
        ActiveTheme, Icon, Selectable, Sizable, ThemeStyled,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp},
        scroll::ScrollableElement,
        v_flex,
    },
    deferred, div,
    prelude::*,
    px, retain_all,
};

use super::recent::Recent;
use crate::{
    language::{Language, translate},
    library::{
        CARD_PADDING, CollectionMenu, Library, OUT_OF_REACH, Open, SongMenu, card, columns,
        head_start, message, say_with_undo, song_album, song_cover, song_length, song_like,
        song_names, song_row, try_again, two_columns,
    },
    player::{Playback, observe_song},
    spotify::{Collection, Found},
    ui::{Glyph, Warning, heading, icon_button, loading_ring, section_title, track_width},
};

/// How long to wait for more typing before asking Spotify.
const PAUSE: Duration = Duration::from_millis(300);
/// How long to look at the results before the search counts as one to remember.
const LOOKED_AT: Duration = Duration::from_secs(2);
const FIELD_WIDTH: Pixels = px(480.);
/// The room above and below the recent searches in the window, so they end above the player.
const AROUND_RECENT: Pixels = px(300.);
/// How many songs to show next to the other results, in two columns.
const BEST_SONGS: usize = 6;

/// A field to type in, and what Spotify has for it.
pub struct SearchPage {
    library: Entity<Library>,
    playback: Entity<Playback>,
    field: Entity<InputState>,
    /// What is being searched for, or was last.
    text: SharedString,
    recent: Recent,
    /// Whether the recent searches may show below the field, which they do while it is empty.
    recent_open: bool,
    /// The one under the pointer, or chosen with the arrow keys.
    picked: Option<usize>,
    recent_scroll: ScrollHandle,
    /// The results stay until the next ones are there.
    found: Option<Found>,
    status: Status,
    tab: Tab,
    /// Replacing it cancels the search.
    searching: Task<()>,
    /// The width for cards, once it has been laid out.
    width: Pixels,
    /// What the hint in the field is in.
    language: Language,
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
            Tab::All => t!("All"),
            Tab::Songs => t!("Songs"),
            Tab::Artists => t!("Artists"),
            Tab::Albums => t!("Albums"),
            Tab::Playlists => t!("Playlists"),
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
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(hint()));
        cx.subscribe(&field, |this, field, event, cx| match event {
            InputEvent::Change => {
                let text = field.read(cx).value().trim().to_owned();
                if this.text != text {
                    // Whoever empties the field is about to search for something else.
                    this.show_recent(text.is_empty(), cx);
                    this.search(text.into(), PAUSE, cx);
                }
            }
            InputEvent::Blur => this.show_recent(false, cx),
            InputEvent::PressEnter { .. } if this.status == Status::Failed => this.retry(cx),
            InputEvent::PressEnter { .. } => this.remember(),
            _ => {}
        })
        .detach();
        // It is drawn as a part of this page, which is only drawn again if it changes.
        cx.observe(&field, |_, _, cx| cx.notify()).detach();
        cx.observe_in(&library, window, |this, library, window, cx| {
            this.follow_person(cx);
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
        let mut this = Self {
            library,
            playback,
            field,
            text: "".into(),
            recent: Recent::default(),
            recent_open: false,
            picked: None,
            recent_scroll: ScrollHandle::new(),
            found: None,
            status: Status::Idle,
            tab: Tab::All,
            searching: Task::ready(()),
            width: px(0.),
            language: Language::current(),
        };
        this.follow_person(cx);
        this
    }

    /// Shows the searches of whoever is signed in.
    fn follow_person(&mut self, cx: &App) {
        match self.library.read(cx).username() {
            Some(username) if !self.recent.is_of(&username) => {
                self.recent = Recent::load(username);
            }
            Some(_) => {}
            None => self.recent = Recent::default(),
        }
    }

    /// Keeps the search for next time, if it found anything.
    fn remember(&mut self) {
        let is_shown = self.status == Status::Idle;
        if is_shown && self.found.as_ref().is_some_and(|found| !found.is_empty()) {
            self.recent.add(&self.text);
        }
    }

    fn show_recent(&mut self, open: bool, cx: &mut Context<Self>) {
        self.recent_open = open;
        self.picked = None;
        cx.notify();
    }

    fn is_recent_shown(&self) -> bool {
        self.recent_open && self.text.is_empty() && !self.recent.searches().is_empty()
    }

    /// Goes to the next recent search or the one before, and around at the ends.
    fn pick(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.recent.searches().len();
        self.picked = Some(match self.picked {
            None if down => 0,
            None => count - 1,
            Some(ix) if down => (ix + 1) % count,
            Some(ix) => (ix + count - 1) % count,
        });
        if let Some(ix) = self.picked {
            self.recent_scroll.scroll_to_item(ix);
        }
        cx.notify();
    }

    fn search_again(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.show_recent(false, cx);
        self.search(text.clone(), Duration::ZERO, cx);
        self.field
            .update(cx, |field, cx| field.set_value(text, window, cx));
    }

    pub fn recent_count(&self) -> usize {
        self.recent.searches().len()
    }

    /// Asks before forgetting the recent searches.
    pub fn ask_to_clear_recent(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let this = this.clone();
        Warning {
            title: t!("Clear your recent searches?").into(),
            detail: t!("They no longer show up below the search bar.").into(),
            action: t!("Clear"),
            harmful: true,
        }
        .open(window, cx, move |_, cx| this.update(cx, Self::clear_recent));
    }

    fn clear_recent(&mut self, cx: &mut Context<Self>) {
        let cleared = self.recent.clear();
        cx.notify();
        let this = cx.weak_entity();
        self.library.update(cx, |_, cx| {
            say_with_undo(t!("Recent searches cleared"), cx, move |cx| {
                let _ = this.update(cx, |this, cx| {
                    this.recent.restore(cleared);
                    cx.notify();
                });
            });
        });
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
            self.recent.finish();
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
            cx.background_executor().timer(LOOKED_AT).await;
            let _ = this.update(cx, |this, _| this.remember());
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
        self.remember();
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
            .aria_label(t!("Search"))
            .large()
            .max_w(FIELD_WIDTH)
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
                t!("Connecting to Spotify…")
            } else if self.library.read(cx).is_out_of_reach() {
                translate(OUT_OF_REACH)
            } else {
                t!("Sign in with Spotify to search")
            };
            return message(text, cx).into_any_element();
        }
        if self.text.is_empty() {
            // It would stick out behind the recent searches.
            let text = if self.is_recent_shown() {
                ""
            } else {
                t!("Find something to listen to")
            };
            return message(text, cx).into_any_element();
        }
        if self.status == Status::Failed {
            return message(t!("Couldn't search Spotify"), cx)
                .child(try_again(cx.listener(|this, _, _, cx| this.retry(cx))))
                .into_any_element();
        }
        match &self.found {
            // The field shows that it is searching.
            None => div().into_any_element(),
            Some(found) if self.tab.is_empty(found) => {
                let text = match self.status {
                    Status::Searching => "".into(),
                    _ => t!("Nothing found for “{text}”", text = self.text),
                };
                message(text, cx).into_any_element()
            }
            Some(found) => self.render_found(found, cx).into_any_element(),
        }
    }

    /// The field, with the recent searches below it once it is pressed.
    fn render_search(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let field = div()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.show_recent(true, cx)),
            )
            .child(self.render_field(cx));
        div()
            .relative()
            .w_full()
            .max_w(FIELD_WIDTH)
            // The field has other uses for these keys, so they are taken before they get there.
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.is_recent_shown() {
                    this.pick(true, cx);
                } else {
                    this.show_recent(true, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.is_recent_shown() {
                    this.pick(false, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.is_recent_shown() {
                    this.show_recent(false, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                let picked = this.picked.filter(|_| this.is_recent_shown());
                let text = picked.and_then(|ix| this.recent.searches().get(ix));
                if let Some(text) = text.map(SharedString::from) {
                    this.search_again(text, window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(field)
            .when(self.is_recent_shown(), |this| {
                this.child(deferred(self.render_recent(window, cx)))
            })
    }

    fn render_recent(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let title = h_flex()
            .flex_none()
            .h(px(32.))
            .pl_2()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.muted_foreground)
                    .child(t!("Recent searches")),
            )
            .child(
                Button::new("clear-recent")
                    .ghost()
                    .small()
                    .label(t!("Clear"))
                    .on_click(cx.listener(|this, _, _, cx| this.clear_recent(cx))),
            );
        let rows = self.recent.searches().iter().enumerate();
        let rows = rows.map(|(ix, text)| self.render_recent_search(ix, text.into(), cx));
        v_flex()
            .absolute()
            .top_full()
            .left_0()
            .mt_2()
            .w_full()
            .max_h(window.viewport_size().height - AROUND_RECENT)
            .p_2()
            .popover_style(cx)
            .rounded(theme.radius_lg)
            .occlude()
            // The field keeps the cursor.
            .on_any_mouse_down(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.show_recent(false, cx)))
            .child(title)
            .child(
                v_flex()
                    .id("recent-searches")
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.recent_scroll)
                    .children(rows),
            )
    }

    fn render_recent_search(
        &self,
        ix: usize,
        text: SharedString,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let is_picked = self.picked == Some(ix);
        let (again, removed) = (text.clone(), text.clone());
        let remove = icon_button("forget-search", Glyph::Close, t!("Remove"), cx).on_click(
            cx.listener(move |this, _, _, cx| {
                // The row would search for it.
                cx.stop_propagation();
                this.recent.remove(&removed);
                cx.notify();
            }),
        );
        Pressable::new(("recent", ix))
            .accessibility_label(t!("Search for {text} again", text))
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .flex()
            .flex_none()
            .w_full()
            .h(px(36.))
            .pl_2()
            .gap_3()
            .items_center()
            .justify_start()
            .rounded(theme.radius)
            .text_sm()
            .line_height(px(20.))
            .when(is_picked, |this| this.bg(theme.accent))
            .on_hover(cx.listener(move |this, over, _, cx| {
                if *over {
                    this.picked = Some(ix);
                } else if this.picked == Some(ix) {
                    this.picked = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.search_again(again.clone(), window, cx);
            }))
            .child(
                // As wide as the icon in the field, so the words line up.
                h_flex().flex_none().w(px(18.)).justify_center().child(
                    Icon::new(Glyph::History)
                        .size(px(16.))
                        .text_color(theme.muted_foreground),
                ),
            )
            .child(div().flex_1().min_w_0().truncate().child(text))
            .child(
                div()
                    .flex_none()
                    .when(!is_picked, |this| this.opacity(0.))
                    .child(remove),
            )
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
            let card = card(collection, width, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.remember();
                cx.emit(Open(opened.clone()));
            }));
            menu.on(card)
        });
        h_flex().flex_wrap().children(cards)
    }
}

/// What can be searched for.
fn hint() -> &'static str {
    t!("Songs, artists, albums, or playlists")
}

impl Render for SearchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current();
        if std::mem::replace(&mut self.language, language) != language {
            self.field
                .update(cx, |field, cx| field.set_placeholder(hint(), window, cx));
        }
        v_flex()
            .size_full()
            .pt_8()
            .child(
                v_flex()
                    .flex_none()
                    .px_8()
                    .pb_4()
                    .gap_4()
                    .child(heading(t!("Search")))
                    .child(self.render_search(window, cx))
                    .when(self.found.is_some(), |this| {
                        this.child(self.render_tabs(cx))
                    }),
            )
            .child(div().flex_1().min_h_0().child(self.render_contents(cx)))
    }
}
