//! Choosing a theme by a glimpse of its colors.

use gpui_kit::{
    App, ClickEvent, ElementId, Hsla, Pixels, SharedString, Window,
    base::Button as Pressable,
    component::{ActiveTheme, h_flex, v_flex},
    div,
    prelude::*,
    px, transparent_black,
};

use super::{Settings, change};
use crate::theme::Palette;

const PREVIEW_HEIGHT: Pixels = px(68.);

pub fn themes(settings: &Settings, cx: &App) -> impl IntoElement {
    let cards = settings.all_themes().into_iter().map(|(name, palette)| {
        let chosen = settings.theme == *name;
        let choose = {
            let name = name.to_string();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                change(cx, |settings| settings.theme = name.clone());
            }
        };
        theme_card(name, &palette, chosen, cx).on_click(choose)
    });
    // The outline around the chosen one sticks out, so that the pictures line up with the text.
    div()
        .grid()
        .grid_cols(3)
        .gap_2()
        .mx(-px(4.))
        .children(cards)
}

/// A theme's name below a glimpse of its colors.
fn theme_card(name: SharedString, palette: &Palette, chosen: bool, cx: &App) -> Pressable {
    const MARKS: usize = 9;
    let theme = cx.theme();
    let (outline, quiet, ring) = (theme.foreground, theme.muted_foreground, theme.ring);
    let marks = (0..MARKS).map(|ix| {
        let heat = (ix + 1) as f32 / MARKS as f32;
        let size = px(3. + 7. * heat);
        div()
            .size(size)
            .rounded(size / 2. * (1. - heat))
            .bg(palette.art.at(heat))
    });
    let line = |width: f32| div().h(px(4.)).w(px(width)).rounded_full();
    let preview = v_flex()
        .w_full()
        .h(PREVIEW_HEIGHT)
        .justify_between()
        .p(px(10.))
        .rounded(theme.radius)
        // Sets it apart where the popup has nearly the same color.
        .border_1()
        .border_color(theme.secondary_active)
        .bg(Hsla::from(palette.background))
        .child(h_flex().h(px(12.)).gap(px(4.)).children(marks))
        .child(
            v_flex()
                .gap(px(5.))
                .child(line(52.).bg(Hsla::from(palette.text)))
                .child(line(34.).bg(Hsla::from(palette.muted_text))),
        );
    Pressable::new(ElementId::from(name.clone()))
        .accessibility_label(name.clone())
        .flex()
        .flex_col()
        .items_start()
        .min_w_0()
        .gap(px(6.))
        .text_sm()
        .line_height(px(20.))
        .text_color(if chosen { outline } else { quiet })
        .hover(move |style| style.text_color(outline))
        .focus_visible(move |style| style.text_color(ring))
        .child(
            div()
                .w_full()
                .p(px(2.))
                .rounded(theme.radius + px(4.))
                .border_2()
                .border_color(if chosen { outline } else { transparent_black() })
                .child(preview),
        )
        .child(div().w_full().px(px(4.)).truncate().child(name))
}
