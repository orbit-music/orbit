//! The account area at the bottom of the sidebar.

use gpui_kit::{
    App, Div, Entity, FontWeight, Pixels, SharedString,
    component::{
        ActiveTheme, Icon,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::*,
    px,
};

use super::{
    layout,
    row::{cell, end},
};
use crate::{
    account::{Account, Status},
    settings::{self, Section},
    ui::{Glyph, avatar, avatar_frame, bone, fade_in, icon_button, pulse, text_bone},
};

const HEIGHT: Pixels = px(48.);
/// How far the gear is moved to the right. Exactly below the square icon that collapses the sidebar,
/// its round shape looks too far left.
const GEAR_SHIFT: Pixels = px(1.);
/// As large as the covers of the playlists above it.
const PICTURE_SIZE: Pixels = layout::COVER_SIZE;

/// Shows who is signed in, or signs in when clicked, with a button for the settings beside it.
pub fn account_row(
    account: &Entity<Account>,
    expansion: f32,
    title_opacity: f32,
    cx: &App,
) -> impl IntoElement + use<> {
    let status = account.read(cx).status();
    // There is room for about 17 letters next to the settings.
    let (title, detail): (SharedString, SharedString) = match status {
        Status::Loading | Status::Connecting => ("Spotify".into(), t!("Connecting…").into()),
        Status::SignedOut { problem } => (
            t!("Sign in").into(),
            problem.clone().unwrap_or(t!("Connect Spotify").into()),
        ),
        Status::SigningIn { .. } => (t!("Signing in…").into(), t!("Finish in browser").into()),
        Status::Unavailable => (t!("Not connected").into(), t!("Click to try again").into()),
        Status::SignedIn(user) if user.premium => (user.handle(), t!("Spotify Premium").into()),
        Status::SignedIn(user) => (user.handle(), t!("Spotify Free").into()),
    };

    let theme = cx.theme();
    // No background on hover: the row is a person, not one more destination.
    let variant = ButtonCustomVariant::new(cx)
        .foreground(theme.foreground)
        .hover_foreground(theme.foreground);
    let label = SharedString::from(format!("{title}, {detail}"));
    let width = layout::width(expansion) - layout::GUTTER * 2.;
    let person = Button::new("account")
        .custom(variant)
        .w(width)
        .h(HEIGHT)
        .p_0()
        .rounded(theme.radius_lg)
        .justify_start()
        .overflow_hidden()
        .accessibility_label(label.clone())
        .when(title_opacity == 0., |this| this.tooltip(label))
        .child(
            // Exactly fills the button, which would center anything wider and cut off the picture.
            h_flex()
                .flex_none()
                .w(width)
                .h(HEIGHT)
                .overflow_hidden()
                .map(|this| {
                    if matches!(status, Status::Loading | Status::Connecting) {
                        this.child(pulse("account-loading", skeleton(title_opacity, cx)))
                    } else {
                        let person = h_flex()
                            .gap(layout::TITLE_GAP)
                            .child(cell().child(picture(status, cx)))
                            .child(text(title, detail, cx).opacity(title_opacity));
                        this.child(fade_in("account-loaded", person))
                    }
                }),
        );

    let section = match status {
        Status::SigningIn { .. } | Status::SignedIn(_) => Section::Account,
        _ => Section::General,
    };
    let clicked = account.clone();
    let person = match status {
        Status::Loading | Status::Connecting => person,
        Status::SignedOut { .. } => {
            person.on_click(move |_, _, cx| clicked.update(cx, Account::sign_in))
        }
        Status::Unavailable => {
            person.on_click(move |_, _, cx| clicked.update(cx, Account::restore))
        }
        Status::SigningIn { .. } => {
            person.on_click(move |_, _, cx| clicked.read(cx).reopen_page(cx))
        }
        Status::SignedIn(_) => person.on_click(move |_, window, cx| {
            settings::open(section, clicked.clone(), window, cx);
        }),
    };
    let account = account.clone();
    let settings = icon_button("account-settings", Glyph::Settings, t!("Settings"), cx)
        .on_click(move |_, window, cx| settings::open(section, account.clone(), window, cx));
    div().flex_none().px(layout::GUTTER).pt_2().pb_2().child(
        div()
            .relative()
            .child(person)
            // Below the button that collapses the sidebar, and gone once it is collapsed.
            .when(title_opacity > 0., |this| {
                this.child(
                    end(expansion)
                        .mr(-GEAR_SHIFT)
                        // Or a click would also reach the person behind it.
                        .occlude()
                        .opacity(title_opacity)
                        .child(settings),
                )
            }),
    )
}

/// The person's picture, or an outline of someone.
fn picture(status: &Status, cx: &App) -> Div {
    match status {
        Status::SignedIn(user) => avatar(&user.name, user.picture.as_ref(), PICTURE_SIZE, cx),
        _ => avatar_frame(PICTURE_SIZE, cx).child(
            Icon::new(Glyph::User)
                .size(layout::ICON_SIZE)
                .text_color(cx.theme().muted_foreground),
        ),
    }
}

/// Where the person will be.
fn skeleton(title_opacity: f32, cx: &App) -> Div {
    h_flex()
        .gap(layout::TITLE_GAP)
        .child(cell().child(bone(cx).size(PICTURE_SIZE).rounded_full()))
        .child(
            v_flex()
                .gap(px(10.))
                .opacity(title_opacity)
                .child(text_bone(px(92.), cx))
                .child(text_bone(px(52.), cx)),
        )
}

fn text(title: SharedString, detail: SharedString, cx: &App) -> Div {
    div()
        .flex_none()
        // Leaves room for the settings button.
        .w(layout::TITLE_WIDTH - layout::BUTTON_SIZE)
        .text_sm()
        .child(
            div()
                .truncate()
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .child(
            div()
                .truncate()
                .text_xs()
                .line_height(px(16.))
                .text_color(cx.theme().muted_foreground)
                .child(detail),
        )
}
