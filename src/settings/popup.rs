use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FontWeight, Hsla, Pixels,
    SharedString, Window,
    base::Button as Pressable,
    component::{
        ActiveTheme, Disableable, Icon, Selectable, Side, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
        h_flex,
        menu::{DropdownMenu, PopupMenuItem},
        scroll::ScrollableElement,
        slider::{Slider, SliderEvent, SliderState},
        switch::Switch,
        v_flex,
    },
    div,
    prelude::*,
    px, rgb, transparent_black,
};

use super::{
    Settings, StartPage,
    about::about,
    change,
    profile::Profile,
    store::{self, LyricsStyle, get, observe_in_view},
};
use crate::{
    account::Account,
    local::{self, Local},
    spotify::{MusicSource, Obstacle, SoundQuality},
    theme::Palette,
    ui::{Brand, Glyph, Warning},
};

const WIDTH: Pixels = px(700.);
/// The same for every section, so the popup does not jump. Fits the smallest window.
const HEIGHT: Pixels = px(360.);
const SECTIONS_WIDTH: Pixels = px(136.);
const PREVIEW_HEIGHT: Pixels = px(68.);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Appearance,
    Playback,
    General,
    Account,
    About,
}

impl Section {
    const ALL: [Section; 5] = [
        Section::Appearance,
        Section::Playback,
        Section::General,
        Section::Account,
        Section::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::Appearance => "Appearance",
            Section::Playback => "Playback",
            Section::General => "General",
            Section::Account => "Account",
            Section::About => "About",
        }
    }
}

pub fn open(section: Section, account: Entity<Account>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let popup = cx.new(|cx| Popup::new(section, account, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        let on_enter = popup.clone();
        dialog
            .title("Settings")
            .w(WIDTH)
            .centered()
            .p_6()
            .border_0()
            .bg(cx.theme().list_hover)
            .entrance(DialogEntrance::FadeSlide)
            .on_ok(move |_, _, cx| {
                on_enter.update(cx, Popup::confirm);
                false
            })
            .child(popup.clone())
    });
}

struct Popup {
    section: Section,
    account: Entity<Account>,
    profile: Entity<Profile>,
    sensitivity: Entity<SliderState>,
}

impl Popup {
    fn new(
        section: Section,
        account: Entity<Account>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        observe_in_view(cx, |_, cx| cx.notify());
        cx.observe(&account, |_, _, cx| cx.notify()).detach();
        let sensitivity = cx.new(|_| SliderState::new().max(100.).step(5.));
        cx.subscribe(&sensitivity, |_, _, event, cx| match event {
            SliderEvent::Change(value) => {
                let value = value.end() as u8;
                store::preview(cx, |settings| settings.visualizer_sensitivity = value);
            }
            SliderEvent::Release(value) => {
                let value = value.end() as u8;
                change(cx, |settings| settings.visualizer_sensitivity = value);
            }
        })
        .detach();
        Self {
            section,
            account: account.clone(),
            profile: cx.new(|cx| Profile::new(account, window, cx)),
            sensitivity,
        }
    }

    /// Everything but the profile is saved as soon as it changes.
    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.section == Section::Account {
            self.profile.update(cx, Profile::save);
        }
    }

    fn render_sections(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let (raised, text) = (theme.secondary, theme.foreground);
        v_flex()
            .flex_none()
            .w(SECTIONS_WIDTH)
            .gap_1()
            // The labels line up with the title.
            .ml(-px(10.))
            .children(Section::ALL.map(|section| {
                let selected = self.section == section;
                Pressable::new(section.label())
                    .accessibility_label(section.label())
                    .flex()
                    .justify_start()
                    .w_full()
                    .h(px(32.))
                    .px(px(10.))
                    .rounded(theme.radius)
                    .text_sm()
                    .line_height(px(20.))
                    .text_color(theme.muted_foreground)
                    .when(selected, |this| this.bg(raised).text_color(text))
                    .hover(move |style| style.text_color(text))
                    .focus_visible(move |style| style.bg(raised).text_color(text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.section = section;
                        cx.notify();
                    }))
                    .child(section.label())
            }))
    }

    fn render_music_source(&self, cx: &Context<Self>) -> impl IntoElement {
        let account = self.account.read(cx);
        let source = account.source();
        let detail = match (account.obstacle(cx), source) {
            (Some(Obstacle::NeedsPremium), _) => "Needs a Premium account. YouTube works without",
            (Some(Obstacle::NeedsDownloader), _) => "Needs yt-dlp to be installed",
            (None, MusicSource::Spotify) => "Songs play straight from Spotify",
            (None, MusicSource::YouTube) => "Finds your Spotify songs on YouTube",
        };
        let picker = brand(source)
            .button(cx)
            .accessibility_label(format!("Play music from {}", brand(source).label))
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                // The logos are on the left.
                let menu = menu.check_side(Side::Right);
                [MusicSource::YouTube, MusicSource::Spotify]
                    .into_iter()
                    .fold(menu, |menu, option| {
                        let brand = brand(option);
                        let icon = Icon::new(brand.glyph).text_color(rgb(brand.color));
                        menu.item(
                            PopupMenuItem::new(brand.label)
                                .icon(icon)
                                .checked(option == source)
                                .on_click(move |_, _, cx| {
                                    change(cx, |settings| settings.music_from = Some(option));
                                }),
                        )
                    })
            });
        row("Play music from", detail, picker, cx)
    }

    /// The slider follows the settings, which may also change in their file.
    fn sync_sensitivity(&self, window: &mut Window, cx: &mut Context<Self>) {
        let value = f32::from(get(cx).visualizer_sensitivity.min(100));
        if self.sensitivity.read(cx).value().end() != value {
            self.sensitivity
                .update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
    }

    fn render_sensitivity(&self, cx: &Context<Self>) -> impl IntoElement {
        let value = get(cx).visualizer_sensitivity.min(100);
        let slider = h_flex()
            .gap_3()
            .child(
                div()
                    .w(px(140.))
                    .child(Slider::new(&self.sensitivity).accessibility_label("Sensitivity")),
            )
            .child(
                div()
                    .w(px(40.))
                    .text_sm()
                    .text_right()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{value}%")),
            );
        row("Sensitivity", "How strongly the bars react", slider, cx)
    }

    fn render_local_changes(&self, cx: &Context<Self>) -> impl IntoElement {
        let is_sending = self.account.read(cx).is_sending();
        let account = self.account.clone();
        let forget = Button::new("forget-local")
            .ghost()
            .label("Undo all…")
            .disabled(is_sending)
            .on_click(move |_, window, cx| {
                let account = account.clone();
                Warning {
                    title: "Undo everything that is only in Orbit?".into(),
                    detail: "Playlists you made here are deleted for good. Everything else goes \
                             back to how it is on Spotify."
                        .into(),
                    action: "Undo all",
                    harmful: true,
                }
                .open(window, cx, move |_, cx| {
                    account.update(cx, Account::forget_local);
                });
            });
        let account = self.account.clone();
        let send = Button::new("send-local")
            .secondary()
            .label("Send to Spotify…")
            .loading(is_sending)
            .disabled(is_sending)
            .on_click(move |_, window, cx| {
                let account = account.clone();
                Warning {
                    title: "Send your changes to Spotify?".into(),
                    detail: sending(local::get(cx)).into(),
                    action: "Send",
                    harmful: false,
                }
                .open(window, cx, move |_, cx| {
                    account.update(cx, Account::send_local);
                });
            });
        row(
            "Changes only in Orbit",
            "Not on your other devices yet",
            h_flex().gap_2().child(forget).child(send),
            cx,
        )
    }

    fn render_section(&self, cx: &Context<Self>) -> AnyElement {
        let settings = get(cx);
        let section = v_flex().gap_5();
        match self.section {
            Section::Appearance => section
                .child(themes(settings, cx))
                .child(row(
                    "Your own theme",
                    "Copies this one into the settings file to edit",
                    Button::new("copy-theme")
                        .secondary()
                        .label("Make a copy")
                        .on_click(|_, _, cx| {
                            change(cx, Settings::copy_theme);
                            store::open_file(cx);
                        }),
                    cx,
                ))
                .child(row(
                    "Moving art",
                    "Lets the art on the home page flow",
                    toggle("Moving art", settings.moving_art, |settings, on| {
                        settings.moving_art = on;
                    }),
                    cx,
                ))
                .child(row(
                    "Visualizer",
                    if cx.reduce_motion() {
                        "Stays still while motion is reduced"
                    } else {
                        "Moves the progress bar to the music"
                    },
                    toggle("Visualizer", settings.visualizer, |settings, on| {
                        settings.visualizer = on;
                    }),
                    cx,
                ))
                .when(settings.visualizer, |section| {
                    section.child(self.render_sensitivity(cx))
                })
                .child(row(
                    "Lyrics screen",
                    match settings.lyrics_style {
                        LyricsStyle::Default => "Lines that follow the music",
                        LyricsStyle::Orbit => "Words that circle the cover in space",
                    },
                    choice(
                        [
                            ("Default", LyricsStyle::Default),
                            ("Orbit", LyricsStyle::Orbit),
                        ],
                        settings.lyrics_style,
                        |settings, style| settings.lyrics_style = style,
                    ),
                    cx,
                ))
                .child(row(
                    "Reduce motion",
                    "Turns off all animations",
                    toggle("Reduce motion", settings.reduce_motion, |settings, on| {
                        settings.reduce_motion = on;
                    }),
                    cx,
                )),
            Section::Playback => section
                .child(self.render_music_source(cx))
                // YouTube has one quality, and says nothing about how loud songs are.
                .when(
                    self.account.read(cx).source() == MusicSource::Spotify,
                    |section| {
                        section
                            .child(row(
                                "Sound quality",
                                "Lower uses less data. Starts with the next song",
                                choice(
                                    [
                                        ("Low", SoundQuality::Low),
                                        ("Normal", SoundQuality::Normal),
                                        ("High", SoundQuality::High),
                                    ],
                                    settings.sound_quality,
                                    |settings, quality| settings.sound_quality = quality,
                                ),
                                cx,
                            ))
                            .child(row(
                                "Even volume",
                                "Plays quiet and loud songs equally loud",
                                toggle("Even volume", settings.even_volume, |settings, on| {
                                    settings.even_volume = on;
                                }),
                                cx,
                            ))
                    },
                ),
            Section::General => section
                .child(row(
                    "Start on",
                    "The page you see when the app opens",
                    choice(
                        [
                            ("Home", StartPage::Home),
                            ("Search", StartPage::Search),
                            ("Library", StartPage::Library),
                        ],
                        settings.start_page,
                        |settings, page| settings.start_page = page,
                    ),
                    cx,
                ))
                .child(row(
                    "Save to Spotify",
                    if settings.save_to_spotify {
                        "Your likes, playlists and profile are on all your devices"
                    } else {
                        "New likes, playlists and profile changes stay in Orbit"
                    },
                    toggle(
                        "Save to Spotify",
                        settings.save_to_spotify,
                        |settings, on| settings.save_to_spotify = on,
                    ),
                    cx,
                ))
                .when(!local::get(cx).is_empty(), |section| {
                    section.child(self.render_local_changes(cx))
                })
                .child(row(
                    "Settings file",
                    "Changes show up as soon as you save it",
                    Button::new("open-file")
                        .secondary()
                        .label("Open settings.json")
                        .on_click(|_, _, cx| store::open_file(cx)),
                    cx,
                )),
            Section::Account => section.child(self.profile.clone()),
            Section::About => section.child(about(cx)),
        }
        .into_any_element()
    }
}

impl Render for Popup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_sensitivity(window, cx);
        let problem = store::problem(cx).map(|problem| {
            div()
                .pb_4()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!(
                    "settings.json: {problem}. Changes made here won't be saved until that is fixed."
                ))
        });
        h_flex()
            .items_stretch()
            .gap_6()
            .pt_3()
            .h(HEIGHT)
            .child(self.render_sections(cx))
            .child(
                div().flex_1().min_w_0().child(
                    div()
                        // Each section has its own place to scroll to.
                        .id(self.section.label())
                        .size_full()
                        .overflow_y_scrollbar()
                        .child(
                            v_flex()
                                // Room for the scrollbar, and for the outline of the chosen theme.
                                .pr_3()
                                .children(problem)
                                .child(self.render_section(cx)),
                        ),
                ),
            )
    }
}

/// What happens when the changes are sent.
fn sending(local: &Local) -> String {
    let changes = match local.count() {
        1 => "One change goes".to_owned(),
        count => format!("{count} changes go"),
    };
    let removed = if local.has_removed() {
        " Playlists you deleted here are deleted there too."
    } else {
        ""
    };
    format!("{changes} to your account and all your devices.{removed}")
}

fn brand(source: MusicSource) -> Brand {
    match source {
        MusicSource::Spotify => Brand {
            label: "Spotify",
            glyph: Glyph::Spotify,
            color: 0x1ed760,
            text: 0x000000,
        },
        MusicSource::YouTube => Brand {
            label: "YouTube",
            glyph: Glyph::YouTube,
            color: 0xff0000,
            text: 0xffffff,
        },
    }
}

/// A setting: what it is on the left, and what changes it on the right.
pub(super) fn row(
    title: &'static str,
    detail: &'static str,
    control: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .gap_4()
        .justify_between()
        // In line with the pictures of the themes.
        .px(px(4.))
        .child(
            v_flex()
                .min_w_0()
                .text_sm()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(div().text_color(cx.theme().muted_foreground).child(detail)),
        )
        .child(div().flex_none().child(control))
}

fn toggle(
    label: &'static str,
    on: bool,
    set: impl Fn(&mut Settings, bool) + 'static,
) -> impl IntoElement {
    Switch::new(label)
        .accessibility_label(label)
        .checked(on)
        .on_change(move |on, _, cx| change(cx, |settings| set(settings, *on)))
}

fn choice<T: Copy + PartialEq + 'static, const N: usize>(
    options: [(&'static str, T); N],
    chosen: T,
    set: impl Fn(&mut Settings, T) + Copy + 'static,
) -> impl IntoElement {
    h_flex().gap_1().children(options.map(|(label, option)| {
        Button::new(label)
            .ghost()
            .small()
            .label(label)
            .selected(option == chosen)
            .on_click(move |_, _, cx| change(cx, |settings| set(settings, option)))
    }))
}

fn themes(settings: &Settings, cx: &App) -> impl IntoElement {
    let cards = settings.all_themes().into_iter().map(|(name, palette)| {
        let chosen = settings.theme == *name;
        let choose = {
            let name = name.to_string();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                change(cx, |settings| settings.theme = name.clone());
            }
        };
        theme_card(name, &palette, chosen, cx).on_click(choose)
    });
    div().grid().grid_cols(3).gap_3().children(cards)
}

/// A theme's name below a glimpse of its colors.
fn theme_card(name: SharedString, palette: &Palette, chosen: bool, cx: &App) -> Pressable {
    const MARKS: usize = 9;
    let theme = cx.theme();
    let (outline, quiet, ring) = (theme.foreground, theme.muted_foreground, theme.ring);
    let marks = (0..MARKS).map(|ix| {
        let heat = (ix + 1) as f32 / MARKS as f32;
        let size = px(3. + 7. * heat);
        div()
            .size(size)
            .rounded(size / 2. * (1. - heat))
            .bg(palette.art.at(heat))
    });
    let line = |width: f32| div().h(px(4.)).w(px(width)).rounded_full();
    let preview = v_flex()
        .w_full()
        .h(PREVIEW_HEIGHT)
        .justify_between()
        .p(px(10.))
        .rounded(theme.radius)
        // Sets it apart where the popup has nearly the same color.
        .border_1()
        .border_color(theme.secondary_active)
        .bg(Hsla::from(palette.background))
        .child(h_flex().h(px(12.)).gap(px(4.)).children(marks))
        .child(
            v_flex()
                .gap(px(5.))
                .child(line(52.).bg(Hsla::from(palette.text)))
                .child(line(34.).bg(Hsla::from(palette.muted_text))),
        );
    Pressable::new(ElementId::from(name.clone()))
        .accessibility_label(name.clone())
        .flex()
        .flex_col()
        .items_start()
        .min_w_0()
        .gap(px(6.))
        .text_sm()
        .line_height(px(20.))
        .text_color(if chosen { outline } else { quiet })
        .hover(move |style| style.text_color(outline))
        .focus_visible(move |style| style.text_color(ring))
        .child(
            div()
                .w_full()
                .p(px(2.))
                .rounded(theme.radius + px(4.))
                .border_2()
                .border_color(if chosen { outline } else { transparent_black() })
                .child(preview),
        )
        .child(div().w_full().px(px(4.)).truncate().child(name))
}
