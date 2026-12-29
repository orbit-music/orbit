use gpui_kit::{
    App, BoxShadow, Pixels, SharedString, Window, black,
    component::{ActiveTheme, WindowExt, button::ButtonVariant, dialog::DialogEntrance},
    point,
    prelude::*,
    px,
};

const WIDTH: Pixels = px(380.);
/// Farther than any window reaches.
const EVERYWHERE: Pixels = px(8000.);

/// Asks before doing something that matters or cannot easily be undone.
pub struct Warning {
    /// The question.
    pub title: SharedString,
    /// What will happen.
    pub detail: SharedString,
    /// The label of the button that goes on, which names what it does.
    pub action: &'static str,
    /// Whether something is lost, which makes that button red.
    pub harmful: bool,
}

impl Warning {
    /// Opens the warning, also on top of another popup. `on_confirm` runs once it is closed, unless
    /// the person cancels.
    pub fn open(
        self,
        window: &mut Window,
        cx: &mut App,
        on_confirm: impl Fn(&mut Window, &mut App) + Clone + 'static,
    ) {
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let on_confirm = on_confirm.clone();
            dialog
                .title(self.title.clone())
                .description(self.detail.clone())
                .width(WIDTH)
                .centered()
                .p_5()
                .border_0()
                .bg(cx.theme().list_hover)
                // The usual dimming is below all popups, so a popup behind this one needs its own.
                .shadow(vec![BoxShadow {
                    color: black().opacity(0.5),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: EVERYWHERE,
                    inset: false,
                }])
                .entrance(DialogEntrance::FadeSlide)
                .confirm()
                .cancel_text("Cancel")
                .cancel_variant(ButtonVariant::Secondary)
                .ok_text(self.action)
                .ok_variant(if self.harmful {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Primary
                })
                .on_ok(move |_, window, cx| {
                    window.close_dialog(cx);
                    on_confirm(window, cx);
                    // It is closed already.
                    false
                })
        });
    }
}
