use std::ops::Range;

use gpui_kit::{
    AnyElement, App, Context, Div, Entity, EventEmitter, Pixels, SharedString,
    UniformListScrollHandle, Window,
    component::{
        ActiveTheme, Selectable, Sizable,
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
    Library, Shelf,
    card::{CARD_PADDING, card, card_skeleton, columns},
    menus::CollectionMenu,
};
use crate::{
    language::translate,
    player::Playback,
    spotify::Collection,
    ui::{fade_in, heading, pulse, track_width},
};

/// Someone wants to see what is in this.
pub struct Open(pub Collection);

/// Everything the person saved, as covers in a grid.
pub struct LibraryPage {
    library: Entity<Library>,
    playback: Entity<Playback>,
    tab: Tab,
    /// The grid's width, once it has been laid out.
    width: Pixels,
    scroll: UniformListScrollHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Playlists,
    Albums,
    Artists,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Playlists, Tab::Albums, Tab::Artists];

    fn label(self) -> &'static str {
        match self {
            Tab::Playlists => t!("Playlists"),
            Tab::Albums => t!("Albums"),
            Tab::Artists => t!("Artists"),
        }
    }

    fn shelf(self, library: &Library) -> &Shelf {
        match self {
            Tab::Playlists => library.playlists(),
            Tab::Albums => library.albums(),
            Tab::Artists => library.artists(),
        }
    }

    fn when_empty(self) -> &'static str {
        match self {
            Tab::Playlists => t!("Playlists you make or save on Spotify show up here"),
            Tab::Albums => t!("Albums you save on Spotify show up here"),
            Tab::Artists => t!("Artists you follow show up here"),
        }
    }
}

impl EventEmitter<Open> for LibraryPage {}

impl LibraryPage {
    pub fn new(
        library: Entity<Library>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        Self {
            library,
            playback,
            tab: Tab::Playlists,
            width: px(0.),
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            self.scroll = UniformListScrollHandle::new();
            cx.notify();
        }
    }

    fn render_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        h_flex().gap_1().ml(-px(10.)).children(Tab::ALL.map(|tab| {
            Button::new(tab.label())
                .ghost()
                .label(tab.label())
                .selected(self.tab == tab)
                .on_click(cx.listener(move |this, _, _, cx| this.show(tab, cx)))
        }))
    }

    fn render_contents(&self, cx: &mut Context<Self>) -> AnyElement {
        let library = self.library.read(cx);
        let shelf = self.tab.shelf(library);
        if library.is_loading(shelf) {
            return pulse("library-loading", self.render_skeleton(cx)).into_any_element();
        }
        if !library.is_connected() {
            let text = t!("Sign in with Spotify to see your library");
            return sign_in_first(text, &self.library, cx).into_any_element();
        }
        match shelf {
            // Handled above.
            Shelf::Loading => div().into_any_element(),
            Shelf::Failed => message(t!("Couldn't load this part of your library"), cx)
                .child(try_again(cx.listener(|this, _, _, cx| {
                    this.library.update(cx, Library::load);
                })))
                .into_any_element(),
            Shelf::Ready(collections) if collections.is_empty() => {
                message(self.tab.when_empty(), cx).into_any_element()
            }
            Shelf::Ready(collections) => {
                let rows = collections.len().div_ceil(columns(self.width));
                let id = SharedString::from(format!("library-{}", self.tab.label()));
                fade_in(id, self.render_grid(rows, cx)).into_any_element()
            }
        }
    }

    /// Fills the page, however large it is.
    fn render_skeleton(&self, cx: &Context<Self>) -> Div {
        const ROWS: usize = 6;
        let columns = columns(self.width);
        let width = self.width / columns as f32;
        let round = self.tab == Tab::Artists;
        track_width(div(), |this| &mut this.width, cx)
            .size_full()
            .overflow_hidden()
            .when(self.width > px(0.), |this| {
                this.children((0..ROWS).map(|_| {
                    h_flex().children((0..columns).map(|_| card_skeleton(width, round, cx)))
                }))
            })
    }

    fn render_grid(&self, rows: usize, cx: &mut Context<Self>) -> Div {
        let grid = uniform_list("library-grid", rows, cx.processor(Self::render_rows))
            .size_full()
            .track_scroll(&self.scroll);
        track_width(div(), |this| &mut this.width, cx)
            .size_full()
            .when(self.width > px(0.), |this| this.child(grid))
    }

    fn render_rows(
        &mut self,
        rows: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let columns = columns(self.width);
        let card_width = self.width / columns as f32;
        let shelf = self.tab.shelf(self.library.read(cx)).collections();
        rows.map(|row| {
            let cards = shelf.iter().skip(row * columns).take(columns);
            h_flex().children(cards.map(|collection| {
                let opened = collection.clone();
                let open = cx.listener(move |_, _, _, cx| cx.emit(Open(opened.clone())));
                let menu = CollectionMenu {
                    library: self.library.clone(),
                    playback: self.playback.clone(),
                    collection: collection.clone(),
                };
                menu.on(card(collection, card_width, cx).on_click(open))
            }))
        })
        .collect()
    }
}

impl Render for LibraryPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .pt_8()
            .child(
                v_flex()
                    .px_8()
                    .pb_4()
                    .gap_4()
                    .child(heading(t!("Library")))
                    .child(self.render_tabs(cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    // Lets go of the covers when the page closes.
                    .image_cache(retain_all("library-covers"))
                    .child(
                        // The covers line up with the title, and their hover reaches past it.
                        div()
                            .size_full()
                            .px(px(32.) - CARD_PADDING)
                            .child(self.render_contents(cx)),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

/// What pages say without a connection.
pub const OUT_OF_REACH: &str = text!("Can't reach Spotify. Check your internet connection.");

/// Says why there is nothing to see before someone is signed in, which is `text` unless it is about
/// to happen or cannot.
pub fn sign_in_first(text: &'static str, library: &Entity<Library>, cx: &App) -> Div {
    let library = library.read(cx);
    if library.is_out_of_reach() {
        message(translate(OUT_OF_REACH), cx)
    } else if library.is_connecting() {
        message("", cx)
    } else {
        message(text, cx)
    }
}

/// Says why there is nothing to see, in the middle of the space.
pub fn message(text: impl Into<SharedString>, cx: &App) -> Div {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_3()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

pub fn try_again(
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new("try-again")
        .small()
        .label(t!("Try again"))
        .on_click(on_click)
}
