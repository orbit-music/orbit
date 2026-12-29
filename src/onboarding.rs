//! The welcome screen, which takes a new person through signing in with Spotify.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt, App, Context, Entity, FontWeight, Pixels, SharedString, Window,
    component::{
        ActiveTheme, Disableable, Icon,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        v_flex,
    },
    div, ease_out_quint,
    prelude::*,
    px,
};

use crate::{
    account::{Account, Status},
    ui::{Glyph, window_frame},
};

const WIDTH: Pixels = px(340.);
const LOGO_SIZE: Pixels = px(64.);
const BUTTON_HEIGHT: Pixels = px(44.);
const FADE: Duration = Duration::from_millis(350);
/// How far the text rises as it fades in.
const RISE: Pixels = px(6.);

/// What the window shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// No window yet, for the moment it takes to look for a saved login. Without it, the wrong
    /// screen would flash by at launch.
    Undecided,
    Welcome,
    App,
}

impl Stage {
    fn after(self, status: &Status, skipped: bool) -> Self {
        match status {
            Status::SignedIn(_) => Stage::App,
            Status::SignedOut { .. } if !skipped => Stage::Welcome,
            // There is a saved login, so this is no new person.
            Status::Connecting | Status::Unavailable if self == Stage::Undecided => Stage::App,
            _ => self,
        }
    }
}

pub struct Onboarding {
    account: Entity<Account>,
    stage: Stage,
    /// The person wants to look around first. The sidebar still offers to sign in.
    skipped: bool,
}

impl Onboarding {
    pub fn new(account: Entity<Account>, cx: &mut Context<Self>) -> Self {
        cx.observe(&account, |this, account, cx| {
            this.follow(account.read(cx).status());
            cx.notify();
        })
        .detach();
        Self {
            account,
            stage: Stage::Undecided,
            skipped: false,
        }
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    fn follow(&mut self, status: &Status) {
        if matches!(status, Status::SignedIn(_)) {
            self.skipped = false;
        }
        self.stage = self.stage.after(status, self.skipped);
    }

    fn skip(&mut self, cx: &mut Context<Self>) {
        self.skipped = true;
        self.stage = Stage::App;
        cx.notify();
    }

    fn sign_in(&self, cx: &mut Context<Self>) {
        self.account.update(cx, Account::sign_in);
    }

    fn cancel(&self, cx: &mut Context<Self>) {
        self.account.update(cx, Account::sign_out);
    }
}

impl Render for Onboarding {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let skip = quiet_button("skip", "Skip for now", cx);
        let cancel = quiet_button("cancel", "Cancel", cx);
        let sign_in = |label: &'static str| {
            wide_button("sign-in")
                .primary()
                .icon(Icon::new(Glyph::Spotify).size(px(18.)))
                .label(label)
        };

        // Every step has the same parts in the same places, so only the words change.
        let mut failed = false;
        let (title, detail, main, other): (_, SharedString, _, _) =
            match self.account.read(cx).status() {
                Status::SigningIn { .. } => (
                    "Finish in your browser",
                    "Agree on Spotify's page, then come back here.".into(),
                    wide_button("reopen")
                        .secondary()
                        .label("Open Spotify again")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.account.read(cx).reopen_page(cx);
                        })),
                    cancel.on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                ),
                Status::Loading | Status::Connecting | Status::SignedIn(_) => (
                    "Signing you in",
                    "This only takes a moment.".into(),
                    wide_button("connecting")
                        .secondary()
                        .label("Connecting…")
                        .loading(true)
                        .disabled(true),
                    cancel.on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                ),
                Status::Unavailable => {
                    failed = true;
                    (
                        "Can't reach Spotify",
                        "Check your internet connection and try again.".into(),
                        sign_in("Try again")
                            .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
                        skip.on_click(cx.listener(|this, _, _, cx| this.skip(cx))),
                    )
                }
                Status::SignedOut { problem } => {
                    failed = problem.is_some();
                    (
                        "Welcome to Orbit Music",
                        match problem {
                            Some(problem) => format!("{problem}.").into(),
                            None => "Sign in with Spotify to get started.".into(),
                        },
                        sign_in("Continue with Spotify")
                            .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
                        skip.on_click(cx.listener(|this, _, _, cx| this.skip(cx))),
                    )
                }
            };

        let theme = cx.theme();
        let text = v_flex()
            .relative()
            .w_full()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(if failed {
                        theme.danger
                    } else {
                        theme.muted_foreground
                    })
                    .child(detail.clone()),
            )
            .with_animation(
                SharedString::from(format!("{title} {detail}")),
                Animation::new(FADE).with_easing(ease_out_quint()),
                |text, shown| text.opacity(shown).top(RISE * (1. - shown)),
            );

        let steps = v_flex()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            // Balances the title bar above, so this is in the middle of the window.
            .pb(px(40.))
            .child(
                v_flex()
                    .w(WIDTH)
                    .items_center()
                    .child(
                        Icon::new(Glyph::Logo)
                            .size(LOGO_SIZE)
                            .text_color(theme.foreground),
                    )
                    .child(div().w_full().mt_6().child(text))
                    .child(div().w_full().mt_8().child(main))
                    .child(div().w_full().mt_2().child(other)),
            );
        window_frame(cx).child(steps)
    }
}

fn wide_button(id: &'static str) -> Button {
    Button::new(id).w_full().h(BUTTON_HEIGHT)
}

/// The way out, which should not compete with the button above it.
fn quiet_button(id: &'static str, label: &'static str, cx: &App) -> Button {
    let theme = cx.theme();
    let quiet = ButtonCustomVariant::new(cx)
        .foreground(theme.muted_foreground)
        .hover_foreground(theme.foreground);
    Button::new(id)
        .custom(quiet)
        .w_full()
        .h(px(36.))
        .label(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIGNED_OUT: Status = Status::SignedOut { problem: None };

    fn after(statuses: &[Status], skipped: bool) -> Stage {
        let follow = |stage: Stage, status| stage.after(status, skipped);
        statuses.iter().fold(Stage::Undecided, follow)
    }

    #[test]
    fn a_saved_login_goes_straight_to_the_app() {
        assert_eq!(after(&[Status::Loading], false), Stage::Undecided);
        let connecting = [Status::Loading, Status::Connecting];
        assert_eq!(after(&connecting, false), Stage::App);
        // Also when the connection is lost later on.
        let lost = [Status::Connecting, Status::Unavailable, Status::Loading];
        assert_eq!(after(&lost, false), Stage::App);
    }

    #[test]
    fn a_new_person_stays_on_the_welcome_screen_until_signed_in() {
        let page = "".into();
        let signing_in = [
            Status::Loading,
            SIGNED_OUT,
            Status::SigningIn { page },
            Status::Connecting,
            Status::Unavailable,
        ];
        assert_eq!(after(&signing_in, false), Stage::Welcome);
    }

    #[test]
    fn signing_out_leads_back_unless_the_welcome_was_skipped() {
        assert_eq!(Stage::App.after(&SIGNED_OUT, false), Stage::Welcome);
        assert_eq!(Stage::App.after(&SIGNED_OUT, true), Stage::App);
    }
}
