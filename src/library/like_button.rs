use gpui_kit::{
    App, Div, Entity, SharedString, Transformation,
    base::Button as Pressable,
    component::{ActiveTheme, Icon, h_flex, tooltip::Tooltip},
    div,
    prelude::*,
    px, size,
};

use super::{Library, like_effect::LikeEffect, song_row::SONG_ROW};
use crate::{theme, ui::Glyph};

/// A heart, red if the person likes the song. It moves if they just changed that.
pub fn heart(liked: bool, effect: Option<LikeEffect>) -> Icon {
    let icon = Icon::new(if liked {
        Glyph::HeartFilled
    } else {
        Glyph::Heart
    });
    let icon = icon.size(px(16.)).when_some(effect, |this, effect| {
        let scale = effect.heart_scale();
        this.transform(Transformation::scale(size(scale, scale)))
    });
    if liked {
        icon.text_color(theme::liked())
    } else {
        icon
    }
}

/// Surrounds a button that has a [`heart`] in it with what flies off it.
pub fn with_effect(button: impl IntoElement, effect: Option<LikeEffect>) -> Div {
    div()
        .relative()
        .flex_none()
        .child(button)
        .children(effect.map(|effect| effect.render()))
}

/// What pressing the heart does.
pub fn like_label(liked: bool) -> SharedString {
    if liked {
        t!("Remove from your liked songs").into()
    } else {
        t!("Add to your liked songs").into()
    }
}

/// What pressing the heart of an artist does.
pub fn follow_label(followed: bool) -> &'static str {
    if followed {
        t!("Unfollow")
    } else {
        t!("Follow")
    }
}

/// Likes the song in a row or takes that back. It only shows under the pointer, unless the person
/// likes the song already.
pub fn song_like(library: &Entity<Library>, uri: &str, cx: &App) -> impl IntoElement + use<> {
    let state = library.read(cx);
    let effect = state.like_effect(uri);
    let refused = state.was_refused(uri);
    let theme = cx.theme();
    let (muted, bright) = (theme.muted_foreground, theme.foreground);
    let button = state.is_liked(uri).map(|liked| {
        let (library, uri) = (library.clone(), uri.to_owned());
        let label = like_label(liked);
        Pressable::new("like")
            .accessibility_label(label.clone())
            .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
            // Clicking must not take focus, or Space would press the heart instead of playing.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_click(move |_, _, cx| {
                // The row would play the song.
                cx.stop_propagation();
                library.update(cx, |library, cx| library.set_liked(&uri, !liked, cx));
            })
            .size_full()
            .rounded(theme.radius)
            .text_color(muted)
            .hover(move |style| style.text_color(bright))
            .when(!liked, |this| {
                this.opacity(0.)
                    .group_hover(SONG_ROW, |style| style.opacity(1.))
            })
            .focus_visible(move |style| style.opacity(1.).text_color(bright))
            .child(heart(liked, effect))
    });
    h_flex()
        .flex_none()
        .gap_1()
        .when(refused, |this| {
            let text = div().text_xs().text_color(muted);
            this.child(text.child(t!("Couldn't save")))
        })
        // Keeps its place while it is not known, so that nothing moves.
        .child(
            with_effect(div().size_full().children(button), effect)
                .size(px(32.))
                // The heart itself is much smaller than what can be clicked.
                .mr(-px(8.)),
        )
}
