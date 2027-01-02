use gpui_kit::{
    App, Div, Interactivity, Pixels, SharedString, StyleRefinement, Window,
    base::{Button as Pressable, Selectable},
    component::{ActiveTheme, Icon, menu::DropdownMenu},
    div,
    prelude::*,
    px,
};

use super::{menus::SongMenu, song_row::SONG_ROW};
use crate::{
    spotify::Song,
    ui::{Glyph, timestamp},
};

/// The length of a song at the end of its row.
pub fn song_length(song: &Song, menu: SongMenu, cx: &App) -> impl IntoElement + use<> {
    // Enough for ten minutes and more. The rare longer ones take what they need.
    row_end(timestamp(song.duration).into(), px(36.), menu, cx)
}

/// A few words at the end of a song's row. Under the pointer, the button for the song's menu takes
/// their place.
pub fn row_end(
    text: SharedString,
    min_width: Pixels,
    menu: SongMenu,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let bright = theme.foreground;
    let button = Pressable::new("more")
        .accessibility_label(t!("More"))
        // Clicking must not take focus, or Space would press this instead of playing.
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .relative()
        .flex_none()
        .h(px(32.))
        .min_w(min_width)
        .mr_2()
        .justify_end()
        .rounded(theme.radius)
        .text_color(theme.muted_foreground)
        .hover(move |style| style.text_color(bright));
    MoreButton {
        button,
        text,
        open: false,
    }
    .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |view, window, cx| {
        menu.fill(view, window, cx)
    })
}

#[derive(IntoElement)]
pub struct MoreButton {
    button: Pressable,
    text: SharedString,
    /// Its menu is.
    open: bool,
}

impl DropdownMenu for MoreButton {}

impl Selectable for MoreButton {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl Styled for MoreButton {
    fn style(&mut self) -> &mut StyleRefinement {
        self.button.style()
    }
}

impl InteractiveElement for MoreButton {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.button.interactivity()
    }
}

impl RenderOnce for MoreButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let open = self.open;
        // One is there when the other is not.
        let shown = |part: Div, resting: f32| {
            let hovered = 1. - resting;
            part.opacity(if open { hovered } else { resting })
                .group_hover(SONG_ROW, move |style| style.opacity(hovered))
        };
        let dots = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_end()
            .child(Icon::new(Glyph::Ellipsis).size(px(16.)));
        self.button
            .child(shown(div().child(self.text), 1.))
            .child(shown(dots, 0.))
    }
}
