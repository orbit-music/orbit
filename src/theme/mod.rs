//! The app's look: a [`Palette`] applied to GPUI Kit's theme, so its components and ours share it.
//!
//! The themes that come with the app are neutral or lightly tinted, with strong color only where
//! the music is. People can make their own.

mod built_in;
pub mod fonts;
mod palette;

use gpui_kit::{
    App, Global, Hsla,
    base::{ReduceMotionPreference, set_reduce_motion_preference},
    component::{ActiveTheme, Theme, ThemeMode},
    px,
};

pub use built_in::{DEFAULT, all as built_in};
pub use palette::{Appearance, Color, Gradient, Palette, Part, mix};

use crate::settings;

/// The red of everything that is liked, in every theme. Errors have their own.
const LIKED: Color = Color(0xe8304f);

/// What lies over the app while a popup is open.
pub fn dim(cx: &App) -> Hsla {
    let strength = if cx.theme().mode.is_dark() { 0.6 } else { 0.3 };
    gpui_kit::black().opacity(strength)
}

pub fn liked() -> Hsla {
    LIKED.into()
}

struct Active {
    palette: Palette,
    font: String,
}

impl Global for Active {}

/// Applies the chosen theme, font and amount of motion, now and whenever they change.
pub fn init(cx: &mut App) {
    fonts::init(cx);
    let settings = settings::get(cx);
    apply(settings.palette(), settings.font.clone(), cx);
    apply_motion(cx);
    settings::observe(cx, |cx| {
        let settings = settings::get(cx);
        let (palette, font) = (settings.palette(), settings.font.clone());
        let active = cx.global::<Active>();
        if palette != active.palette || font != active.font {
            apply(palette, font, cx);
        }
        apply_motion(cx);
    });
}

/// The colors on screen, for what GPUI Kit's theme has no place for.
pub fn active(cx: &App) -> &Palette {
    &cx.global::<Active>().palette
}

fn apply_motion(cx: &mut App) {
    let preference = if settings::get(cx).reduce_motion {
        ReduceMotionPreference::Reduce
    } else {
        ReduceMotionPreference::System
    };
    set_reduce_motion_preference(preference, cx);
}

fn apply(palette: Palette, font: String, cx: &mut App) {
    let dark = palette.appearance == Appearance::Dark;
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    // As far away from the background as it gets.
    let strongest = Color(if dark { 0xffffff } else { 0x000000 });
    let family = fonts::family(&font, cx);
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = family;
        theme.radius = px(8.);
        theme.radius_lg = px(12.);
        theme.shadow = false;

        let Palette {
            background,
            surface,
            raised,
            text,
            ..
        } = palette;
        let muted_text = palette.muted_text.into();
        let toward_text = |amount| background.mix(text, amount);

        let colors = &mut theme.colors;
        colors.background = background.into();
        colors.foreground = text.into();
        colors.border = raised.into();
        colors.ring = palette.accent.into();
        colors.muted = surface.into();
        colors.muted_foreground = muted_text;

        colors.primary = text.into();
        colors.primary_hover = strongest.into();
        colors.primary_active = text.mix(background, 0.13);
        colors.primary_foreground = background.into();
        colors.button_primary = colors.primary;
        colors.button_primary_hover = colors.primary_hover;
        colors.button_primary_active = colors.primary_active;
        colors.button_primary_foreground = colors.primary_foreground;

        colors.secondary = raised.into();
        colors.secondary_hover = raised.into();
        colors.secondary_active = raised.mix(text, 0.042);
        colors.secondary_foreground = text.into();
        colors.button_secondary = colors.secondary_active;
        colors.button_secondary_hover = raised.mix(text, 0.08);
        colors.button_secondary_active = raised.mix(text, 0.12);
        colors.button_secondary_foreground = text.into();
        // Has to stand out on menus, which are `raised`.
        colors.accent = raised.mix(text, 0.08);
        colors.accent_foreground = text.into();

        colors.sidebar = background.into();
        colors.sidebar_foreground = muted_text;
        colors.sidebar_border = raised.into();
        colors.sidebar_accent = raised.into();
        colors.sidebar_accent_foreground = text.into();
        colors.list_hover = surface.mix(raised, 0.5);

        // The app darkens itself, with [`dim`].
        colors.overlay = gpui_kit::transparent_black();
        colors.popover = raised.into();
        colors.popover_foreground = text.into();
        colors.status_bar = surface.into();
        colors.slider_bar = text.into();
        colors.slider_thumb = text.into();
        colors.switch = toward_text(0.3);
        colors.switch_thumb = background.into();
        colors.scrollbar_thumb = toward_text(0.162);
        colors.scrollbar_thumb_hover = toward_text(0.22);
    });
    cx.set_global(Active { palette, font });
}
