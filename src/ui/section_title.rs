use gpui_kit::{
    App, FontWeight,
    base::Button as Pressable,
    component::{ActiveTheme, Icon},
    div,
    prelude::*,
    px,
};

use super::Glyph;

/// A section's title, which leads to the rest of it.
pub fn section_title(title: &'static str, cx: &App) -> Pressable {
    let theme = cx.theme();
    let (muted, bright) = (theme.muted_foreground, theme.foreground);
    Pressable::new(title)
        .accessibility_label(format!("{title}, see all"))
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
        .child(
            div()
                .text_color(muted)
                .group_hover(title, move |style| style.text_color(bright))
                .child(Icon::new(Glyph::ChevronRight).size(px(16.))),
        )
}
