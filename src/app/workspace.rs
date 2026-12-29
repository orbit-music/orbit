use std::time::Duration;

use gpui_kit::{
    Anchor, Animation, AnimationExt, Context, Div, Entity, FocusHandle, Pixels, Task, Window,
    base::{Transition, transition},
    component::{
        ActiveTheme, Sizable, Theme, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        notification::Notification,
        v_flex,
    },
    div,
    prelude::*,
    px, relative,
};

use super::{keymap, memory::Memory};
use crate::{
    account::Account,
    home::{Go, HomePage},
    library::{
        Back, CollectionPage, Deleted, Library, LibraryPage, NewPlaylist, Notice, Open,
        new_playlist,
    },
    lyrics::{CloseLyrics, LyricsScreen, ToggleLyrics},
    player::{
        NextTrack, Playback, PlayerBar, PreviousTrack, QUEUE_WIDTH, QueuePanel, ToggleMute,
        TogglePlay, ToggleQueue,
    },
    search::{OpenSearch, SearchPage},
    settings::{self, OpenSettings, Section, StartPage},
    sidebar::{Page, Sidebar, ToggleSidebar},
    spotify::Collection,
    ui::{TITLE_BAR_HEIGHT, heading, window_frame},
};

/// How long the app takes to appear.
const FADE: Duration = Duration::from_millis(250);

/// How long a note about something that was done stays.
const NOTE_SHOWN: Duration = Duration::from_secs(3);
/// Long enough to decide.
const NOTE_WITH_UNDO_SHOWN: Duration = Duration::from_secs(6);
const NOTE_WIDTH: Pixels = px(300.);
/// Above the player.
const NOTE_BOTTOM: Pixels = px(116.);

/// How long to wait for more changes before saving what to remember.
const SETTLE: Duration = Duration::from_millis(500);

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
    queue: Entity<QueuePanel>,
    queue_open: bool,
    memory: Memory,
    saving: Task<()>,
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
        cx.observe(&playback, |this, _, cx| this.remember(cx))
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
            let note = Notification::new()
                .id::<Note>()
                .message(notice.text.clone())
                .placement(Anchor::BottomCenter)
                .closable(false);
            let note = match notice.undo.clone() {
                Some(undo) => note
                    .action(move |_, _, cx| {
                        let undo = undo.clone();
                        Button::new("undo")
                            .ghost()
                            .small()
                            .label("Undo")
                            .on_click(cx.listener(move |note, _, window, cx| {
                                undo.run(cx);
                                note.dismiss(window, cx);
                            }))
                    })
                    .timeout(Some(NOTE_WITH_UNDO_SHOWN)),
                None => note.timeout(Some(NOTE_SHOWN)),
            };
            window.push_notification(note, cx);
        })
        .detach();
        let queue = cx.new(|cx| QueuePanel::new(playback.clone(), library.clone(), cx));
        let player_bar = cx.new(|cx| PlayerBar::new(playback.clone(), library.clone(), window, cx));
        let lyrics = cx.new(|cx| LyricsScreen::new(playback.clone(), library.clone(), cx));
        Self {
            focus,
            account,
            sidebar,
            library,
            home_page,
            library_page,
            search_page,
            collection_page: None,
            page: start_page,
            history: Vec::new(),
            next: None,
            playback,
            player_bar,
            lyrics,
            queue,
            queue_open: false,
            memory,
            saving: Task::ready(()),
        }
    }

    /// Keeps what should be the same next time, once it has settled.
    fn remember(&mut self, cx: &mut Context<Self>) {
        let memory = Memory {
            listening: self.playback.read(cx).habits(),
            sidebar_collapsed: self.sidebar.read(cx).is_collapsed(),
        };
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
            Page::Collection(collection) if self.collection_page.is_none() => {
                let (library, playback) = (self.library.clone(), self.playback.clone());
                let from = self.history.last().map(|Visited(page, _)| page.title());
                let page =
                    cx.new(|cx| CollectionPage::new(collection, from, library, playback, cx));
                cx.subscribe(&page, |this, _, _: &Back, cx| this.go_back(cx))
                    .detach();
                self.collection_page = Some(page);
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
                settings::open(Section::Appearance, this.account.clone(), window, cx);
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
    fn render_app(&self, lyrics: f32, queue: f32) -> impl IntoElement + use<> {
        let page = match (&self.page, &self.collection_page) {
            (Page::Home, _) => self.home_page.clone().into_any_element(),
            (Page::Library, _) => self.library_page.clone().into_any_element(),
            (Page::Search, _) => self.search_page.clone().into_any_element(),
            (Page::Collection(_), Some(page)) => page.clone().into_any_element(),
            // The other pages are still to come; for now they only say their name.
            (page, _) => div().p_8().child(heading(page.title())).into_any_element(),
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
                            .when(lyrics == 1., |this| this.invisible())
                            .child(self.sidebar.clone())
                            .child(div().flex_1().min_w_0().child(page))
                            .when(queue > 0., |this| {
                                this.child(
                                    div()
                                        .flex_none()
                                        .h_full()
                                        .w(QUEUE_WIDTH * queue)
                                        .overflow_hidden()
                                        .child(self.queue.clone()),
                                )
                            }),
                    )
                    .when(lyrics > 0., |this| this.child(self.render_lyrics(lyrics))),
            )
            .child(self.player_bar.clone())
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
                    .child(self.lyrics.clone()),
            )
    }

    fn update_playback(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Playback)) {
        self.playback.update(cx, |playback, cx| {
            change(playback);
            cx.notify();
        });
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
        self.with_commands(window_frame(cx), cx)
            .track_focus(&self.focus)
            .child(self.render_app(lyrics, queue))
    }
}
