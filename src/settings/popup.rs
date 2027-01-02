use gpui_kit::{
    Anchor, AnyElement, App, Context, Div, Entity, Pixels, Point, ScrollHandle, SharedString, Task,
    Window,
    base::{Button as Pressable, InteractiveElementExt, ScrollBounce, Transition, transition},
    component::{
        ActiveTheme, Disableable, Icon, IconNamed, Selectable, Side, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
        h_flex,
        menu::{DropdownMenu, PopupMenuItem},
        scroll::ScrollableElement,
        slider::{Slider, SliderEvent, SliderState},
        switch::Switch,
        v_flex,
    },
    div, img,
    prelude::*,
    px, rgb,
};

use super::{
    Settings, StartPage,
    about::about,
    change,
    controls::controls,
    equalizer::EqualizerPanel,
    group::{Group, group_title, row},
    privacy::{observe_past, past},
    profile::Profile,
    save_log::SaveLog,
    storage::{Usage, size, storage_bar},
    store::{self, get, observe_in_view},
    theme_editor::ThemeEditor,
    updates::{Updates, update_button},
};
use crate::{
    account::Account,
    language::{Language, translate},
    local::{self, Local},
    player::SetupPanel,
    spotify::{CAN_PICK_OUTPUT, MusicSource, Obstacle, SoundQuality},
    ui::{Brand, Glyph, Warning, loading_ring},
    youtube::{self, SavedSongs},
};

const WIDTH: Pixels = px(700.);
/// The same for every section, so the popup does not jump. Fits the smallest window.
const HEIGHT: Pixels = px(456.);
const SECTIONS_WIDTH: Pixels = px(164.);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Appearance,
    Motion,
    Playback,
    Audio,
    Controls,
    Account,
    Storage,
    Privacy,
    About,
}

impl Section {
    /// In groups, each with a title.
    const ALL: [(&'static str, &'static [Section]); 2] = [
        (
            text!("Preferences"),
            &[
                Section::General,
                Section::Appearance,
                Section::Motion,
                Section::Playback,
                Section::Audio,
                Section::Controls,
            ],
        ),
        (
            text!("Application"),
            &[
                Section::Account,
                Section::Storage,
                Section::Privacy,
                Section::About,
            ],
        ),
    ];

    fn label(self) -> &'static str {
        match self {
            Section::General => t!("General"),
            Section::Appearance => t!("Appearance"),
            Section::Motion => t!("Motion"),
            Section::Playback => t!("Playback"),
            Section::Audio => t!("Audio"),
            Section::Controls => t!("Controls"),
            Section::Account => t!("Account"),
            Section::Storage => t!("Cache & Storage"),
            Section::Privacy => t!("Privacy"),
            Section::About => t!("About"),
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Section::General => Glyph::Settings,
            Section::Appearance => Glyph::Palette,
            Section::Motion => Glyph::Wind,
            Section::Playback => Glyph::CirclePlay,
            Section::Audio => Glyph::Headphones,
            Section::Controls => Glyph::Keyboard,
            Section::Account => Glyph::User,
            Section::Storage => Glyph::HardDrive,
            Section::Privacy => Glyph::Shield,
            Section::About => Glyph::Info,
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
            .title(div().text_xl().child(t!("Settings")))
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
    scroll: ScrollHandle,
    account: Entity<Account>,
    theme: Entity<ThemeEditor>,
    profile: Entity<Profile>,
    sensitivity: Entity<SliderState>,
    equalizer: Entity<EqualizerPanel>,
    /// How much room the saved songs take, once that is known.
    saved: Option<SavedSongs>,
    /// The most they may take, as it was when that was measured.
    limit: u32,
    measuring: Task<()>,
    /// How much of the bar they fill right now.
    shares: [f32; 2],
    updates: Entity<Updates>,
    log: Entity<SaveLog>,
}

impl Popup {
    fn new(
        section: Section,
        account: Entity<Account>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        observe_in_view(cx, |this, cx| {
            if this.limit != get(cx).saved_songs_gb {
                this.measure(cx);
            }
            cx.notify();
        });
        cx.observe(&account, |_, _, cx| cx.notify()).detach();
        observe_past(cx);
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
        let updates = Updates::shared(cx);
        cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        let scroll = ScrollHandle::new();
        let mut this = Self {
            section,
            scroll: scroll.clone(),
            account: account.clone(),
            theme: cx.new(|cx| ThemeEditor::new(window, cx)),
            profile: cx.new(|cx| Profile::new(account, window, cx)),
            sensitivity,
            equalizer: cx.new(|cx| EqualizerPanel::new(scroll, cx)),
            saved: None,
            limit: get(cx).saved_songs_gb,
            measuring: Task::ready(()),
            shares: [0.; 2],
            updates,
            log: cx.new(|_| SaveLog::new()),
        };
        this.measure(cx);
        this
    }

    /// Finds out how much room the saved songs take, without those that are too many.
    fn measure(&mut self, cx: &mut Context<Self>) {
        self.limit = get(cx).saved_songs_gb;
        let limit = self.limit;
        self.look_at_songs(move || youtube::keep_saved(limit), cx);
    }

    fn look_at_songs(
        &mut self,
        look: impl FnOnce() -> std::io::Result<SavedSongs> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let saved = cx.background_spawn(async move { look() });
        self.measuring = cx.spawn(async move |this, cx| match saved.await {
            Ok(saved) => {
                let _ = this.update(cx, |this, cx| {
                    this.saved = Some(saved);
                    cx.notify();
                });
            }
            Err(error) => log::error!("Could not look at the saved songs: {error}"),
        });
    }

    /// What the saved songs take up. The liked ones are those liked by now.
    fn usage(&self, cx: &App) -> Usage {
        let account = self.account.read(cx);
        let songs = self.saved.iter().flat_map(|saved| &saved.songs);
        let (mut liked, mut other) = (0, 0);
        for (id, bytes) in songs {
            if account.likes(id, cx) {
                liked += bytes;
            } else {
                other += bytes;
            }
        }
        Usage::new(liked, other, get(cx).saved_songs_gb)
    }

    /// Lets the bar fill and empty smoothly.
    fn follow_usage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [liked, other] = self.usage(cx).shares();
        let motion = &cx.theme().motion;
        let slide = Transition::new(motion.duration_slow).easing(motion.easing_move.clone());
        self.shares = [
            transition("liked-share", liked, slide.clone(), window, cx),
            transition("other-share", other, slide, window, cx),
        ];
    }

    fn render_saved_songs(&self, cx: &Context<Self>) -> impl IntoElement {
        let usage = self.usage(cx);
        let count = self.saved.as_ref().map(|saved| saved.songs.len());
        let detail = match count {
            None => t!("Looking…").to_owned(),
            Some(0) => t!("YouTube songs you play are kept to start at once").to_owned(),
            Some(count) => {
                let (used, limit) = (size(usage.used()), size(usage.limit));
                match count {
                    1 => t!("1 YouTube song, {used} of {limit} used", used, limit),
                    _ => t!(
                        "{count} YouTube songs, {used} of {limit} used",
                        count,
                        used,
                        limit
                    ),
                }
            }
        };
        let clear = Button::new("clear-songs")
            .danger()
            .label(t!("Clear"))
            .disabled(count.unwrap_or_default() == 0)
            .on_click(cx.listener(|_, _, window, cx| {
                let this = cx.weak_entity();
                Warning {
                    title: t!("Clear your saved songs?").into(),
                    detail: t!("You can still play them, but they take a moment longer to start.")
                        .into(),
                    action: t!("Clear"),
                    harmful: true,
                }
                .open(window, cx, move |_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.look_at_songs(youtube::clear_saved, cx);
                    });
                });
            }));
        v_flex()
            .gap_3()
            .child(row(t!("Saved songs"), detail, clear, cx))
            .child(storage_bar(usage, self.shares, cx))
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
        let button = |section: Section| {
            let selected = self.section == section;
            side_button(section.label(), section.label(), cx)
                .when(selected, |this| this.bg(raised).text_color(text))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.section = section;
                    // Each one starts at its top.
                    this.scroll.set_offset(Point::default());
                    cx.notify();
                }))
                .child(side_icon(section.glyph()))
                .child(section.label())
        };
        let groups = Section::ALL.map(|(title, sections)| {
            v_flex()
                .gap(px(2.))
                .child(group_title(translate(title), cx).px(px(10.)).pb_1())
                .children(sections.iter().copied().map(button))
        });
        v_flex()
            .flex_none()
            .w(SECTIONS_WIDTH)
            .gap_3()
            // The icons line up with the title.
            .ml(-px(10.))
            .child(
                v_flex()
                    .id("sections")
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .overflow_y_scroll()
                    .children(groups),
            )
            .child(update_button(&self.updates, cx))
    }

    fn render_music_source(&self, cx: &Context<Self>) -> impl IntoElement {
        let account = self.account.read(cx);
        let source = account.source();
        let detail = match (account.obstacle(cx), source) {
            (Some(Obstacle::NeedsPremium), _) => {
                t!("Needs a Premium account. YouTube works without")
            }
            (Some(Obstacle::NeedsDownloader), _) => t!("Can't play yet. Finish the setup below"),
            (None, MusicSource::Spotify) => t!("Songs play straight from Spotify"),
            (None, MusicSource::YouTube) => t!("Finds your Spotify songs on YouTube"),
        };
        let picker = brand(source)
            .button(cx)
            .accessibility_label(t!("Play music from {source}", source = brand(source).label))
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
        row(t!("Play music from"), detail, picker, cx)
    }

    fn render_downloader(&self, version: &str, cx: &Context<Self>) -> AnyElement {
        let account = self.account.clone();
        let remove = Button::new("remove-downloader")
            .danger()
            .label(t!("Remove"))
            .on_click(move |_, window, cx| {
                let account = account.clone();
                Warning {
                    title: t!("Remove yt-dlp?").into(),
                    detail: t!(
                        "Songs from YouTube only play with it. You can download it again at \
                             any time."
                    )
                    .into(),
                    action: t!("Remove"),
                    harmful: true,
                }
                .open(window, cx, move |_, cx| {
                    account.update(cx, Account::remove_setup);
                });
            });
        let detail = t!("Uses yt-dlp {version}, which updates itself", version);
        row(t!("Playing from YouTube"), detail, remove, cx).into_any_element()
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
                    .child(Slider::new(&self.sensitivity).accessibility_label(t!("Sensitivity"))),
            )
            .child(
                div()
                    .w(px(40.))
                    .text_sm()
                    .text_right()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{value}%")),
            );
        row(
            t!("Sensitivity"),
            t!("How strongly the bars react"),
            slider,
            cx,
        )
    }

    fn render_local_changes(&self, cx: &Context<Self>) -> impl IntoElement {
        let is_sending = self.account.read(cx).is_sending();
        let account = self.account.clone();
        let forget = Button::new("forget-local")
            .danger()
            .label(t!("Undo all"))
            .disabled(is_sending)
            .on_click(move |_, window, cx| {
                let account = account.clone();
                Warning {
                    title: t!("Undo everything that is only in Orbit?").into(),
                    detail: t!(
                        "Playlists you made here are deleted for good. Everything else goes \
                             back to how it is on Spotify."
                    )
                    .into(),
                    action: t!("Undo all"),
                    harmful: true,
                }
                .open(window, cx, move |_, cx| {
                    account.update(cx, Account::forget_local);
                });
            });
        let account = self.account.clone();
        let send = brand(MusicSource::Spotify)
            .button(cx)
            .label(t!("Send to Spotify"))
            .when(is_sending, |this| {
                let color = rgb(brand(MusicSource::Spotify).text).into();
                this.icon(loading_ring("sending", color, cx)).loading(true)
            })
            .on_click(move |_, window, cx| {
                let account = account.clone();
                Warning {
                    title: t!("Send your changes to Spotify?").into(),
                    detail: sending(local::get(cx)).into(),
                    action: t!("Send"),
                    harmful: false,
                }
                .open(window, cx, move |_, cx| {
                    account.update(cx, Account::send_local);
                });
            });
        row(
            t!("Changes only in Orbit"),
            t!("Not on your other devices yet"),
            h_flex()
                .gap_2()
                .child(forget)
                // Otherwise they would go to Spotify and be gone from here.
                .when(get(cx).sync_library, |this| this.child(send)),
            cx,
        )
    }

    fn render_section(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        match self.section {
            Section::General => self.render_general(cx).into_any_element(),
            Section::Appearance => self.theme.clone().into_any_element(),
            Section::Motion => self.render_motion(cx).into_any_element(),
            Section::Playback => self.render_playback(cx).into_any_element(),
            Section::Audio => self.render_audio(cx).into_any_element(),
            Section::Controls => controls(window, cx).into_any_element(),
            Section::Account => self.profile.clone().into_any_element(),
            Section::Storage => self.render_storage(cx).into_any_element(),
            Section::Privacy => self.render_privacy(cx).into_any_element(),
            Section::About => about(cx).into_any_element(),
        }
    }

    fn render_motion(&self, cx: &Context<Self>) -> Div {
        let settings = get(cx);
        let motion = Group::new(t!("Animations"))
            .child(row(
                t!("Moving art"),
                t!("Lets the art on the home page flow"),
                toggle(t!("Moving art"), settings.moving_art, |settings, on| {
                    settings.moving_art = on;
                }),
                cx,
            ))
            .child(row(
                t!("Reduce motion"),
                t!("Turns off all animations"),
                toggle(
                    t!("Reduce motion"),
                    settings.reduce_motion,
                    |settings, on| {
                        settings.reduce_motion = on;
                    },
                ),
                cx,
            ));
        let player = Group::new(t!("Player"))
            .child(row(
                t!("Visualizer"),
                if cx.reduce_motion() {
                    t!("Stays still while motion is reduced")
                } else {
                    t!("Moves the progress bar to the music")
                },
                toggle(t!("Visualizer"), settings.visualizer, |settings, on| {
                    settings.visualizer = on;
                }),
                cx,
            ))
            .when(settings.visualizer, |group| {
                group.child(self.render_sensitivity(cx))
            });
        groups().child(player).child(motion)
    }

    fn render_playback(&self, cx: &Context<Self>) -> Div {
        let settings = get(cx);
        let obstacle = self.account.read(cx).obstacle(cx);
        let needs_setup = obstacle == Some(Obstacle::NeedsDownloader);
        let installed = youtube::installed().filter(|_| !needs_setup);
        let music = Group::new(t!("Music"))
            .child(self.render_music_source(cx))
            .when(needs_setup, |group| {
                group.child(SetupPanel::new(&self.account))
            })
            .when_some(installed, |group, installed| {
                group.child(self.render_downloader(&installed.version, cx))
            });
        let transitions = Group::new(t!("Between songs")).child(row(
            t!("Crossfade"),
            t!("Fades the end of a song into the next one"),
            choice(
                [(t!("Off"), 0), ("3 s", 3), ("6 s", 6), ("12 s", 12)],
                settings.crossfade,
                |settings, seconds| settings.crossfade = seconds,
            ),
            cx,
        ));
        let output = Group::new(t!("Speakers and headphones")).child(row(
            t!("Pause on device change"),
            t!("Pauses when your computer switches to another device"),
            toggle(
                t!("Pause on device change"),
                settings.pause_on_device_change,
                |settings, on| settings.pause_on_device_change = on,
            ),
            cx,
        ));
        groups()
            .child(music)
            .child(transitions)
            .when(CAN_PICK_OUTPUT, |this| this.child(output))
    }

    fn render_audio(&self, cx: &Context<Self>) -> Div {
        let settings = get(cx);
        // YouTube has one quality, and says nothing about how loud songs are.
        let is_spotify = self.account.read(cx).source() == MusicSource::Spotify;
        let sound = Group::new(t!("Sound"))
            .when(is_spotify, |group| {
                group
                    .child(row(
                        t!("Sound quality"),
                        t!("Changes with the next song"),
                        choice(
                            [
                                (t!("Low"), SoundQuality::Low),
                                (t!("Normal"), SoundQuality::Normal),
                                (t!("High"), SoundQuality::High),
                            ],
                            settings.sound_quality,
                            |settings, quality| settings.sound_quality = quality,
                        ),
                        cx,
                    ))
                    .child(row(
                        t!("Even volume"),
                        t!("Plays quiet and loud songs equally loud"),
                        toggle(t!("Even volume"), settings.even_volume, |settings, on| {
                            settings.even_volume = on;
                        }),
                        cx,
                    ))
            })
            .child(self.equalizer.clone());
        groups().child(sound)
    }

    fn render_storage(&self, cx: &Context<Self>) -> Div {
        let songs = Group::new(t!("Songs"))
            .child(row(
                t!("Room for saved songs"),
                t!("1 GB is about 300 songs"),
                choice(
                    [("1 GB", 1), ("3 GB", 3), ("10 GB", 10)],
                    get(cx).saved_songs_gb,
                    |settings, limit| settings.saved_songs_gb = limit,
                ),
                cx,
            ))
            .child(self.render_saved_songs(cx));
        groups().child(songs)
    }

    fn render_privacy(&self, cx: &Context<Self>) -> Div {
        let settings = get(cx);
        let changes = Group::new(t!("Your changes"))
            .child(row(
                t!("Save to Spotify"),
                match (settings.save_to_spotify, settings.sync_library) {
                    (true, true) => {
                        t!("Likes, follows, playlists, and profile are on all your devices")
                    }
                    (true, false) => t!("Only your profile, as long as Sync library is off"),
                    (false, _) => {
                        t!("New likes, follows, playlists, and profile changes stay in Orbit")
                    }
                },
                toggle(
                    t!("Save to Spotify"),
                    settings.save_to_spotify,
                    |settings, on| settings.save_to_spotify = on,
                ),
                cx,
            ))
            .when(!local::get(cx).is_empty(), |group| {
                group.child(self.render_local_changes(cx))
            });
        groups().child(changes).child(past(cx))
    }

    fn render_general(&self, cx: &Context<Self>) -> Div {
        let settings = get(cx);
        let startup = Group::new(t!("Startup"))
            .child(row(
                t!("Start on"),
                t!("The page you see when the app opens"),
                choice(
                    [
                        (t!("Home"), StartPage::Home),
                        (t!("Search"), StartPage::Search),
                        (t!("Library"), StartPage::Library),
                    ],
                    settings.start_page,
                    |settings, page| settings.start_page = page,
                ),
                cx,
            ))
            .child(row(
                t!("Start with"),
                t!("Your last song and queue, or nothing"),
                choice(
                    [(t!("Last queue"), true), (t!("Empty"), false)],
                    settings.pick_up_where_left_off,
                    |settings, on| settings.pick_up_where_left_off = on,
                ),
                cx,
            ));
        let library = Group::new(t!("Library")).child(row(
            t!("Sync library"),
            if settings.sync_library {
                t!("Loads your playlists, likes, albums, and artists from Spotify")
            } else {
                t!("Orbit begins empty, and what you add stays here")
            },
            toggle(t!("Sync library"), settings.sync_library, |settings, on| {
                settings.sync_library = on;
            }),
            cx,
        ));
        let files = Group::new(t!("Files"))
            .child(row(
                t!("Settings file"),
                t!("Your editor suggests what to write"),
                Button::new("open-file")
                    .secondary()
                    .label(t!("Open settings.json"))
                    .on_click(|_, _, cx| store::open_file(cx)),
                cx,
            ))
            .child(self.log.clone());
        let language = Group::new(t!("Language")).child(row(
            t!("App language"),
            t!("Songs and artists keep their names"),
            language_picker(settings.language),
            cx,
        ));
        groups()
            .child(startup)
            .child(language)
            .child(library)
            .child(files)
    }
}

impl Render for Popup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_sensitivity(window, cx);
        if self.section == Section::Storage {
            self.follow_usage(window, cx);
        }
        let problem = store::problem(cx).map(|problem| {
            div()
                .pb_4()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(t!("settings.json: {problem}. Changes made here won't be saved until that is fixed.", problem))
        });
        h_flex()
            .items_stretch()
            .gap_6()
            .pt_3()
            .h(HEIGHT)
            .child(self.render_sections(cx))
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(ScrollBounce::new(
                        "settings-bounce",
                        &self.scroll,
                        div()
                            .id(self.section.label())
                            .size_full()
                            .overflow_y_scroll()
                            .lock_scroll_axis()
                            .track_scroll(&self.scroll)
                            .child(
                                v_flex()
                                    // Room for the scrollbar, and for the outline of the chosen
                                    // theme.
                                    .pr_3()
                                    .children(problem)
                                    .child(self.render_section(window, cx)),
                            ),
                    ))
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

/// What happens when the changes are sent.
fn sending(local: &Local) -> String {
    let changes = match local.count() {
        1 => t!("One change goes to your account and all your devices.").to_owned(),
        count => t!(
            "{count} changes go to your account and all your devices.",
            count
        ),
    };
    if local.has_removed() {
        let removed = t!("Playlists you deleted here are deleted there too.");
        format!("{changes} {removed}")
    } else {
        changes
    }
}

pub fn brand(source: MusicSource) -> Brand {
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

fn flag(language: Language) -> impl IntoElement {
    img(language.flag().path())
        .flex_none()
        .w(px(18.))
        .h(px(12.))
}

fn language_picker(chosen: Language) -> impl IntoElement {
    Button::new("language")
        .secondary()
        .child(flag(chosen))
        .child(chosen.name())
        .accessibility_label(format!("{}: {}", t!("App language"), chosen.name()))
        .dropdown_caret(true)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let menu = menu.check_side(Side::Right);
            Language::ALL.into_iter().fold(menu, |menu, language| {
                menu.item(
                    PopupMenuItem::element(move |_, _| {
                        h_flex()
                            .gap_2()
                            .child(flag(language))
                            .child(language.name())
                    })
                    .accessibility_label(language.name())
                    .checked(language == chosen)
                    .on_click(move |_, _, cx| {
                        change(cx, |settings| settings.language = language);
                    }),
                )
            })
        })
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

pub(super) fn choice<T: Copy + PartialEq + 'static, const N: usize>(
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

pub(super) fn groups() -> Div {
    v_flex().gap(px(28.))
}

/// The icon of a button on the left.
pub(super) fn side_icon(glyph: Glyph) -> Icon {
    Icon::new(glyph).size(px(16.)).flex_none()
}

/// One of the buttons on the left.
pub(super) fn side_button(id: &'static str, label: impl Into<SharedString>, cx: &App) -> Pressable {
    let theme = cx.theme();
    let (raised, text) = (theme.secondary, theme.foreground);
    Pressable::new(id)
        .accessibility_label(label)
        .flex()
        .items_center()
        .justify_start()
        .gap_2()
        .w_full()
        .flex_none()
        .h(px(32.))
        .px(px(10.))
        .rounded(theme.radius)
        .text_sm()
        .line_height(px(20.))
        .text_color(theme.muted_foreground)
        .hover(move |style| style.text_color(text))
        .focus_visible(move |style| style.bg(raised).text_color(text))
}
