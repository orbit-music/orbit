//! The part of the popup about the app itself, and who makes it.

use gpui_kit::{
    App, FontWeight,
    base::Button as Pressable,
    component::{ActiveTheme, Icon, h_flex, v_flex},
    div,
    prelude::*,
    px, rgb,
};

use crate::{
    theme,
    ui::{Brand, Glyph},
};

const MAKER: &str = "@krixiup";
const MAKER_PAGE: &str = "https://github.com/krixiup";
/// Readable on dark and light themes alike.
const LINK: u32 = 0x427df0;

/// Pages where people can support the app.
const SUPPORT: [(Brand, &str); 2] = [
    (
        Brand {
            label: "Buy me a coffee",
            glyph: Glyph::Coffee,
            color: 0xffdd00,
            text: 0x000000,
        },
        "https://buymeacoffee.com/krixiup",
    ),
    (
        Brand {
            label: "PayPal",
            glyph: Glyph::PayPal,
            color: 0x0070ba,
            text: 0xffffff,
        },
        "https://paypal.me/krixiup",
    ),
];

pub fn about(cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    v_flex()
        .items_center()
        .pt(px(40.))
        .text_sm()
        .child(
            Icon::new(Glyph::Logo)
                .size(px(64.))
                .text_color(theme.foreground),
        )
        .child(
            div()
                .pt_4()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::NAME),
        )
        .child(
            div()
                .text_color(theme.muted_foreground)
                .child(concat!("Version ", env!("CARGO_PKG_VERSION"))),
        )
        .child(
            h_flex()
                .pt_6()
                .gap(px(5.))
                .child("Made with")
                .child(
                    Icon::new(Glyph::HeartFilled)
                        .size(px(14.))
                        .text_color(theme::liked()),
                )
                .child("by")
                .child(maker(cx)),
        )
        .child(
            h_flex().pt_4().gap_2().children(
                SUPPORT.map(|(brand, page)| {
                    brand.button(cx).on_click(move |_, _, cx| cx.open_url(page))
                }),
            ),
        )
}

/// The maker's name, underlined because it is a link.
fn maker(cx: &App) -> impl IntoElement {
    let ring = cx.theme().ring;
    Pressable::new("maker")
        .accessibility_label(format!("{MAKER} on GitHub"))
        .cursor_pointer()
        .underline()
        .text_decoration_wavy()
        .text_decoration_color(rgb(LINK))
        .hover(|style| style.text_color(rgb(LINK)))
        .focus_visible(move |style| style.text_color(ring))
        .on_click(|_, _, cx| cx.open_url(MAKER_PAGE))
        .child(MAKER)
}
