use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FontWeight, Hsla, Window,
    base::{Transition, transition},
    component::{ActiveTheme, Sizable, button::Button, h_flex, scroll::ScrollableElement, v_flex},
    div, linear_color_stop, linear_gradient,
    prelude::*,
    px,
};

use super::{
    Page, ToggleSidebar,
    account_row::account_row,
    layout,
    row::{Row, cell, icon, title_column},
};
use crate::{
    account::Account,
    library::{Library, Shelf},
    settings::{self, Section},
    ui::{Glyph, bone, fade_in, icon_button, pulse, text_bone},
};

pub struct Sidebar {
    account: Entity<Account>,
    library: Entity<Library>,
    page: Page,
    collapsed: bool,
}

impl Sidebar {
    pub fn new(
        page: Page,
        collapsed: bool,
        account: Entity<Account>,
        library: Entity<Library>,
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
            page,
            collapsed,
        }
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
            settings::open(Section::Appearance, self.account.clone(), window, cx);
            return;
        }
        self.go_to(page, cx);
    }

    fn render_header(&self, title_opacity: f32, cx: &Context<Self>) -> impl IntoElement {
        let label = if self.collapsed {
            "Expand sidebar"
        } else {
            "Collapse sidebar"
        };
        h_flex()
            .relative()
            .flex_none()
            .h(layout::CELL)
            .mx(layout::GUTTER)
            .mb_2()
            .child(
                cell().opacity(title_opacity).child(
                    icon(Glyph::Logo)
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
                cell().absolute().top_0().right_0().child(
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
        title_opacity: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let library = self.library.read(cx);
        let shelf = library.playlists();
        let signed_in = library.is_connected();
        let loading = library.is_loading(shelf);
        let failed = signed_in && matches!(shelf, Shelf::Failed);
        let row_top = layout::row_top(&self.page, shelf.collections());
        let playlists = shelf.collections().to_vec();
        let playlists = playlists.into_iter().map(Page::Collection);
        let highlight_top = transition(
            "sidebar-highlight",
            row_top,
            Transition::new(cx.theme().motion.duration_normal)
                .easing(cx.theme().motion.easing_move.clone()),
            window,
            cx,
        );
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
                            .w_full()
                            .h(layout::CELL)
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().sidebar_accent),
                    )
                    .children(self.render_rows(Page::MAIN, title_opacity, cx))
                    .when(Page::SHOW_MORE, |this| {
                        this.child(heading("More", title_opacity, cx))
                            .children(self.render_rows(Page::MORE, title_opacity, cx))
                    })
                    .when(signed_in || loading, |this| {
                        this.child(heading("Playlists", title_opacity, cx))
                    })
                    .child(if loading {
                        pulse("playlists-loading", playlists_skeleton(title_opacity, cx))
                            .into_any_element()
                    } else {
                        let rows = self.render_rows(playlists, title_opacity, cx);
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
        title_opacity: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        pages
            .into_iter()
            .map(|page| {
                let selected = self.page == page;
                let target = page.clone();
                Row::new(
                    page,
                    cx.listener(move |this, _, window, cx| {
                        this.select(target.clone(), window, cx);
                    }),
                )
                .selected(selected)
                .title_opacity(title_opacity)
                .into_any_element()
            })
            .collect()
    }

    /// Stands where the playlists would be.
    fn render_try_again(&self, title_opacity: f32, cx: &mut Context<Self>) -> Div {
        v_flex()
            .items_start()
            .gap_2()
            .pl(layout::ICON_INSET)
            .whitespace_nowrap()
            .text_color(cx.theme().muted_foreground)
            .opacity(title_opacity)
            .child("Couldn't load playlists")
            .child(
                Button::new("reload-playlists")
                    .small()
                    .label("Try again")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.library.update(cx, Library::load);
                    })),
            )
    }
}

/// A section heading. Its height remains when collapsed, as the gap between groups of icons.
fn heading(label: &'static str, title_opacity: f32, cx: &Context<Sidebar>) -> Div {
    div()
        .relative()
        .flex_none()
        .h(layout::HEADING_HEIGHT)
        .child(
            div()
                .absolute()
                .bottom_1p5()
                .left(layout::ICON_INSET)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .text_color(cx.theme().muted_foreground)
                .opacity(title_opacity)
                .child(label),
        )
}

/// Where the playlists will be.
fn playlists_skeleton(title_opacity: f32, cx: &App) -> Div {
    const WIDTHS: [f32; 7] = [84., 116., 68., 100., 132., 76., 108.];
    v_flex().children(WIDTHS.map(|width| {
        h_flex()
            .h(layout::CELL)
            .mb(layout::ROW_GAP)
            .child(
                cell().child(
                    bone(cx)
                        .size(layout::COVER_SIZE)
                        .rounded(layout::COVER_SIZE * 0.2),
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
        let motion = &cx.theme().motion;
        let policy = Transition::new(motion.duration_slow).easing(motion.easing_move.clone());
        let target = if self.collapsed { 0. } else { 1. };
        let expansion = transition("sidebar-expansion", target, policy, window, cx);
        let title_opacity = layout::title_opacity(expansion);

        let account = account_row(&self.account, expansion, title_opacity, cx);
        v_flex()
            .flex_none()
            .h_full()
            .w(layout::width(expansion))
            .overflow_hidden()
            .bg(cx.theme().sidebar)
            .text_sm()
            .child(self.render_header(title_opacity, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_list(title_opacity, window, cx))
                    .child(bottom_fade(cx.theme().sidebar)),
            )
            .child(account)
    }
}
