use std::f32::consts::FRAC_PI_2;

use gpui_kit::{
    App, Div, FontWeight, Transformation,
    base::Button as Pressable,
    component::{ActiveTheme, Icon},
    div,
    prelude::*,
    px, radians,
};

use super::Glyph;

/// A section's title, which leads to the rest of it.
pub fn section_title(title: &'static str, cx: &App) -> Pressable {
    plain_title(title)
        .accessibility_label(t!("{title}, see all", title))
        .child(chevron(title, false, cx))
}

/// The title of a part of a page that shows the rest of it right there. `unfolded` is whether it
/// does, or nothing if there is no more to see.
pub fn folding_title(title: &'static str, unfolded: Option<bool>, cx: &App) -> Pressable {
    let label = match unfolded {
        None => title.to_owned(),
        Some(false) => t!("{title}, show all", title),
        Some(true) => t!("{title}, show less", title),
    };
    plain_title(title)
        .accessibility_label(label)
        .tab_stop(unfolded.is_some())
        .when_some(unfolded, |this, unfolded| {
            this.child(chevron(title, unfolded, cx))
        })
}

fn plain_title(title: &'static str) -> Pressable {
    Pressable::new(title)
        // Clicking must not take focus, or Space would press this instead of playing.
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .group(title)
        .flex()
        .self_start()
        .items_center()
        .gap_1()
        .px_2()
        .pb_1()
        .line_height(px(24.))
        .font_weight(FontWeight::SEMIBOLD)
        .focus_visible(|style| style.underline())
        .child(title)
}

fn chevron(title: &'static str, down: bool, cx: &App) -> Div {
    let theme = cx.theme();
    let (muted, bright) = (theme.muted_foreground, theme.foreground);
    let turn = if down { FRAC_PI_2 } else { 0. };
    div()
        .text_color(muted)
        .group_hover(title, move |style| style.text_color(bright))
        .child(
            Icon::new(Glyph::ChevronRight)
                .size(px(16.))
                .transform(Transformation::rotate(radians(turn))),
        )
}
