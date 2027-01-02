use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FontWeight, Hsla, Pixels, SharedString, Window,
    base::{Transition, transition},
    component::{
        ActiveTheme, Icon, Sizable, button::Button, h_flex, scroll::ScrollableElement, v_flex,
    },
    div, linear_color_stop, linear_gradient,
    prelude::*,
    px,
};

use super::{
    Page, ToggleSidebar,
    account_row::account_row,
    layout,
    row::{Row, cell, end, title_column},
};
use crate::{
    account::Account,
    library::{CollectionMenu, Library, NewPlaylist, Shelf},
    player::Playback,
    settings::{self, Section},
    ui::{Glyph, bone, fade_in, icon_button, pulse, text_bone},
};

pub struct Sidebar {
    account: Entity<Account>,
    library: Entity<Library>,
    playback: Entity<Playback>,
    page: Page,
    collapsed: bool,
    /// How far it is open right now, from 0 to 1.
    expansion: f32,
}

impl Sidebar {
    pub fn new(
        page: Page,
        collapsed: bool,
        account: Entity<Account>,
        library: Entity<Library>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&account, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |this, library, cx| {
            // Whoever signed out takes their music along.
            if !library.read(cx).is_connected() && matches!(this.page, Page::Collection(_)) {
                this.page = Page::Home;
            }
            cx.notify();
        })
        .detach();
        Self {
            account,
            library,
            playback,
            page,
            collapsed,
            expansion: 1.,
        }
    }

    /// Opens or closes further. Returns how wide it is, which has to be known to keep its picture.
    pub fn slide(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Pixels {
        let motion = &cx.theme().motion;
        let policy = Transition::new(motion.duration_slow).easing(motion.easing_move.clone());
        let target = if self.collapsed { 0. } else { 1. };
        self.expansion = transition("sidebar-expansion", target, policy, window, cx);
        layout::width(self.expansion)
    }

    pub fn page(&self) -> &Page {
        &self.page
    }

    pub fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    pub fn go_to(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.collapsed = !self.collapsed;
        cx.notify();
    }

    fn select(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        // A popup, so the page behind it stays.
        if page == Page::Settings {
            settings::open(Section::General, self.account.clone(), window, cx);
            return;
        }
        self.go_to(page, cx);
    }

    fn render_header(&self, expansion: f32, cx: &Context<Self>) -> impl IntoElement {
        let title_opacity = layout::title_opacity(expansion);
        let label = if self.collapsed {
            t!("Expand sidebar")
        } else {
            t!("Collapse sidebar")
        };
        h_flex()
            .relative()
            .flex_none()
            .h(layout::HEADER_HEIGHT)
            .mx(layout::GUTTER)
            .child(
                cell().opacity(title_opacity).child(
                    Icon::new(Glyph::Logo)
                        .size(layout::LOGO_SIZE)
                        .text_color(cx.theme().foreground),
                ),
            )
            .child(
                title_column(title_opacity)
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().foreground)
                    .child(crate::NAME),
            )
            // Pinned to the right edge, so collapsing carries it into the icon column.
            .child(
                end(expansion).child(
                    icon_button("toggle-sidebar", Glyph::PanelLeft, label, cx)
                        .aria_expanded(!self.collapsed)
                        .tooltip_with_action(label, &ToggleSidebar, None)
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(ToggleSidebar), cx);
                        }),
                ),
            )
    }

    fn render_list(
        &self,
        expansion: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title_opacity = layout::title_opacity(expansion);
        let library = self.library.read(cx);
        let shelf = library.playlists();
        let signed_in = library.is_connected();
        let loading = library.is_loading(shelf);
        let failed = signed_in && matches!(shelf, Shelf::Failed);
        let row_height = layout::row_height(&self.page, shelf.collections());
        let (rows_above, headings_above) = layout::above_row(&self.page, shelf.collections());
        let playlists = shelf.collections().to_vec();
        let playlists = playlists.into_iter().map(Page::Collection);
        let motion = &cx.theme().motion;
        let glide = Transition::new(motion.duration_normal).easing(motion.easing_move.clone());
        let rows_above = transition("sidebar-highlight", rows_above, glide.clone(), window, cx);
        let row_height = transition(
            "sidebar-highlight-height",
            row_height,
            glide.clone(),
            window,
            cx,
        );
        let headings_above = transition(
            "sidebar-highlight-headings",
            headings_above,
            glide,
            window,
            cx,
        );
        // Apart from the glide between rows, so the highlight keeps up while the headings close.
        let highlight_top = rows_above + layout::heading_height(expansion) * headings_above;
        let side = layout::side(row_height, expansion);
        v_flex()
            .id("sidebar-list")
            .size_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .relative()
                    .mx(layout::GUTTER)
                    .pb_2()
                    .child(
                        div()
                            .absolute()
                            .top(highlight_top)
                            .left(side)
                            .right(side)
                            .h(row_height)
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().sidebar_accent),
                    )
                    .children(self.render_rows(Page::MAIN, expansion, cx))
                    .child(heading(t!("More"), expansion, cx))
                    .children(self.render_rows(Page::MORE, expansion, cx))
                    .when(signed_in || loading, |this| {
                        this.child(
                            heading(t!("Playlists"), expansion, cx)
                                .when(signed_in && title_opacity > 0., |this| {
                                    this.child(new_playlist_button(title_opacity, cx))
                                }),
                        )
                    })
                    .child(if loading {
                        pulse("playlists-loading", playlists_skeleton(title_opacity, cx))
                            .into_any_element()
                    } else {
                        let rows = self.render_rows(playlists, expansion, cx);
                        fade_in("playlists", v_flex().children(rows)).into_any_element()
                    })
                    .when(failed, |this| {
                        this.child(self.render_try_again(title_opacity, cx))
                    }),
            )
    }

    fn render_rows(
        &self,
        pages: impl IntoIterator<Item = Page>,
        expansion: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        pages
            .into_iter()
            .map(|page| {
                let selected = self.page == page;
                let target = page.clone();
                let menu = match &page {
                    Page::Collection(collection) => Some(CollectionMenu {
                        library: self.library.clone(),
                        playback: self.playback.clone(),
                        collection: collection.clone(),
                    }),
                    _ => None,
                };
                let row = Row::new(
                    page,
                    cx.listener(move |this, _, window, cx| {
                        this.select(target.clone(), window, cx);
                    }),
                )
                .selected(selected)
                .expansion(expansion);
                let Some(menu) = menu else {
                    return row.into_any_element();
                };
                let row = div()
                    .id(SharedString::from(&menu.collection.uri))
                    .flex_none()
                    .child(row);
                menu.on(row).into_any_element()
            })
            .collect()
    }

    /// Stands where the playlists would be.
    fn render_try_again(&self, title_opacity: f32, cx: &mut Context<Self>) -> Div {
        v_flex()
            .items_start()
            .gap_2()
            .whitespace_nowrap()
            .text_color(cx.theme().muted_foreground)
            .opacity(title_opacity)
            .child(t!("Couldn't load playlists"))
            .child(
                Button::new("reload-playlists")
                    .small()
                    .label(t!("Try again"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.library.update(cx, Library::load);
                    })),
            )
    }
}

/// A section heading. Once collapsed, only a small gap remains of it.
fn heading(label: &'static str, expansion: f32, cx: &Context<Sidebar>) -> Div {
    div()
        .relative()
        .flex_none()
        .h(layout::heading_height(expansion))
        .child(
            div()
                .absolute()
                .bottom_1p5()
                .left_0()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .text_color(cx.theme().muted_foreground)
                .opacity(layout::title_opacity(expansion))
                .child(label),
        )
}

/// Ends where the button for collapsing does, level with the heading.
fn new_playlist_button(opacity: f32, cx: &App) -> Div {
    div()
        .absolute()
        .bottom_0()
        .right_0()
        .opacity(opacity)
        .child(
            icon_button("new-playlist", Glyph::Plus, t!("New playlist"), cx)
                .tooltip_with_action(t!("New playlist"), &NewPlaylist, None)
                .on_click(|_, window, cx| window.dispatch_action(Box::new(NewPlaylist), cx)),
        )
}

/// Where the playlists will be.
fn playlists_skeleton(title_opacity: f32, cx: &App) -> Div {
    const WIDTHS: [f32; 7] = [84., 116., 68., 100., 132., 76., 108.];
    v_flex().children(WIDTHS.map(|width| {
        h_flex()
            .h(layout::PLAYLIST_HEIGHT)
            .mb(layout::ROW_GAP)
            .child(
                cell().child(
                    bone(cx)
                        .size(layout::COVER_SIZE)
                        .rounded(layout::COVER_RADIUS),
                ),
            )
            .child(title_column(title_opacity).child(text_bone(px(width), cx)))
    }))
}

/// Fades rows out as they scroll under the account, so no line is needed between them.
fn bottom_fade(surface: Hsla) -> Div {
    div()
        .absolute()
        .bottom_0()
        .w_full()
        .h_4()
        .bg(linear_gradient(
            180.,
            linear_color_stop(surface.opacity(0.), 0.),
            linear_color_stop(surface, 1.),
        ))
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let expansion = self.expansion;
        let title_opacity = layout::title_opacity(expansion);

        let account = account_row(&self.account, expansion, title_opacity, cx);
        v_flex()
            .size_full()
            .overflow_hidden()
            .bg(cx.theme().sidebar)
            .text_sm()
            .child(self.render_header(expansion, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_list(expansion, window, cx))
                    .child(bottom_fade(cx.theme().sidebar)),
            )
            .child(account)
    }
}
