//! The part of the popup about the look of the app: the theme, its colors and the font.

use gpui_kit::{
    Anchor, App, Context, Div, Entity, FocusHandle, Focusable, Hsla, SharedString, Subscription,
    Window,
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
        h_flex,
        input::{Input, InputEvent, InputState},
        select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
    },
    div,
    prelude::*,
    px,
};

use super::{
    Settings, change,
    group::{Group, row},
    popup::{choice, groups},
    store::{MatchSong, get, observe_in_view},
    themes::themes,
};
use crate::{
    language::translate,
    theme::{
        Appearance, Color, Palette, Part,
        fonts::{self, SYSTEM},
    },
    ui::{Warning, chevron},
};

const MAX_NAME_LENGTH: usize = 40;

/// The parts with a row of their own: what they are called, and where they are.
const COLORS: [(Part, &str, &str); 6] = [
    (
        Part::Background,
        text!("Background"),
        text!("Behind everything"),
    ),
    (
        Part::Surface,
        text!("Player bar"),
        text!("The bar at the bottom"),
    ),
    (
        Part::Raised,
        text!("Buttons and menus"),
        text!("Also whatever is selected"),
    ),
    (Part::Text, text!("Text"), text!("Titles and names")),
    (
        Part::MutedText,
        text!("Quiet text"),
        text!("Artists, times, and details"),
    ),
    (
        Part::Accent,
        text!("Keyboard outline"),
        text!("Shows where the keyboard is"),
    ),
];

/// A font in the list, written in itself.
#[derive(Clone)]
struct FontName(SharedString);

impl SelectItem for FontName {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        if self.0 == SYSTEM {
            translate(SYSTEM).into()
        } else {
            self.0.clone()
        }
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            // Fonts would otherwise make their rows higher or lower.
            .h(px(20.))
            .line_height(px(20.))
            .truncate()
            .when(self.0 != SYSTEM, |this| this.font_family(self.0.clone()))
            .child(self.title())
    }

    fn value(&self) -> &SharedString {
        &self.0
    }
}

type FontList = SelectState<SearchableVec<FontName>>;

pub struct ThemeEditor {
    font: Entity<FontList>,
    /// Has the focus while the list of fonts is closed.
    closed_font: FocusHandle,
    /// How many fonts are in the list.
    listed: usize,
    /// The name of the theme, to change it.
    name: Entity<InputState>,
    /// The theme whose name that is.
    named: String,
    pickers: Vec<Picker>,
}

struct Picker {
    part: Part,
    state: Entity<ColorPickerState>,
    _changes: Subscription,
}

impl ThemeEditor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_in_view(cx, |_, cx| cx.notify());
        let font = cx.new(|cx| {
            SelectState::new(SearchableVec::new(Vec::new()), None, window, cx).searchable(true)
        });
        cx.subscribe(
            &font,
            |_, _, event: &SelectEvent<SearchableVec<FontName>>, cx| {
                if let SelectEvent::Confirm(Some(font)) = event {
                    let font = font.to_string();
                    change(cx, |settings| settings.font = font);
                }
            },
        )
        .detach();
        // Turns its chevron.
        cx.observe(&font, |_, _, cx| cx.notify()).detach();
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("Name"))
                .validate(|name, _| name.chars().count() <= MAX_NAME_LENGTH)
        });
        cx.subscribe_in(&name, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } | InputEvent::Blur = event {
                this.rename(cx);
                // Goes back to the old name if the new one is taken.
                this.named.clear();
                this.sync(window, cx);
            }
        })
        .detach();
        // The popup may close while the person is still in the field.
        cx.on_release(|this, cx| this.rename(cx)).detach();
        Self {
            closed_font: font.focus_handle(cx),
            font,
            listed: 0,
            name,
            named: String::new(),
            pickers: Vec::new(),
        }
    }

    fn rename(&self, cx: &mut App) {
        let name = self.name.read(cx).value();
        if !self.named.is_empty() && name.trim() != self.named {
            change(cx, |settings| settings.rename_theme(&self.named, &name));
        }
    }

    /// Everything follows the settings, which may also change in their file.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = get(cx);
        let (palette, chosen) = (
            settings.palette(),
            SharedString::from(settings.font.clone()),
        );
        let own = settings.has_own_theme().then(|| settings.theme.clone());

        let fonts = fonts::all(cx);
        if self.listed != fonts.len() + 1 {
            self.listed = fonts.len() + 1;
            let names = std::iter::once(SYSTEM.into()).chain(fonts.iter().cloned());
            let names = SearchableVec::new(names.map(FontName).collect::<Vec<_>>());
            self.font.update(cx, |font, cx| {
                font.set_items(names, window, cx);
                font.set_selected_value(&chosen, window, cx);
            });
        } else if self
            .font
            .read(cx)
            .selected_value()
            .is_some_and(|font| *font != chosen)
        {
            self.font
                .update(cx, |font, cx| font.set_selected_value(&chosen, window, cx));
        }

        let named = own.unwrap_or_default();
        if self.named != named {
            self.named = named.clone();
            self.name
                .update(cx, |input, cx| input.set_value(named, window, cx));
        }

        if !palette
            .parts()
            .eq(self.pickers.iter().map(|picker| picker.part))
        {
            let parts = palette.parts();
            self.pickers = parts.map(|part| Picker::new(part, window, cx)).collect();
        }
        for Picker { part, state, .. } in &self.pickers {
            let Some(color) = palette.color(*part) else {
                continue;
            };
            // Nothing here can be see-through. Otherwise the picker's own color stays, which is more
            // exact than the one in the file.
            let shown = state.read(cx).value();
            if !shown.is_some_and(|shown| shown.a == 1. && Color::from(shown) == color) {
                state.update(cx, |state, cx| {
                    state.set_value(Hsla::from(color), window, cx)
                });
            }
        }
    }

    fn render_font(&self, cx: &App) -> impl IntoElement {
        let font = &get(cx).font;
        let detail = if fonts::is_installed(font, cx) {
            t!("Used in the whole app").to_owned()
        } else {
            t!("“{font}” isn't on this computer", font)
        };
        // The list does not say that it is open, but what it focuses then is another part of it.
        let is_open = self.font.focus_handle(cx) != self.closed_font;
        let list = Select::new(&self.font)
            .icon(chevron(is_open))
            .w(px(200.))
            .accessibility_label(t!("Font"))
            .placeholder(t!("Choose a font"))
            .search_placeholder(t!("Search fonts"));
        Group::new(t!("Text")).child(row(t!("Font"), detail, list, cx))
    }

    fn render_name(&self, cx: &App) -> impl IntoElement {
        let title = t!("Your own theme");
        if !get(cx).has_own_theme() {
            let detail = t!("Starts when you change a color below");
            return row(title, detail, div(), cx).into_any_element();
        }
        let name = self.named.clone();
        let delete = Button::new("delete-theme")
            .danger()
            .label(t!("Delete"))
            .on_click(move |_, window, cx| {
                let name = name.clone();
                Warning {
                    title: t!("Delete “{name}”?", name).into(),
                    detail: t!("Its colors are gone for good.").into(),
                    action: t!("Delete"),
                    harmful: true,
                }
                .open(window, cx, move |_, cx| {
                    change(cx, |settings| settings.delete_theme(&name));
                });
            });
        let controls = h_flex()
            .gap_2()
            .child(div().w(px(160.)).child(Input::new(&self.name)))
            .child(delete);
        row(title, t!("Name it as you like"), controls, cx).into_any_element()
    }

    /// The pickers of the parts that `is_shown` picks, next to each other.
    fn swatches(
        &self,
        label: &'static str,
        palette: &Palette,
        is_shown: impl Fn(Part) -> bool,
        cx: &App,
    ) -> Div {
        // Sets dark colors apart from the popup, which is nearly the same.
        let outline = cx.theme().foreground.opacity(0.25);
        // Those of the theme are the likeliest to be used again.
        let colors = COLORS.map(|(part, ..)| part);
        let own = colors.into_iter().filter_map(|part| palette.color(part));
        let own: Vec<Hsla> = own.map(Hsla::from).collect();
        let pickers = self.pickers.iter().filter(|picker| is_shown(picker.part));
        h_flex().gap_1().children(pickers.map(|picker| {
            div()
                .p(px(1.))
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(outline)
                .child(
                    ColorPicker::new(&picker.state)
                        .small()
                        .anchor(Anchor::TopRight)
                        .accessibility_label(label)
                        .featured_colors(own.clone()),
                )
        }))
    }

    fn render_colors(&self, cx: &App) -> impl IntoElement {
        let palette = get(cx).palette();
        let rows = COLORS.map(|(part, title, detail)| {
            let (title, detail) = (translate(title), translate(detail));
            let swatch = self.swatches(title, &palette, |other| other == part, cx);
            row(title, detail, swatch, cx)
        });
        let seek_bar = self.swatches(
            t!("Progress bar"),
            &palette,
            |part| matches!(part, Part::SeekBar(_)),
            cx,
        );
        let art = self.swatches(
            t!("Home page art"),
            &palette,
            |part| matches!(part, Part::Art(_)),
            cx,
        );
        Group::new(t!("Colors"))
            .child(self.render_name(cx))
            .children(rows)
            .child(row(
                t!("Progress bar"),
                t!("From start to end"),
                seek_bar,
                cx,
            ))
            .child(row(t!("Home page art"), t!("From cold to hot"), art, cx))
            .child(row(
                t!("Match the song"),
                t!("Uses the cover's colors"),
                choice(
                    [
                        (t!("Off"), MatchSong::Off),
                        (t!("Progress bar"), MatchSong::ProgressBar),
                        (t!("Both"), MatchSong::Both),
                    ],
                    get(cx).match_song,
                    |settings, choice| settings.match_song = choice,
                ),
                cx,
            ))
            .child(row(
                t!("Style"),
                t!("Fits small details to the background"),
                choice(
                    [
                        (t!("Dark"), Appearance::Dark),
                        (t!("Light"), Appearance::Light),
                    ],
                    palette.appearance,
                    Settings::set_appearance,
                ),
                cx,
            ))
    }
}

impl Picker {
    fn new(part: Part, window: &mut Window, cx: &mut Context<ThemeEditor>) -> Self {
        let state = cx.new(|cx| ColorPickerState::new(window, cx));
        let changes = cx.subscribe(&state, move |_, _, event, cx| {
            if let ColorPickerEvent::Change(Some(color)) = event {
                let color = Color::from(*color);
                change(cx, |settings| settings.set_color(part, color));
                cx.notify();
            }
        });
        Self {
            part,
            state,
            _changes: changes,
        }
    }
}

impl Render for ThemeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(window, cx);
        groups()
            .child(Group::new(t!("Theme")).child(themes(get(cx), cx)))
            .child(self.render_font(cx))
            .child(self.render_colors(cx))
    }
}
