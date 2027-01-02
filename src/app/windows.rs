//! The app's window: a small one for the welcome screen, or the full one for everything else.

use gpui_kit::{
    AnyWindowHandle, App, Bounds, Context, DisplayId, Entity, Global, Pixels, Size, Task,
    TitlebarOptions, WindowBounds, WindowOptions, component::TitleBar, point, prelude::*, px, size,
};

use super::{memory::Memory, put_away::put_away, workspace::Workspace};
use crate::{
    account::Account,
    history::History,
    library::Library,
    onboarding::{Onboarding, Stage},
    player::{Keeper, Playback},
    settings,
    spotify::{linked, set_crossfade, set_equalizer, set_output, set_pause_on_change},
    youtube,
};

const WELCOME_SIZE: Size<Pixels> = size(px(680.), px(480.));
const APP_SIZE: Size<Pixels> = size(px(1200.), px(800.));
const MIN_APP_SIZE: Size<Pixels> = size(px(860.), px(580.));

/// Keeps the window that fits the [`Stage`], and what outlasts a change of windows.
struct Windows {
    playback: Entity<Playback>,
    library: Entity<Library>,
    account: Entity<Account>,
    onboarding: Entity<Onboarding>,
    history: Entity<History>,
    _keeper: Entity<Keeper>,
    /// The window on screen, and what it is for.
    current: Option<(Stage, AnyWindowHandle)>,
    /// The next window is on its way.
    opening: bool,
}

struct Running(Entity<Windows>);

impl Global for Running {}

/// Opens the first window, as soon as it is known whether there is a saved login.
pub fn init(cx: &mut App) {
    let windows = cx.new(Windows::new);
    cx.set_global(Running(windows));
}

/// The window on screen, or the one that was put away, and what it is for.
fn current(cx: &App) -> Option<(Stage, AnyWindowHandle)> {
    let Running(windows) = cx.try_global()?;
    windows.read(cx).current
}

/// Brings back the window that was put away.
pub fn show(cx: &mut App) {
    if let Some((_, window)) = current(cx) {
        let _ = window.update(cx, |_, window, _| window.activate_window());
    }
}

/// Does the same as the window's own button.
pub fn close(cx: &mut App) {
    let Some((stage, window)) = current(cx) else {
        return;
    };
    // The window is still busy with the shortcut that asked for this.
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, cx| {
            // No music plays yet on the welcome screen.
            if stage == Stage::Welcome || !put_away(window, cx) {
                window.remove_window();
            }
        });
    });
}

impl Windows {
    fn new(cx: &mut Context<Self>) -> Self {
        let sound = settings::get(cx).sound();
        let playback = cx.new(|_| Playback::new(Memory::load().listening, sound));
        youtube::set_limit(settings::get(cx).saved_songs_gb);
        set_equalizer(settings::get(cx).levels());
        set_crossfade(settings::get(cx).crossfade);
        let settings = settings::get(cx);
        set_output(settings.play_on.as_deref());
        set_pause_on_change(settings.pause_on_device_change);
        if let Some(group) = linked() {
            group.adjust(&settings.orbit_link);
        }
        settings::observe_in_view(cx, |this, cx| {
            youtube::set_limit(settings::get(cx).saved_songs_gb);
            set_equalizer(settings::get(cx).levels());
            set_crossfade(settings::get(cx).crossfade);
            let settings = settings::get(cx);
            set_output(settings.play_on.as_deref());
            set_pause_on_change(settings.pause_on_device_change);
            if let Some(group) = linked() {
                group.adjust(&settings.orbit_link);
            }
            let source = settings::get(cx).music_from;
            this.account
                .update(cx, |account, cx| account.choose_source(source, cx));
            let sound = settings::get(cx).sound();
            this.playback
                .update(cx, |playback, _| playback.set_sound(sound));
        });
        let library = cx.new(|_| Library::new());
        let its_library = library.clone();
        settings::observe_in_view(cx, move |_, cx| {
            its_library.update(cx, Library::follow_settings);
        });
        cx.observe(&library, |this, library, cx| {
            let songs = library.read(cx).other_liked_songs(cx);
            let liked = library.read(cx).liked_songs();
            let likes_nothing = liked.is_some_and(|songs| songs.is_empty());
            this.playback.update(cx, |playback, _| {
                playback.set_liked_songs(songs);
                playback.set_likes_nothing(likes_nothing);
            });
        })
        .detach();
        let source = settings::get(cx).music_from;
        let account = cx.new(|cx| Account::new(playback.clone(), library.clone(), source, cx));
        let onboarding = cx.new(|cx| Onboarding::new(account.clone(), cx));
        cx.observe(&onboarding, |this, _, cx| this.follow(cx))
            .detach();
        let history = cx.new(|cx| History::new(library.clone(), playback.clone(), cx));
        let keeper = cx.new(|cx| Keeper::new(playback.clone(), cx));
        Self {
            playback,
            library,
            account,
            onboarding,
            history,
            _keeper: keeper,
            current: None,
            opening: false,
        }
    }

    /// Swaps the window if the stage calls for another one.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let stage = self.onboarding.read(cx).stage();
        let shown = self.current.map_or(Stage::Undecided, |(stage, _)| stage);
        if self.opening || stage == shown || stage == Stage::Undecided {
            return;
        }
        self.opening = true;
        let opened = self.open(stage, cx);
        cx.spawn(async move |this, cx| {
            let opened = opened.await;
            let _ = this.update(cx, |this, cx| {
                this.opening = false;
                match opened {
                    Ok(window) => {
                        // Only now, because the app quits with its last window.
                        if let Some((_, old)) = this.current.replace((stage, window)) {
                            let _ = old.update(cx, |_, window, _| window.remove_window());
                        }
                        // The stage may have changed meanwhile.
                        this.follow(cx);
                    }
                    Err(error) => {
                        log::error!("Could not open a window: {error}");
                        // Nobody could tell that it is running.
                        if this.current.is_none() {
                            cx.quit();
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn open(
        &self,
        stage: Stage,
        cx: &mut Context<Self>,
    ) -> Task<gpui_kit::Result<AnyWindowHandle>> {
        // Stays on the display the person is using it on.
        let display = self.current.and_then(|(_, window)| {
            let display = window.update(cx, |_, window, cx| window.display(cx));
            Some(display.ok()??.id())
        });
        let options = options(stage, display, cx);
        if stage == Stage::Welcome {
            let onboarding = self.onboarding.clone();
            let opened = gpui_kit::open_window(options, cx, |_, _| onboarding);
            return cx.spawn(async move |_, _| Ok(opened.await?.0));
        }
        let (account, library) = (self.account.clone(), self.library.clone());
        let (playback, history) = (self.playback.clone(), self.history.clone());
        let opened = gpui_kit::open_window(options, cx, |window, cx| {
            window.on_window_should_close(cx, |window, cx| !put_away(window, cx));
            cx.new(|cx| Workspace::new(account, library, playback, history, window, cx))
        });
        cx.spawn(async move |_, _| Ok(opened.await?.0))
    }
}

fn options(stage: Stage, display: Option<DisplayId>, cx: &App) -> WindowOptions {
    let welcome = stage == Stage::Welcome;
    let size = if welcome { WELCOME_SIZE } else { APP_SIZE };
    let bounds = Bounds::centered(display, size, cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(if welcome { WELCOME_SIZE } else { MIN_APP_SIZE }),
        is_resizable: !welcome,
        display_id: display,
        titlebar: Some(TitlebarOptions {
            title: Some(crate::NAME.into()),
            appears_transparent: true,
            // In line with the sidebar's icons, and centered in the title bar.
            traffic_light_position: Some(point(px(17.), px(13.))),
        }),
        app_id: Some(super::ID.into()),
        ..TitleBar::window_options()
    }
}
