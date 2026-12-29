//! The part of the popup about the app itself, and who makes it.

use gpui_kit::{
    App, FontWeight, Hsla,
    base::Button as Pressable,
    black,
    component::{
        ActiveTheme, Icon,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::*,
    px, rgb, white,
};

use crate::ui::Glyph;

const MAKER: &str = "@krixiup";
const MAKER_PAGE: &str = "https://github.com/krixiup";
/// Readable on dark and light themes alike.
const LINK: u32 = 0x427df0;

/// A page where people can support the app, in the colors of that service.
struct Support {
    label: &'static str,
    glyph: Glyph,
    page: &'static str,
    color: u32,
    text: u32,
}

const SUPPORT: [Support; 2] = [
    Support {
        label: "Buy me a coffee",
        glyph: Glyph::Coffee,
        page: "https://buymeacoffee.com/krixiup",
        color: 0xffdd00,
        text: 0x000000,
    },
    Support {
        label: "PayPal",
        glyph: Glyph::PayPal,
        page: "https://paypal.me/krixiup",
        color: 0x0070ba,
        text: 0xffffff,
    },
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
                        .text_color(theme.danger),
                )
                .child("by")
                .child(maker(cx)),
        )
        .child(
            h_flex()
                .pt_4()
                .gap_2()
                .children(SUPPORT.map(|support| support_button(support, cx))),
        )
}

fn support_button(support: Support, cx: &App) -> Button {
    let color = Hsla::from(rgb(support.color));
    let text = Hsla::from(rgb(support.text));
    let brand = ButtonCustomVariant::new(cx)
        .color(color)
        .foreground(text)
        .hover(color.blend(white().opacity(0.15)))
        .hover_foreground(text)
        .active(color.blend(black().opacity(0.1)));
    Button::new(support.label)
        .custom(brand)
        // The variant alone only tints the button.
        .bg(color)
        .icon(Icon::new(support.glyph).size(px(16.)))
        .label(support.label)
        .on_click(move |_, _, cx| cx.open_url(support.page))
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
