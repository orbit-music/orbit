//! Offers the download that playing from YouTube takes, and shows how far it is.
//!
//! It looks the same wherever it is. What it is for comes first, since few people know yt-dlp.

use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FontWeight, Pixels, SharedString, Window,
    component::{
        ActiveTheme, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
        h_flex,
        progress::{Progress as Bar, ProgressCircle},
        v_flex,
    },
    div,
    prelude::*,
    px,
};

use super::Playback;
use crate::{
    account::{Account, Setup},
    language::translate,
    releases::Progress,
    settings::row,
    ui::progress_ring,
    youtube,
};

const WIDTH: Pixels = px(440.);
/// Room for what the popup says, so that it stays as it is when the download begins.
const BODY_HEIGHT: Pixels = px(68.);
const BAR_HEIGHT: Pixels = px(6.);
/// The height of a line of text.
const LINE: Pixels = px(22.65);
const INSTALL_PAGE: &str = "https://github.com/yt-dlp/yt-dlp/wiki/Installation";

const RUNNING: &str = text!("Getting ready to play");
const FAILED: &str = text!("The download didn't work");

/// One row: what is needed, or how far it is.
#[derive(IntoElement)]
pub struct SetupPanel {
    account: Entity<Account>,
    /// Another button begins the download.
    is_begun_elsewhere: bool,
}

impl SetupPanel {
    pub fn new(account: &Entity<Account>) -> Self {
        Self {
            account: account.clone(),
            is_begun_elsewhere: false,
        }
    }

    pub fn begun_elsewhere(mut self) -> Self {
        self.is_begun_elsewhere = true;
        self
    }
}

impl RenderOnce for SetupPanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(megabytes) = youtube::megabytes() else {
            let button = Button::new("how-to-install")
                .primary()
                .label(t!("Show me how"))
                .on_click(|_, _, cx| cx.open_url(INSTALL_PAGE));
            let detail = t!("Install yt-dlp, then open Orbit again");
            return row(t!("One more program is needed"), detail, button, cx).into_any_element();
        };
        let account = self.account.clone();
        let (title, detail, action) = match self.account.read(cx).setup() {
            Setup::Running(download) => {
                let button = Button::new("cancel-setup")
                    .secondary()
                    .label(t!("Cancel"))
                    .on_click(move |_, _, cx| account.update(cx, Account::cancel_setup));
                let (progress, left) = (download.progress(), download.time_left());
                return running_row(progress, left, button, cx).into_any_element();
            }
            Setup::Failed(problem) => (
                translate(FAILED),
                SharedString::from(*problem),
                t!("Try again"),
            ),
            Setup::Idle => {
                let detail = t!(
                    "yt-dlp, a free program, {megabytes} MB. You only do this once",
                    megabytes
                );
                (
                    t!("One download is needed to play"),
                    detail.into(),
                    t!("Download"),
                )
            }
        };
        let button = (!self.is_begun_elsewhere).then(|| {
            Button::new("set-up")
                .primary()
                .label(action)
                .on_click(move |_, _, cx| account.update(cx, Account::set_up_playback))
        });
        row(title, detail, div().children(button), cx).into_any_element()
    }
}

/// As tall as a row without a bar, so nothing around it moves.
fn running_row(progress: Progress, left: Option<String>, button: Button, cx: &App) -> Div {
    let muted = cx.theme().muted_foreground;
    let left = left.unwrap_or_else(|| amount(progress));
    h_flex()
        .w_full()
        .gap_4()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .text_sm()
                .child(
                    h_flex()
                        .justify_between()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(translate(RUNNING)),
                        )
                        .child(div().text_color(muted).child(left)),
                )
                .child(h_flex().h(LINE).child(bar(progress, cx))),
        )
        .child(div().flex_none().child(button))
}

/// Moves on by itself while there is no telling how long it takes.
fn bar(progress: Progress, cx: &App) -> Bar {
    Bar::new("setup-progress")
        .accessibility_label(translate(RUNNING))
        .h(BAR_HEIGHT)
        .color(cx.theme().primary)
        .value(progress.share() * 100.)
        .loading(!matches!(progress, Progress::Downloading { .. }))
}

fn amount(progress: Progress) -> String {
    let megabytes = |bytes: u64| (bytes as f64 / 1e6).round();
    match progress {
        Progress::Beginning => t!("Starting…").into(),
        Progress::Downloading { done, total } => {
            t!(
                "{done} of {total} MB",
                done = megabytes(done),
                total = megabytes(total)
            )
        }
        Progress::Preparing => t!("Almost done…").into(),
    }
}

/// A small ring that fills up, for where there is no room for more.
pub fn setup_ring(share: f32, size: Pixels, cx: &App) -> ProgressCircle {
    progress_ring("setup-ring", share, cx.theme().foreground, cx)
        .accessibility_label(translate(RUNNING))
        .size(size)
}

/// One line about a download that goes on while the person does something else, and none after it.
#[derive(IntoElement)]
pub struct SetupLine {
    account: Entity<Account>,
}

impl SetupLine {
    pub fn new(account: &Entity<Account>) -> Self {
        let account = account.clone();
        Self { account }
    }
}

impl RenderOnce for SetupLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        const SIZE: Pixels = px(16.);
        let account = self.account.read(cx);
        let line = h_flex()
            .h(px(28.))
            .gap_2()
            .text_sm()
            .text_color(cx.theme().muted_foreground);
        match account.setup() {
            Setup::Running(download) => {
                let progress = download.progress();
                let left = download.time_left().unwrap_or_else(|| amount(progress));
                line.child(setup_ring(progress.share(), SIZE, cx))
                    .child(format!("{}. {left}", translate(RUNNING)))
            }
            Setup::Failed(_) => {
                let account = self.account.clone();
                line.child(translate(FAILED)).child(
                    Button::new("retry-setup")
                        .secondary()
                        .small()
                        .label(t!("Try again"))
                        .on_click(move |_, _, cx| account.update(cx, Account::set_up_playback)),
                )
            }
            Setup::Idle => line,
        }
    }
}

/// Opens when someone wants to play a song and that is not possible yet. The song plays afterwards.
pub fn open(
    account: Entity<Account>,
    playback: Entity<Playback>,
    window: &mut Window,
    cx: &mut App,
) {
    let popup = cx.new(|cx| SetupPopup::new(account.clone(), playback, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        let on_enter = account.clone();
        dialog
            .title(match account.read(cx).setup() {
                Setup::Idle => t!("One download, then your music plays"),
                Setup::Running(_) => translate(RUNNING),
                Setup::Failed(_) => translate(FAILED),
            })
            .w(WIDTH)
            .centered()
            .p_6()
            .border_0()
            .bg(cx.theme().list_hover)
            .entrance(DialogEntrance::FadeSlide)
            .on_ok(move |_, _, cx| {
                if youtube::megabytes().is_some() {
                    on_enter.update(cx, Account::set_up_playback);
                }
                false
            })
            .child(popup.clone())
    });
}

struct SetupPopup {
    account: Entity<Account>,
}

impl SetupPopup {
    fn new(
        account: Entity<Account>,
        playback: Entity<Playback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&account, |_, _, cx| cx.notify()).detach();
        let mut open = true;
        cx.observe_in(&playback, window, move |_, playback, window, cx| {
            if open && !playback.read(cx).needs_setup() {
                open = false;
                window.close_dialog(cx);
            }
        })
        .detach();
        // Whoever hides it still wants the song, but whoever turns it down does not.
        cx.on_release(move |this, cx| {
            if !matches!(this.account.read(cx).setup(), Setup::Running(_)) {
                playback.update(cx, |playback, _| playback.forget_wish());
            }
        })
        .detach();
        Self { account }
    }

    fn render_body(&self, megabytes: u64, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let text = div().text_sm().text_color(theme.muted_foreground);
        match self.account.read(cx).setup() {
            Setup::Idle => text
                .child(t!(
                    "Orbit plays your songs from YouTube, and needs yt-dlp for that, a free \
                     program. It's {megabytes} MB, you only do this once, and your song starts \
                     right after.",
                    megabytes
                ))
                .into_any_element(),
            Setup::Failed(problem) => text.child(format!("{problem}.")).into_any_element(),
            Setup::Running(download) => {
                let progress = download.progress();
                let left = download.time_left().unwrap_or_default();
                v_flex()
                    .h_full()
                    .justify_center()
                    .gap_2()
                    .child(bar(progress, cx))
                    .child(
                        text.flex()
                            .justify_between()
                            .child(amount(progress))
                            .child(left),
                    )
                    .into_any_element()
            }
        }
    }
}

impl Render for SetupPopup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(megabytes) = youtube::megabytes() else {
            return div().pt_2().child(SetupPanel::new(&self.account));
        };
        let account = self.account.clone();
        let close = |id, label| {
            Button::new(id)
                .label(label)
                .on_click(|_, window, cx| window.close_dialog(cx))
        };
        let begin = |label| {
            let account = account.clone();
            Button::new("begin-setup")
                .primary()
                .label(label)
                .on_click(move |_, _, cx| account.update(cx, Account::set_up_playback))
        };
        let [quiet, main] = match self.account.read(cx).setup() {
            Setup::Idle => [
                close("not-now", t!("Not now")).ghost(),
                begin(t!("Download")),
            ],
            Setup::Failed(_) => [
                close("not-now", t!("Not now")).ghost(),
                begin(t!("Try again")),
            ],
            Setup::Running(_) => {
                let account = account.clone();
                let cancel = Button::new("cancel-setup")
                    .ghost()
                    .label(t!("Cancel"))
                    .on_click(move |_, window, cx| {
                        account.update(cx, Account::cancel_setup);
                        window.close_dialog(cx);
                    });
                [cancel, close("hide", t!("Hide")).secondary()]
            }
        };
        v_flex()
            .pt_1()
            .gap_4()
            .child(div().h(BODY_HEIGHT).child(self.render_body(megabytes, cx)))
            .child(h_flex().justify_end().gap_2().child(quiet).child(main))
    }
}
