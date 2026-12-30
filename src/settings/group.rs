//! What the settings are laid out with: groups of rows.

use gpui_kit::{
    AnyElement, App, Div, FontWeight, SharedString, Window,
    component::{ActiveTheme, h_flex, v_flex},
    div,
    prelude::*,
    px,
};

/// Settings that belong together, with lines between them and possibly a title above.
#[derive(IntoElement)]
pub struct Group {
    title: Option<&'static str>,
    rows: Vec<AnyElement>,
}

impl Group {
    pub fn new(title: &'static str) -> Self {
        Self {
            title: Some(title),
            rows: Vec::new(),
        }
    }

    pub fn untitled() -> Self {
        Self {
            title: None,
            rows: Vec::new(),
        }
    }
}

impl ParentElement for Group {
    fn extend(&mut self, rows: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(rows);
    }
}

impl RenderOnce for Group {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let title = self.title.map(|title| group_title(title, cx));
        let last = self.rows.len().saturating_sub(1);
        let rows = self.rows.into_iter().enumerate().map(|(ix, row)| {
            div()
                .when(ix > 0, |this| {
                    this.pt_3()
                        .border_t_1()
                        .border_color(theme.secondary_active)
                })
                .when(ix < last, |this| this.pb_3())
                .child(row)
        });
        v_flex()
            // In line with the pictures of the themes, whose outlines stick out.
            .px(px(4.))
            .gap(px(10.))
            .children(title)
            .child(v_flex().children(rows))
    }
}

/// Fainter than everything that can be clicked or read below it.
pub fn group_title(title: &'static str, cx: &App) -> Div {
    div()
        .text_xs()
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().muted_foreground.opacity(0.6))
        .child(title)
}

/// A setting: what it is on the left, and what changes it on the right.
pub fn row(
    title: &'static str,
    detail: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .gap_4()
        .justify_between()
        .child(
            v_flex()
                .min_w_0()
                .text_sm()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(detail.into()),
                ),
        )
        .child(div().flex_none().child(control))
}
