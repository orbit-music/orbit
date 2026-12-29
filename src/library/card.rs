use gpui_kit::{
    App, Div, ElementId, FontWeight, Pixels, SharedString,
    base::Button as Pressable,
    component::{ActiveTheme, v_flex},
    div,
    prelude::*,
    px,
};

use super::artwork;
use crate::{
    spotify::{Collection, Kind},
    ui::{bone, text_bone},
};

/// Cards are at least this wide, and grow to fill the row.
const MIN_CARD: Pixels = px(164.);
/// Space around a cover, which only shows under the pointer.
pub const CARD_PADDING: Pixels = px(8.);
/// Room for the name and detail under a cover.
const CARD_TEXT: Pixels = px(56.);

/// How many cards fit next to each other.
pub fn columns(width: Pixels) -> usize {
    ((width / MIN_CARD) as usize).max(1)
}

/// How tall a card of this width is.
pub fn card_height(width: Pixels) -> Pixels {
    width + CARD_TEXT
}

/// A collection as its cover, with the name below.
pub fn card(collection: &Collection, width: Pixels, cx: &App) -> Pressable {
    let theme = cx.theme();
    let (hover, ring) = (theme.list_hover, theme.ring);
    let size = width - CARD_PADDING * 2.;
    let radius = match collection.kind {
        Kind::Artist => size / 2.,
        _ => theme.radius,
    };
    let art = artwork(collection, &collection.cover, size, radius, cx);
    Pressable::new(ElementId::from(SharedString::from(&collection.uri)))
        .accessibility_label(SharedString::from(&collection.name))
        // Clicking must not take focus, or Space would press the card instead of playing.
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .flex()
        .flex_col()
        .flex_none()
        .items_start()
        .justify_start()
        .w(width)
        .h(card_height(width))
        .p(CARD_PADDING)
        .rounded(theme.radius_lg)
        .hover(move |style| style.bg(hover))
        .focus_visible(move |style| style.bg(hover).text_color(ring))
        .child(art)
        .child(
            v_flex()
                .w_full()
                .pt_2()
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .line_height(px(20.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(SharedString::from(&collection.name)),
                )
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .line_height(px(16.))
                        .text_color(theme.muted_foreground)
                        .child(SharedString::from(&collection.detail)),
                ),
        )
}

/// Where a card will be. Artists are round.
pub fn card_skeleton(width: Pixels, round: bool, cx: &App) -> Div {
    let size = width - CARD_PADDING * 2.;
    let radius = if round { size / 2. } else { cx.theme().radius };
    v_flex()
        .flex_none()
        .w(width)
        .h(card_height(width))
        .p(CARD_PADDING)
        .child(bone(cx).size(size).rounded(radius))
        .child(
            v_flex()
                .pt(px(14.))
                .gap(px(10.))
                .child(text_bone(size * 0.7, cx))
                .child(text_bone(size * 0.4, cx)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_never_get_narrower_than_the_minimum() {
        assert_eq!(columns(px(0.)), 1);
        assert_eq!(columns(px(500.)), 3);
        assert_eq!(columns(MIN_CARD * 5.), 5);
    }
}
