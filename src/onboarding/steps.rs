//! What a new person chooses after signing in. Everything is also in the settings.

use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, Hsla, Pixels, SharedString,
    base::Button as Pressable,
    component::{
        ActiveTheme, Icon,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::*,
    px, rgb, transparent_black,
};

use super::{Onboarding, heading, quiet_button};
use crate::{
    account::{Account, Setup, Status},
    player::{SetupLine, SetupPanel},
    settings::{self, app_themes, brand, change, row},
    spotify::{MusicSource, Obstacle},
    ui::Glyph,
    youtube,
};

const WIDTH: Pixels = px(440.);
/// Two rows of themes. The same everywhere, so the buttons stay in place, and every step fills it.
const HEIGHT: Pixels = px(216.);
/// With two of them and a note, a step is as tall as the themes.
const CHOICE_HEIGHT: Pixels = px(70.);
const BUTTON_WIDTH: Pixels = px(120.);
const QUIET_WIDTH: Pixels = px(66.);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Music,
    Library,
    Saving,
    Theme,
}

impl Step {
    pub const FIRST: Self = Self::Music;
    const ALL: [Self; 4] = [Self::Music, Self::Library, Self::Saving, Self::Theme];

    /// Without the library on Spotify, changes to it have only one place to go.
    pub fn next(self, synced: bool) -> Option<Self> {
        match self {
            Self::Music => Some(Self::Library),
            Self::Library if synced => Some(Self::Saving),
            Self::Library | Self::Saving => Some(Self::Theme),
            Self::Theme => None,
        }
    }

    pub fn previous(self, synced: bool) -> Option<Self> {
        match self {
            Self::Music => None,
            Self::Library => Some(Self::Music),
            Self::Theme if synced => Some(Self::Saving),
            Self::Saving | Self::Theme => Some(Self::Library),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Music => t!("How your music plays"),
            Self::Theme => t!("Make it yours"),
            Self::Library => t!("Your Spotify library"),
            Self::Saving => t!("Where your changes go"),
        }
    }
}

impl Onboarding {
    pub(super) fn render_step(&self, step: Step, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (detail, content) = match step {
            Step::Music => (
                if self.premium {
                    t!("Choose where the sound comes from.")
                } else {
                    t!("Without Premium, the sound comes from YouTube.")
                },
                self.render_music(cx),
            ),
            Step::Theme => (
                t!("Pick the colors you like."),
                div().child(app_themes(settings::get(cx), cx)),
            ),
            Step::Library => (t!("Bring it along, or start empty."), render_library(cx)),
            Step::Saving => (
                t!("For likes, follows, playlists, and your profile."),
                render_saving(cx),
            ),
        };
        let theme = cx.theme();
        let (here, elsewhere) = (theme.foreground, theme.secondary_active);
        let dots = h_flex().gap_2().children(Step::ALL.map(|one| {
            div()
                .size(px(6.))
                .rounded_full()
                .bg(if one == step { here } else { elsewhere })
        }));
        // The same room on both sides, which keeps the dots in the middle.
        let side = || h_flex().w(QUIET_WIDTH + px(8.) + BUTTON_WIDTH);
        let synced = settings::get(cx).sync_library;
        let back = step.previous(synced).map(|_| {
            quiet_button("back", t!("Back"), cx)
                .w_auto()
                .px(px(12.))
                // The label lines up with what is above.
                .ml(-px(12.))
                .on_click(cx.listener(|this, _, _, cx| this.go_back(cx)))
        });
        // It is no extra: without the download nothing plays, so that is what the main button does.
        let account = self.account.read(cx);
        let download = match account.setup() {
            _ if step != Step::Music || !account.needs_setup(cx) => None,
            _ if youtube::megabytes().is_none() => None,
            Setup::Idle => Some(t!("Download")),
            Setup::Failed(_) => Some(t!("Try again")),
            Setup::Running(_) => None,
        };
        let later = download.map(|_| {
            quiet_button("later", t!("Later"), cx)
                .w(QUIET_WIDTH)
                // The longest translation just fits.
                .px_0()
                .on_click(cx.listener(|this, _, _, cx| this.go_on(cx)))
        });
        let go_on = Button::new("go-on")
            .primary()
            .w(BUTTON_WIDTH)
            .h(px(36.))
            .label(match (download, step.next(synced)) {
                (Some(download), _) => download,
                (None, Some(_)) => t!("Continue"),
                (None, None) => t!("Start listening"),
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if download.is_some() {
                    this.account.update(cx, Account::set_up_playback);
                } else {
                    this.go_on(cx);
                }
            }));
        // The first step says more about it.
        let progress = (step != Step::Music).then(|| {
            h_flex()
                .absolute()
                .top_full()
                .left_0()
                .right_0()
                .pt_6()
                .justify_center()
                .child(SetupLine::new(&self.account))
        });
        let buttons = h_flex()
            .w_full()
            .justify_between()
            .child(side().children(back))
            .child(dots)
            .child(side().justify_end().gap_2().children(later).child(go_on));
        v_flex()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            // Balances the title bar above, so this is in the middle of the window.
            .pb(px(40.))
            .child(
                v_flex()
                    .relative()
                    .w(WIDTH)
                    .gap_6()
                    .child(heading(step.title(), detail.into(), false, cx))
                    .child(content.w_full().h(HEIGHT))
                    .child(buttons)
                    .children(progress),
            )
    }

    fn render_music(&self, cx: &Context<Self>) -> Div {
        let chosen = MusicSource::chosen_or_best(settings::get(cx).music_from, self.premium);
        let option = |source: MusicSource, detail: &'static str, enabled: bool| {
            let brand = brand(source);
            let color = Hsla::from(rgb(brand.color));
            choice(
                brand.label,
                detail,
                (brand.glyph, color),
                chosen == source,
                cx,
            )
            .map(|card| {
                if enabled {
                    card.on_click(move |_, _, cx| {
                        change(cx, |settings| settings.music_from = Some(source));
                    })
                } else {
                    card.disabled(true).opacity(0.45)
                }
            })
        };
        let spotify = if self.premium {
            t!("Straight from Spotify, in the best quality")
        } else {
            t!("Needs a Premium account")
        };
        let youtube = t!("The same songs, without Premium");
        with_note(
            [
                option(MusicSource::Spotify, spotify, self.premium),
                option(MusicSource::YouTube, youtube, true),
            ],
            self.render_readiness(cx),
        )
    }

    /// Whether music can play like this, and else what to do.
    fn render_readiness(&self, cx: &Context<Self>) -> AnyElement {
        let account = self.account.read(cx);
        // Choosing another source connects anew.
        let connected = matches!(account.status(), Status::SignedIn(_));
        let (title, detail) = match account.obstacle(cx) {
            Some(Obstacle::NeedsDownloader) => {
                return SetupPanel::new(&self.account)
                    .begun_elsewhere()
                    .into_any_element();
            }
            Some(Obstacle::NeedsPremium) => (
                t!("Choose YouTube to hear something"),
                t!("Spotify only plays with a Premium account"),
            ),
            None if matches!(account.status(), Status::Unavailable) => (
                t!("Can't reach Spotify"),
                t!("Check your internet connection. Orbit keeps trying"),
            ),
            None if !connected => (t!("Connecting…"), t!("This only takes a moment")),
            None => {
                let check = Icon::new(Glyph::Check).size(px(18.));
                // Below the one that marks the choice.
                let check = div().pr(px(18.)).child(check);
                let detail = t!("You can change this in the settings under Playback");
                return row(t!("Ready to play"), detail, check, cx).into_any_element();
            }
        };
        row(title, detail, div(), cx).into_any_element()
    }
}

/// Two choices, and what there is to say about them at the bottom.
fn with_note(choices: [Pressable; 2], note: impl IntoElement) -> Div {
    v_flex()
        .justify_between()
        .child(v_flex().gap_2().children(choices))
        .child(note)
}

fn render_library(cx: &App) -> Div {
    let synced = settings::get(cx).sync_library;
    let theme = cx.theme();
    let spotify = brand(MusicSource::Spotify);
    let option = |title, detail, icon, on: bool| {
        choice(title, detail, icon, synced == on, cx).on_click(move |_, _, cx| {
            change(cx, |settings| settings.sync_library = on);
        })
    };
    with_note(
        [
            option(
                t!("Load my library"),
                t!("Your playlists, likes, albums, and artists"),
                (spotify.glyph, rgb(spotify.color).into()),
                true,
            ),
            option(
                t!("Start empty"),
                t!("What you add stays in Orbit"),
                (Glyph::Laptop, theme.foreground),
                false,
            ),
        ],
        row(
            t!("Not sure yet?"),
            t!("You can change this in the settings under General"),
            div(),
            cx,
        ),
    )
}

fn render_saving(cx: &App) -> Div {
    let to_spotify = settings::get(cx).save_to_spotify;
    let theme = cx.theme();
    let spotify = brand(MusicSource::Spotify);
    let option = |title, detail, icon, on: bool| {
        choice(title, detail, icon, to_spotify == on, cx).on_click(move |_, _, cx| {
            change(cx, |settings| settings.save_to_spotify = on);
        })
    };
    with_note(
        [
            option(
                t!("Save to Spotify"),
                t!("They show up on all your devices"),
                (spotify.glyph, rgb(spotify.color).into()),
                true,
            ),
            option(
                t!("Only in Orbit"),
                t!("They stay on this computer until you send them"),
                (Glyph::Laptop, theme.foreground),
                false,
            ),
        ],
        row(
            t!("Not sure yet?"),
            t!("You can change this in the settings under Privacy"),
            div(),
            cx,
        ),
    )
}

/// One of a few options, of which one is chosen.
fn choice(
    title: &'static str,
    detail: &'static str,
    (glyph, color): (Glyph, Hsla),
    chosen: bool,
    cx: &App,
) -> Pressable {
    let theme = cx.theme();
    let (outline, ring) = (theme.foreground, theme.ring);
    let raised = theme.secondary;
    Pressable::new(title)
        .accessibility_label(SharedString::from(format!("{title}. {detail}")))
        .flex()
        .flex_none()
        .items_center()
        .justify_start()
        .gap_3()
        .w_full()
        .h(CHOICE_HEIGHT)
        .px_4()
        .rounded(theme.radius + px(4.))
        .border_2()
        .border_color(if chosen {
            outline
        } else {
            theme.secondary_active
        })
        .hover(move |style| style.bg(raised))
        .focus_visible(move |style| style.border_color(ring))
        .child(Icon::new(glyph).flex_none().size(px(22.)).text_color(color))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .items_start()
                .text_sm()
                .line_height(px(20.))
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(div().text_color(theme.muted_foreground).child(detail)),
        )
        .child(
            Icon::new(Glyph::Check)
                .flex_none()
                .size(px(18.))
                .text_color(if chosen { outline } else { transparent_black() }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(synced: bool) -> Vec<Step> {
        let steps: Vec<_> =
            std::iter::successors(Some(Step::FIRST), |step| step.next(synced)).collect();
        for pair in steps.windows(2) {
            assert_eq!(pair[1].previous(synced), Some(pair[0]));
        }
        assert_eq!(Step::FIRST.previous(synced), None);
        steps
    }

    #[test]
    fn the_steps_go_through_all_there_are() {
        assert_eq!(steps(true), Step::ALL);
    }

    #[test]
    fn an_empty_library_has_no_question_about_where_changes_go() {
        assert_eq!(steps(false), [Step::Music, Step::Library, Step::Theme]);
    }
}
