//! Asks which playlist to add songs to, where there is no menu to choose from.

use gpui_kit::{
    App, Entity, Pixels, SharedString, Window,
    base::Button as Pressable,
    component::{ActiveTheme, Icon, WindowExt, dialog::DialogEntrance, v_flex},
    div,
    prelude::*,
    px,
};

use super::{
    Library,
    menus::{Batch, add_to_playlist},
    playlist_dialog::{self, Subject},
};
use crate::ui::Glyph;

const WIDTH: Pixels = px(340.);
const MOST_HEIGHT: Pixels = px(320.);

pub fn open(batch: Batch, library: Entity<Library>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    window.open_dialog(cx, move |dialog, _, cx| {
        let new = {
            let (batch, library) = (batch.clone(), library.clone());
            choice("new", t!("New playlist…").into(), Glyph::Plus, cx).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    playlist_dialog::open(Subject::New(batch.clone()), library.clone(), window, cx);
                },
            )
        };
        let playlists: Vec<_> = library.read(cx).open_playlists().cloned().collect();
        let playlists = playlists.into_iter().map(|playlist| {
            let (batch, library) = (batch.clone(), library.clone());
            let name = SharedString::from(&playlist.name);
            let id = SharedString::from(&playlist.uri);
            choice(id, name, Glyph::ListMusic, cx).on_click(move |_, window, cx| {
                window.close_dialog(cx);
                add_to_playlist(&batch, &playlist, &library, cx);
            })
        });
        dialog
            .title(t!("Add to playlist"))
            .w(WIDTH)
            .centered()
            .p_5()
            .border_0()
            .bg(cx.theme().list_hover)
            .entrance(DialogEntrance::FadeSlide)
            .child(
                v_flex()
                    .id("playlists")
                    // The icons line up with the title.
                    .mx(-px(10.))
                    .max_h(MOST_HEIGHT)
                    .overflow_y_scroll()
                    .child(new)
                    .children(playlists),
            )
    });
}

fn choice(id: impl Into<SharedString>, name: SharedString, glyph: Glyph, cx: &App) -> Pressable {
    let theme = cx.theme();
    let raised = theme.secondary;
    Pressable::new(id.into())
        .accessibility_label(name.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_start()
        .gap_3()
        .w_full()
        .h(px(36.))
        .px(px(10.))
        .rounded(theme.radius)
        .text_sm()
        .line_height(px(20.))
        .hover(move |style| style.bg(raised))
        .focus_visible(move |style| style.bg(raised))
        .child(
            Icon::new(glyph)
                .flex_none()
                .size(px(16.))
                .text_color(theme.muted_foreground),
        )
        .child(div().min_w_0().truncate().child(name))
}
