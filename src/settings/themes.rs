//! Choosing a theme by a glimpse of its colors.

use std::f32::consts::TAU;

use gpui_kit::{
    App, Bounds, ClickEvent, Div, ElementId, Hsla, PathBuilder, Pixels, SharedString, Window,
    base::Button as Pressable,
    canvas,
    component::{ActiveTheme, Icon, h_flex, v_flex},
    div, point,
    prelude::*,
    px, transparent_black,
};

use super::{Settings, change};
use crate::{
    theme::{self, Palette},
    ui::Glyph,
};

const PREVIEW_HEIGHT: Pixels = px(68.);

/// Every theme, and a way to start another.
pub fn themes(settings: &Settings, cx: &App) -> impl IntoElement {
    grid(settings.all_themes(), settings, cx)
        .child(new_theme_card(cx).on_click(|_, _, cx| change(cx, Settings::copy_theme)))
}

/// Only the app's own, which are two rows, for where there is no room for more or to edit them.
pub fn app_themes(settings: &Settings, cx: &App) -> impl IntoElement {
    let themes = theme::built_in().into_iter();
    let themes = themes.map(|(name, palette)| (name.into(), palette));
    grid(themes.collect(), settings, cx)
}

fn grid(themes: Vec<(SharedString, Palette)>, settings: &Settings, cx: &App) -> Div {
    let cards = themes.into_iter().map(|(name, palette)| {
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

/// Starts a theme of the person's own. It also keeps the place for the first one, which would
/// otherwise push everything below down while they change its colors.
fn new_theme_card(cx: &App) -> Pressable {
    let theme = cx.theme();
    let preview = h_flex()
        .w_full()
        .h(PREVIEW_HEIGHT)
        .justify_center()
        .relative()
        .child(dashed_outline(theme.radius, theme.foreground.opacity(0.3)))
        .child(Icon::new(Glyph::Plus).size(px(18.)));
    // No theme can have this name, as names are trimmed.
    card(" new".into(), t!("New theme").into(), preview, false, cx)
}

/// Calmer than a dashed border, whose dashes are as short as the border is thin.
fn dashed_outline(radius: Pixels, color: Hsla) -> impl IntoElement {
    /// About how long a dash and the gap after it are.
    const DASH: f32 = 14.;
    let paint = move |bounds: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
        // The middle of the line, which is one pixel thick.
        let bounds = bounds.inset(px(0.5));
        let radius = radius - px(0.5);
        let sides = f32::from(bounds.size.width + bounds.size.height) * 2.;
        let length = sides - f32::from(radius) * (8. - TAU);
        // They come out even where the end meets the start.
        let dash = px(length / (length / DASH).round() / 2.);

        let (left, right) = (bounds.left(), bounds.right());
        let (top, bottom) = (bounds.top(), bounds.bottom());
        let mut path = PathBuilder::stroke(px(1.)).dash_array(&[dash, dash]);
        path.move_to(point(left + radius, top));
        for (side, corner) in [
            (point(right - radius, top), point(right, top + radius)),
            (point(right, bottom - radius), point(right - radius, bottom)),
            (point(left + radius, bottom), point(left, bottom - radius)),
            (point(left, top + radius), point(left + radius, top)),
        ] {
            path.line_to(side);
            path.arc_to(point(radius, radius), px(0.), false, true, corner);
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| {}, paint).absolute().inset_0()
}

/// A theme's name below a glimpse of its colors.
fn theme_card(name: SharedString, palette: &Palette, chosen: bool, cx: &App) -> Pressable {
    const MARKS: usize = 9;
    let theme = cx.theme();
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
    card(name.clone().into(), name, preview, chosen, cx)
}

fn card(
    id: ElementId,
    name: SharedString,
    preview: impl IntoElement,
    chosen: bool,
    cx: &App,
) -> Pressable {
    let theme = cx.theme();
    let (outline, quiet, ring) = (theme.foreground, theme.muted_foreground, theme.ring);
    Pressable::new(id)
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
