use gpui_kit::{
    App, SharedString,
    component::{
        ActiveTheme, Icon, Selectable, Sizable,
        button::{Button, ButtonCustomVariant, ButtonVariants},
    },
    px,
};

use super::Glyph;

/// A quiet, icon-only button that brightens under the pointer. Its label is the tooltip and what
/// screen readers announce.
pub fn icon_button(
    id: &'static str,
    glyph: Glyph,
    label: impl Into<SharedString>,
    cx: &App,
) -> Button {
    let label = label.into();
    let theme = cx.theme();
    let quiet = ButtonCustomVariant::new(cx)
        .foreground(theme.muted_foreground)
        .hover_foreground(theme.foreground)
        .hover(theme.secondary)
        .active(theme.secondary_active);
    Button::new(id)
        .custom(quiet)
        .icon(Icon::new(glyph).with_size(px(16.)))
        .accessibility_label(label.clone())
        .tooltip(label)
}

/// An [`icon_button`] that stays lit while `on`.
pub fn icon_toggle(
    id: &'static str,
    glyph: Glyph,
    label: impl Into<SharedString>,
    on: bool,
    cx: &App,
) -> Button {
    let button = icon_button(id, glyph, label, cx).selected(on).toggled(on);
    if on { button.ghost() } else { button }
}
