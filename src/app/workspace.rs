use std::time::Duration;

use gpui_kit::{
    Anchor, Animation, AnimationExt, AnyElement, App, Context, Div, Entity, FocusHandle, Pixels,
    SharedString, StyleRefinement, Task, Window,
    base::{Transition, transition},
    component::{ActiveTheme, Theme, WindowExt, h_flex, notification::Notification, v_flex},
    div,
    prelude::*,
    px, relative,
};

use super::{
    keymap,
    memory::{Memory, Tips},
};
use crate::{
    account::Account,
    history::{History, HistoryPage, WeekPage},
    home::{Go, HomePage},
    library::{
        Back, CollectionPage, Deleted, Library, LibraryPage, NewPlaylist, Notice, Open,
        new_playlist, say_tip,
    },
    lyrics::{CloseLyrics, LyricsScreen, ToggleLyrics},
    player::{
        NextTrack, NowPlaying, PLAYER_BAR_HEIGHT, Playback, PlayerBar, PreviousTrack, QUEUE_WIDTH,
        QueuePanel, SEEK_BAR_HEIGHT, ToggleMute, TogglePlay, ToggleQueue, open_setup,
    },
    search::{OpenSearch, SearchPage},
    settings::{self, OpenSettings, Section, StartPage, SwipeAction},
    sidebar::{Page, Sidebar, ToggleSidebar},
    spotify::Collection,
    theme,
    ui::{Glyph, TITLE_BAR_HEIGHT, icon_button, window_frame},
};

/// How long the app takes to appear.
const FADE: Duration = Duration::from_millis(250);

/// How long a note about something that was done stays.
const NOTE_SHOWN: Duration = Duration::from_secs(3);
/// Long enough to decide.
const NOTE_WITH_UNDO_SHOWN: Duration = Duration::from_secs(6);
/// Long enough to read it and try.
const TIP_SHOWN: Duration = Duration::from_secs(7);
const NOTE_WIDTH: Pixels = px(300.);
/// Above the player.
const NOTE_BOTTOM: Pixels = px(116.);

/// How long to wait for more changes before saving what to remember.
const SETTLE: Duration = Duration::from_millis(500);

/// Says what swiping a song does, if it does anything.
fn swipe_tip(cx: &App) -> Option<String> {
    let settings = settings::get(cx);
    let is_set = |action: &SwipeAction| *action != SwipeAction::Nothing;
    let right = Some(settings.swipe_right).filter(is_set);
    let action = right.or(Some(settings.swipe_left).filter(is_set))?;
    let what = match action {
        SwipeAction::Queue => t!("add it to the queue"),
        SwipeAction::PlayNext => t!("play it next"),
        SwipeAction::Like => t!("like it"),
        SwipeAction::AddToPlaylist => t!("add it to a playlist"),
        SwipeAction::Nothing => return None,
    };
    Some(if right.is_some() {
        t!("Swipe a song to the right with two fingers to {what}", what)
    } else {
        t!("Swipe a song to the left with two fingers to {what}", what)
    })
}

/// The window's root view: sidebar and page side by side, with the player below.
///
/// It handles the app's commands, so they work wherever focus is in the window.
pub struct Workspace {
    focus: FocusHandle,
    account: Entity<Account>,
    sidebar: Entity<Sidebar>,
    library: Entity<Library>,
    home_page: Entity<HomePage>,
    library_page: Entity<LibraryPage>,
    search_page: Entity<SearchPage>,
    week_page: Entity<WeekPage>,
    history_page: Entity<HistoryPage>,
    /// The playlist, album or artist being looked at.
    collection_page: Option<Entity<CollectionPage>>,
    /// The page in view.
    page: Page,
    /// Where to go back to from a collection, the latest last. Empty unless it was opened from
    /// another page.
    history: Vec<Visited>,
    /// The history for the page that is about to be shown, and the page itself if it was only
    /// left behind.
    next: Option<(Vec<Visited>, Option<Entity<CollectionPage>>)>,
    playback: Entity<Playback>,
    player_bar: Entity<PlayerBar>,
    lyrics: Entity<LyricsScreen>,
    /// Whether the lyrics cover the page, so that it is not painted.
    covered: bool,
    queue: Entity<QueuePanel>,
    queue_open: bool,
    memory: Memory,
    /// The song that played last.
    heard: Option<SharedString>,
    saving: Task<()>,
    _now_playing: Entity<NowPlaying>,
}

/// Marks the note at the bottom, so that the next one takes its place.
struct Note;

/// A page to go back to. Collections stay as they were left.
#[derive(Clone)]
struct Visited(Page, Option<Entity<CollectionPage>>);

impl Workspace {
    pub fn new(
        account: Entity<Account>,
        library: Entity<Library>,
        playback: Entity<Playback>,
        history: Entity<History>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);

        // What had focus can go away, like the menu a popup was opened from. Without focus in the
        // window, no command would reach it. Popups look after their own.
        cx.on_focus_lost(window, |this, window, cx| {
            if !window.has_active_dialog(cx) {
                this.focus.focus(window, cx);
            }
        })
        .detach();

        let memory = Memory::load();
        let start_page = match settings::get(cx).start_page {
            StartPage::Home => Page::Home,
            StartPage::Search => Page::Search,
            StartPage::Library => Page::Library,
        };
        // Each part of the window keeps its picture until it changes. These show in many of them.
        cx.observe_in(&library, window, |_, _, window, _| window.refresh())
            .detach();
        cx.observe_in(&account, window, |_, _, window, _| window.refresh())
            .detach();
        cx.observe_in(&history, window, |_, _, window, _| window.refresh())
            .detach();
        settings::observe_in_view(cx, |_, cx| cx.refresh_windows());
        let mut situation = playback.read(cx).situation();
        cx.observe_in(&playback, window, move |this, playback, window, cx| {
            let now = playback.read(cx).situation();
            if situation != now {
                situation = now;
                window.refresh();
            }
            this.remember(cx);
            this.follow_songs(cx);
            let asks = playback.update(cx, |playback, _| playback.take_question());
            if asks && !window.has_active_dialog(cx) {
                open_setup(this.account.clone(), playback, window, cx);
            }
        })
        .detach();
        // In case it quits or closes before the last change was saved.
        cx.on_release(|this, _| this.memory.save()).detach();
        cx.on_app_quit(|this, _| {
            this.memory.save();
            std::future::ready(())
        })
        .detach();
        let sidebar = cx.new(|cx| {
            let (account, library) = (account.clone(), library.clone());
            Sidebar::new(
                start_page.clone(),
                memory.sidebar_collapsed,
                account,
                library,
                playback.clone(),
                cx,
            )
        });
        cx.observe_in(&sidebar, window, |this, _, window, cx| {
            this.follow_sidebar(window, cx);
            this.remember(cx);
        })
        .detach();
        let home_page = cx.new(|cx| {
            let (account, library) = (account.clone(), library.clone());
            HomePage::new(account, library, playback.clone(), window, cx)
        });
        cx.subscribe(&home_page, |this, _, go, cx| match go {
            Go::Library(tab) => {
                this.library_page.update(cx, |page, cx| page.show(*tab, cx));
                this.go_to(Page::Library, cx);
            }
            Go::Collection(collection) => this.open(collection, cx),
        })
        .detach();
        let library_page = cx.new(|cx| LibraryPage::new(library.clone(), playback.clone(), cx));
        cx.subscribe(&library_page, |this, _, Open(collection), cx| {
            this.open(collection, cx);
        })
        .detach();
        let search_page =
            cx.new(|cx| SearchPage::new(library.clone(), playback.clone(), window, cx));
        cx.subscribe(&search_page, |this, _, Open(collection), cx| {
            this.open(collection, cx);
        })
        .detach();

        let week_page =
            cx.new(|cx| WeekPage::new(history.clone(), library.clone(), playback.clone(), cx));
        settings::keep_past(&history, &search_page, cx);
        let history_page =
            cx.new(|cx| HistoryPage::new(history, library.clone(), playback.clone(), cx));
        cx.subscribe(&library, |this, _, Open(collection), cx| {
            this.open(collection, cx);
        })
        .detach();
        let notes = &mut Theme::global_mut(cx).notification;
        notes.margins.bottom = NOTE_BOTTOM;
        notes.width = NOTE_WIDTH;
        cx.subscribe(&library, |this, _, Deleted(uri), cx| this.leave(uri, cx))
            .detach();
        cx.subscribe_in(&library, window, |_, _, notice: &Notice, window, cx| {
            let shown = if notice.is_tip { TIP_SHOWN } else { NOTE_SHOWN };
            let note = Notification::new()
                .id::<Note>()
                .placement(Anchor::BottomCenter)
                .closable(false);
            let text = notice.text.clone();
            let note = match notice.undo.clone() {
                Some(undo) => note
                    .content(move |_, _, cx| {
                        let undo = undo.clone();
                        let button = icon_button("undo", Glyph::Undo, t!("Undo"), cx)
                            .size(px(28.))
                            // The icon is as far from the edge as the text, and the message as
                            // tall as one without a button.
                            .mr(-px(7.))
                            .my(-px(4.))
                            .on_click(cx.listener(move |note, _, window, cx| {
                                undo.run(cx);
                                note.dismiss(window, cx);
                            }));
                        h_flex()
                            .gap_3()
                            .justify_between()
                            .text_sm()
                            .line_height(px(20.))
                            .child(div().min_w_0().child(text.clone()))
                            .child(button.flex_none())
                            .into_any_element()
                    })
                    .timeout(Some(NOTE_WITH_UNDO_SHOWN)),
                None => note.message(text).timeout(Some(shown)),
            };
            window.push_notification(note, cx);
        })
        .detach();
        let queue = cx.new(|cx| QueuePanel::new(playback.clone(), library.clone(), cx));
        let player_bar = cx.new(|cx| PlayerBar::new(playback.clone(), library.clone(), window, cx));
        let lyrics = cx.new(|cx| LyricsScreen::new(playback.clone(), library.clone(), cx));
        let now_playing = cx.new(|cx| NowPlaying::new(playback.clone(), window, cx));
        Self {
            focus,
            account,
            sidebar,
            library,
            home_page,
            library_page,
            search_page,
            week_page,
            history_page,
            collection_page: None,
            page: start_page,
            history: Vec::new(),
            next: None,
            playback,
            player_bar,
            lyrics,
            covered: false,
            queue,
            queue_open: false,
            memory,
            heard: None,
            saving: Task::ready(()),
            _now_playing: now_playing,
        }
    }

    /// Keeps what should be the same next time, once it has settled.
    fn remember(&mut self, cx: &mut Context<Self>) {
        let memory = Memory {
            listening: self.playback.read(cx).habits(),
            sidebar_collapsed: self.sidebar.read(cx).is_collapsed(),
            ..self.memory
        };
        self.keep(memory, cx);
    }

    /// Shows a tip, unless that happened before.
    fn tip(
        &mut self,
        seen: fn(&mut Tips) -> &mut bool,
        text: impl FnOnce(&App) -> Option<String>,
        cx: &mut Context<Self>,
    ) {
        let mut memory = self.memory;
        if std::mem::replace(seen(&mut memory.tips), true) {
            return;
        }
        if let Some(text) = text(cx) {
            self.keep(memory, cx);
            self.library.update(cx, |_, cx| say_tip(text, cx));
        }
    }

    /// The second song, since a tip may have led to the first one.
    fn follow_songs(&mut self, cx: &mut Context<Self>) {
        let playback = self.playback.read(cx);
        let playing = playback.is_playing().then(|| playback.track()).flatten();
        let Some(uri) = playing.map(|track| track.uri().clone()) else {
            return;
        };
        if self.heard.as_ref() == Some(&uri) {
            return;
        }
        let is_first = self.heard.replace(uri).is_none();
        if !is_first && !self.lyrics.read(cx).is_open() {
            let text = |_: &App| {
                Some(t!(
                    "Press {keys} to see the lyrics",
                    keys = keymap::lyrics()
                ))
            };
            self.tip(|tips| &mut tips.lyrics, text, cx);
        }
    }

    fn keep(&mut self, memory: Memory, cx: &mut Context<Self>) {
        if self.memory == memory {
            return;
        }
        self.memory = memory;
        self.saving = cx.spawn(async move |_, cx| {
            cx.background_executor().timer(SETTLE).await;
            cx.background_executor()
                .spawn(async move { memory.save() })
                .await;
        });
    }

    fn go_to(&self, page: Page, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.go_to(page, cx));
    }

    /// Shows a collection, with a way back to the page in view.
    fn open(&mut self, collection: &Collection, cx: &mut Context<Self>) {
        self.show_lyrics(false, cx);
        let page = Page::Collection(collection.clone());
        if self.page == page {
            return;
        }
        let mut history = self.history.clone();
        history.push(Visited(self.page.clone(), self.collection_page.clone()));
        self.next = Some((history, None));
        self.go_to(page, cx);
    }

    /// Slides the lyrics over the page, or away from it.
    fn show_lyrics(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.lyrics.read(cx).is_open() == open {
            return;
        }
        self.lyrics
            .update(cx, |lyrics, cx| lyrics.set_open(open, cx));
        self.player_bar
            .update(cx, |bar, cx| bar.set_lyrics_open(open, cx));
        cx.notify();
    }

    fn show_queue(&mut self, open: bool, cx: &mut Context<Self>) {
        self.queue_open = open;
        self.player_bar
            .update(cx, |bar, cx| bar.set_queue_open(open, cx));
        cx.notify();
    }

    /// Goes away from a playlist that no longer exists.
    fn leave(&mut self, uri: &str, cx: &mut Context<Self>) {
        let is_gone = |page: &Page| matches!(page, Page::Collection(one) if &*one.uri == uri);
        self.history.retain(|Visited(page, _)| !is_gone(page));
        if is_gone(&self.page) {
            self.go_back(cx);
        }
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        let mut history = self.history.clone();
        let Visited(page, view) = history.pop().unwrap_or(Visited(Page::Home, None));
        self.next = Some((history, view));
        self.go_to(page, cx);
    }

    /// Shows the page that is selected in the sidebar.
    fn follow_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let page = self.sidebar.read(cx).page().clone();
        if self.page == page {
            return;
        }
        self.show_lyrics(false, cx);
        self.page = page.clone();
        // Whoever goes somewhere through the sidebar starts anew.
        (self.history, self.collection_page) = self.next.take().unwrap_or_default();
        match page {
            Page::Search => self
                .search_page
                .update(cx, |search, cx| search.focus(window, cx)),
            Page::MyWeek => self.week_page.update(cx, WeekPage::open),
            Page::History => self.history_page.update(cx, HistoryPage::open),
            Page::Collection(collection) if self.collection_page.is_none() => {
                let (library, playback) = (self.library.clone(), self.playback.clone());
                let from = self.history.last().map(|Visited(page, _)| page.title());
                let page = cx
                    .new(|cx| CollectionPage::new(collection, from, library, playback, window, cx));
                cx.subscribe(&page, |this, _, _: &Back, cx| this.go_back(cx))
                    .detach();
                self.collection_page = Some(page);
                self.tip(|tips| &mut tips.swipe, swipe_tip, cx);
            }
            _ => {}
        }
    }

    fn open_search(&mut self, _: &OpenSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.show_lyrics(false, cx);
        self.go_to(Page::Search, cx);
        self.search_page
            .update(cx, |search, cx| search.focus(window, cx));
    }

    fn toggle_play(&mut self, _: &TogglePlay, window: &mut Window, cx: &mut Context<Self>) {
        // Space belongs to a control that was reached with Tab; let it have the key.
        if !self.focus.is_focused(window) {
            cx.propagate();
            return;
        }
        self.update_playback(cx, Playback::toggle_play);
    }

    /// The commands only make sense with the app in view.
    fn with_commands(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.key_context(keymap::WORKSPACE)
            .on_action(cx.listener(Self::toggle_play))
            .on_action(cx.listener(Self::open_search))
            .on_action(cx.listener(|this, _: &NextTrack, _, cx| {
                this.update_playback(cx, Playback::next);
            }))
            .on_action(cx.listener(|this, _: &PreviousTrack, _, cx| {
                this.update_playback(cx, Playback::previous);
            }))
            .on_action(cx.listener(|this, _: &ToggleMute, _, cx| {
                this.update_playback(cx, Playback::toggle_mute);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                settings::open(Section::General, this.account.clone(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleLyrics, window, cx| {
                let open = !this.lyrics.read(cx).is_open();
                // Space would otherwise go to whatever is hidden below.
                this.focus.focus(window, cx);
                this.show_lyrics(open, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleQueue, window, cx| {
                // The lyrics would cover it.
                let covered = this.lyrics.read(cx).is_open();
                this.focus.focus(window, cx);
                this.show_lyrics(false, cx);
                this.show_queue(covered || !this.queue_open, cx);
            }))
            .on_action(cx.listener(|this, _: &NewPlaylist, window, cx| {
                new_playlist(&this.library, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseLyrics, _, cx| {
                if this.lyrics.read(cx).is_open() {
                    this.show_lyrics(false, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.sidebar.update(cx, Sidebar::toggle);
            }))
    }

    /// `lyrics` and `queue` say how far those have come in, from 0 to 1.
    fn render_app(
        &mut self,
        lyrics: f32,
        queue: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let covered = lyrics == 1.;
        // What the lyrics cover is not painted, so there is no picture to keep when it shows again.
        let has_pictures = covered || !self.covered;
        self.covered = covered;
        let art = (self.page == Page::Home && !covered).then(|| {
            let art = self.home_page.read(cx).art().clone();
            div().absolute().inset_0().overflow_hidden().child(art)
        });
        let sidebar_width = self
            .sidebar
            .update(cx, |sidebar, cx| sidebar.slide(window, cx));
        let page = match (&self.page, &self.collection_page) {
            (Page::Home, _) => kept(&self.home_page, has_pictures),
            (Page::Library, _) => kept(&self.library_page, has_pictures),
            (Page::Search, _) => kept(&self.search_page, has_pictures),
            (Page::MyWeek, _) => kept(&self.week_page, has_pictures),
            (Page::History, _) => kept(&self.history_page, has_pictures),
            (Page::Collection(_), Some(page)) => kept(page, has_pictures),
            // The settings are a popup, and a collection always has its page.
            (Page::Settings | Page::Collection(_), _) => div().into_any_element(),
        };
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    // Once the lyrics cover it, it is only kept so it looks the same afterwards.
                    .child(
                        h_flex()
                            .size_full()
                            .items_stretch()
                            .when(covered, |this| this.invisible())
                            .child(
                                div()
                                    .flex_none()
                                    .h_full()
                                    .w(sidebar_width)
                                    .child(kept(&self.sidebar, has_pictures)),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_w_0()
                                    .children(art)
                                    .child(page),
                            )
                            .when(queue > 0., |this| {
                                this.child(
                                    div()
                                        .flex_none()
                                        .h_full()
                                        .w(QUEUE_WIDTH * queue)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(QUEUE_WIDTH)
                                                .child(kept(&self.queue, has_pictures)),
                                        ),
                                )
                            }),
                    )
                    .when(lyrics > 0., |this| this.child(self.render_lyrics(lyrics))),
            )
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .h(SEEK_BAR_HEIGHT)
                    .child(kept(self.player_bar.read(cx).seek_bar(), true)),
            )
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .h(PLAYER_BAR_HEIGHT)
                    .child(kept(&self.player_bar, true)),
            )
            .with_animation("app", Animation::new(FADE), |app, shown| app.opacity(shown))
    }

    /// The lyrics come up from behind the player, over everything else.
    fn render_lyrics(&self, shown: f32) -> impl IntoElement + use<> {
        div()
            .absolute()
            .top(-TITLE_BAR_HEIGHT)
            .left_0()
            .right_0()
            .bottom_0()
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .size_full()
                    .top(relative(1. - shown))
                    .opacity((shown * 1.6).min(1.))
                    .child(kept(&self.lyrics, true)),
            )
    }

    fn update_playback(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Playback)) {
        self.playback.update(cx, |playback, cx| {
            change(playback);
            cx.notify();
        });
    }
}

/// A part of the window that fills its place. It is only drawn again once it says that it changed,
/// so that whatever moves elsewhere costs little. Without `has_picture` it is drawn in any case.
fn kept<V: Render>(view: &Entity<V>, has_picture: bool) -> AnyElement {
    if has_picture {
        let size = StyleRefinement::default().size_full();
        view.clone().cached(size).into_any_element()
    } else {
        view.clone().into_any_element()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let motion = &cx.theme().motion;
        let slide = Transition::new(motion.duration_slow).easing(motion.easing_move.clone());
        let open = if self.lyrics.read(cx).is_open() {
            1.
        } else {
            0.
        };
        let lyrics = transition("lyrics-shown", open, slide.clone(), window, cx);
        let open = if self.queue_open { 1. } else { 0. };
        let queue = transition("queue-shown", open, slide, window, cx);
        // One for all popups. Each would bring its own and fade it in, so the app would light up
        // for a moment whenever a popup opens another.
        let has_popup = window.has_active_dialog(cx);
        let motion = &cx.theme().motion;
        let fade = Transition::new(motion.duration_normal).easing(motion.easing_move.clone());
        let dim = transition("dim", if has_popup { 1. } else { 0. }, fade, window, cx);
        self.with_commands(window_frame(cx), cx)
            .track_focus(&self.focus)
            .child(self.render_app(lyrics, queue, window, cx))
            .when(dim > 0., |this| {
                let dark = theme::dim(cx).opacity(dim);
                this.child(div().absolute().inset_0().bg(dark))
            })
    }
}
