use gpui_kit::{
    App, Hsla, black,
    component::{
        Icon,
        button::{Button, ButtonCustomVariant, ButtonVariants},
    },
    prelude::*,
    px, rgb, white,
};

use super::Glyph;

/// Another service, with its own colors.
#[derive(Clone, Copy)]
pub struct Brand {
    pub label: &'static str,
    pub glyph: Glyph,
    pub color: u32,
    /// Goes on top of the color.
    pub text: u32,
}

impl Brand {
    pub fn button(self, cx: &App) -> Button {
        let color = Hsla::from(rgb(self.color));
        let text = Hsla::from(rgb(self.text));
        let variant = ButtonCustomVariant::new(cx)
            .color(color)
            .foreground(text)
            .hover(color.blend(white().opacity(0.15)))
            .hover_foreground(text)
            .active(color.blend(black().opacity(0.1)));
        Button::new(self.label)
            .custom(variant)
            // The variant alone only tints the button.
            .bg(color)
            .icon(Icon::new(self.glyph).size(px(16.)))
            .label(self.label)
    }
}
