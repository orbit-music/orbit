//! The welcome screen, which takes a new person through signing in with Spotify and a few choices.

mod steps;

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt, App, Context, Entity, FontWeight, Pixels, SharedString, Window,
    component::{
        ActiveTheme, Icon,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        v_flex,
    },
    div, ease_out_quint,
    prelude::*,
    px,
};

use self::steps::Step;
use crate::{
    account::{Account, Status},
    app::Memory,
    settings::{self, Settings},
    ui::{Glyph, loading_ring, window_frame},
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
    /// The person is signing in just now, as opposed to having a saved login.
    signing_in: bool,
    /// Whether they went through the steps before, which happens once.
    set_up: bool,
    step: Option<Step>,
    /// What skipping a step goes back to.
    before: Settings,
    /// Whether the person has Premium, which is only known while connected.
    premium: bool,
}

impl Onboarding {
    pub fn new(account: Entity<Account>, cx: &mut Context<Self>) -> Self {
        cx.observe(&account, |this, account, cx| {
            let was_choosing = this.step.is_some();
            this.follow(account.read(cx).status());
            if !was_choosing {
                this.before = settings::get(cx).clone();
            }
            cx.notify();
        })
        .detach();
        settings::observe_in_view(cx, |_, cx| cx.notify());
        let again = is_wanted_again();
        Self {
            account,
            stage: if again {
                Stage::Welcome
            } else {
                Stage::Undecided
            },
            skipped: false,
            signing_in: again,
            set_up: !again && Memory::load().set_up,
            step: None,
            before: settings::get(cx).clone(),
            premium: false,
        }
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    fn follow(&mut self, status: &Status) {
        match status {
            Status::SigningIn { .. } => self.signing_in = true,
            Status::SignedOut { .. } => {
                self.signing_in = false;
                self.step = None;
            }
            Status::SignedIn(user) => {
                self.skipped = false;
                self.premium = user.premium;
                if std::mem::take(&mut self.signing_in) && !self.set_up {
                    self.step = Some(Step::FIRST);
                }
            }
            _ => {}
        }
        self.stage = if self.step.is_some() {
            Stage::Welcome
        } else {
            self.stage.after(status, self.skipped)
        };
    }

    fn skip(&mut self, cx: &mut Context<Self>) {
        self.skipped = true;
        self.stage = Stage::App;
        cx.notify();
    }

    /// Goes to the next step, or to the app after the last one.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        self.before = settings::get(cx).clone();
        self.step = self.step.and_then(Step::next);
        if self.step.is_none() {
            self.set_up = true;
            let mut memory = Memory::load();
            memory.set_up = true;
            memory.save();
            self.stage = Stage::App;
        }
        cx.notify();
    }

    /// Goes to the step before. What was chosen since stays chosen.
    fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(step) = self.step.and_then(Step::previous) {
            self.before = settings::get(cx).clone();
            self.step = Some(step);
            cx.notify();
        }
    }

    fn sign_in(&self, cx: &mut Context<Self>) {
        self.account.update(cx, Account::sign_in);
    }

    fn cancel(&self, cx: &mut Context<Self>) {
        self.account.update(cx, Account::sign_out);
    }
}

/// For trying the steps without signing out: `ORBIT_ONBOARDING=1 cargo run`.
fn is_wanted_again() -> bool {
    cfg!(debug_assertions) && std::env::var_os("ORBIT_ONBOARDING").is_some()
}

impl Render for Onboarding {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.step {
            Some(step) => self.render_step(step, cx).into_any_element(),
            None => self.render_sign_in(cx).into_any_element(),
        };
        window_frame(cx).child(content)
    }
}

impl Onboarding {
    fn render_sign_in(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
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
                        .icon(loading_ring("connecting-ring", cx.theme().foreground, cx))
                        .loading(true),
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
        v_flex()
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
                    .child(
                        div()
                            .w_full()
                            .mt_6()
                            .child(heading(title, detail, failed, cx)),
                    )
                    .child(div().w_full().mt_8().child(main))
                    .child(div().w_full().mt_2().child(other)),
            )
    }
}

/// A title and what it is about, which fade in when they change.
fn heading(
    title: &'static str,
    detail: SharedString,
    failed: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let color = if failed {
        theme.danger
    } else {
        theme.muted_foreground
    };
    let id = SharedString::from(format!("{title} {detail}"));
    v_flex()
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
        .child(div().text_sm().text_color(color).child(detail))
        .with_animation(
            id,
            Animation::new(FADE).with_easing(ease_out_quint()),
            |text, shown| text.opacity(shown).top(RISE * (1. - shown)),
        )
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

    #[test]
    fn trying_the_steps_again_waits_for_the_saved_login_on_the_welcome_screen() {
        for status in [Status::Loading, Status::Connecting] {
            assert_eq!(Stage::Welcome.after(&status, false), Stage::Welcome);
        }
    }
}
