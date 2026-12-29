use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt, Context, Div, Entity, FocusHandle, Task, Window,
    component::{WindowExt, h_flex, v_flex},
    div,
    prelude::*,
};

use super::{keymap, memory::Memory};
use crate::{
    account::Account,
    home::{Go, HomePage},
    library::{Back, CollectionPage, Library, LibraryPage, Open},
    player::{NextTrack, Playback, PlayerBar, PreviousTrack, ToggleMute, TogglePlay},
    search::{OpenSearch, SearchPage},
    settings::{self, OpenSettings, Section, StartPage},
    sidebar::{Page, Sidebar, ToggleSidebar},
    spotify::Collection,
    ui::{heading, window_frame},
};

/// How long the app takes to appear.
const FADE: Duration = Duration::from_millis(250);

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
    /// Where to go back to from a collection, if it was opened from another page.
    back_to: Option<Page>,
    playback: Entity<Playback>,
    player_bar: Entity<PlayerBar>,
    memory: Memory,
    saving: Task<()>,
}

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
        let library_page = cx.new(|cx| LibraryPage::new(library.clone(), cx));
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

        let player_bar = cx.new(|cx| PlayerBar::new(playback.clone(), window, cx));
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
            back_to: None,
            playback,
            player_bar,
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
        self.back_to = Some(self.page.clone());
        self.go_to(Page::Collection(collection.clone()), cx);
    }

    /// Shows the page that is selected in the sidebar.
    fn follow_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let page = self.sidebar.read(cx).page().clone();
        if self.page == page {
            return;
        }
        self.page = page.clone();
        self.collection_page = None;
        let back_to = self.back_to.take();
        match page {
            Page::Search => self
                .search_page
                .update(cx, |search, cx| search.focus(window, cx)),
            Page::Collection(collection) => {
                let (library, playback) = (self.library.clone(), self.playback.clone());
                let from = back_to.as_ref().map(Page::title);
                let page =
                    cx.new(|cx| CollectionPage::new(collection, from, library, playback, cx));
                cx.subscribe(&page, move |this, _, _: &Back, cx| {
                    this.go_to(back_to.clone().unwrap_or(Page::Home), cx);
                })
                .detach();
                self.collection_page = Some(page);
            }
            _ => {}
        }
    }

    fn open_search(&mut self, _: &OpenSearch, window: &mut Window, cx: &mut Context<Self>) {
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
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.sidebar.update(cx, Sidebar::toggle);
            }))
    }

    fn render_app(&self) -> impl IntoElement + use<> {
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
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.sidebar.clone())
                    .child(div().flex_1().min_w_0().child(page)),
            )
            .child(self.player_bar.clone())
            .with_animation("app", Animation::new(FADE), |app, shown| app.opacity(shown))
    }

    fn update_playback(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Playback)) {
        self.playback.update(cx, |playback, cx| {
            change(playback);
            cx.notify();
        });
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.with_commands(window_frame(cx), cx)
            .track_focus(&self.focus)
            .child(self.render_app())
    }
}
