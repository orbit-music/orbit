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
    language::translate,
    theme,
    ui::{Brand, Glyph},
};

const MAKER: &str = "@krixiup";
const MAKER_PAGE: &str = "https://github.com/krixiup";
/// Readable on dark and light themes alike.
const LINK: u32 = 0x427df0;

/// The size of the logo, and how much of that is empty above and below it.
const LOGO: f32 = 64.;
const LOGO_EMPTY: f32 = 13.;

/// Where people can support the app.
const SUPPORT: Brand = Brand {
    label: text!("Support on Ko-fi"),
    glyph: Glyph::KoFi,
    color: 0x72a4f2,
    text: 0x202020,
};
const SUPPORT_PAGE: &str = "https://ko-fi.com/krixiup";

pub fn about(cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    v_flex()
        .items_center()
        // In the middle of the popup.
        .pt(px(111.))
        .text_sm()
        .child(
            Icon::new(Glyph::Logo)
                .size(px(LOGO))
                .my(px(-LOGO_EMPTY))
                .text_color(theme.foreground),
        )
        .child(
            div()
                .pt_3()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::NAME),
        )
        .child(div().text_color(theme.muted_foreground).child(t!(
            "Version {version} beta",
            version = env!("CARGO_PKG_VERSION")
        )))
        .child(
            h_flex()
                .pt_2()
                .gap(px(5.))
                .child(t!("Made with"))
                .child(
                    Icon::new(Glyph::HeartFilled)
                        .size(px(14.))
                        .text_color(theme::liked()),
                )
                .child(t!("by"))
                .child(maker(cx)),
        )
        .child(
            div().pt_4().child(
                Brand {
                    label: translate(SUPPORT.label),
                    ..SUPPORT
                }
                .picture_button(cx)
                .on_click(|_, _, cx| cx.open_url(SUPPORT_PAGE)),
            ),
        )
}

/// The maker's name, underlined because it is a link.
fn maker(cx: &App) -> impl IntoElement {
    let ring = cx.theme().ring;
    Pressable::new("maker")
        .accessibility_label(t!("{name} on GitHub", name = MAKER))
        .cursor_pointer()
        .underline()
        .text_decoration_wavy()
        .text_decoration_color(rgb(LINK))
        .hover(|style| style.text_color(rgb(LINK)))
        .focus_visible(move |style| style.text_color(ring))
        .on_click(|_, _, cx| cx.open_url(MAKER_PAGE))
        .child(MAKER)
}
