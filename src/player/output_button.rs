//! The button that lets the person choose the speakers or headphones to play on.

use std::time::Duration;

use gpui_kit::{
    Anchor, App, Context, Div, ElementId, Entity, FontWeight, Pixels, SharedString, Task, Window,
    base::Button as Pressable,
    component::{
        ActiveTheme, Icon,
        popover::{Popover, PopoverState},
        v_flex,
    },
    div,
    prelude::*,
    px,
};

use super::{
    Playback,
    link_page::{Back, LinkPage},
};
use crate::{
    settings,
    spotify::{default_output, is_built_in, outputs, own_volume, set_output},
    ui::{Glyph, icon_button},
};

const WIDTH: Pixels = px(300.);
/// More than that scrolls.
pub(super) const MOST_HEIGHT: Pixels = px(320.);
/// The space on both sides of a row.
pub(super) const SIDE: Pixels = px(10.);
/// How often to look for devices while the list is open.
const LOOK: Duration = Duration::from_secs(2);

/// Something to play on.
#[derive(Clone)]
pub(super) struct Output {
    pub name: SharedString,
    /// Whether it is part of the computer.
    pub is_built_in: bool,
    /// How loud the device itself is, from 0 to 1, if Orbit can change that.
    pub volume: Option<f32>,
}

pub struct OutputButton {
    connected: Vec<Output>,
    /// The name of what the computer plays sound on.
    default: Option<SharedString>,
    link: Entity<LinkPage>,
    shows_link: bool,
    is_open: bool,
    looking: Task<()>,
}

impl OutputButton {
    pub fn new(playback: Entity<Playback>, cx: &mut Context<Self>) -> Self {
        settings::observe_in_view(cx, |_, cx| cx.notify());
        let link = cx.new(|cx| LinkPage::new(playback, cx));
        cx.observe(&link, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&link, |this, _, _: &Back, cx| {
            this.shows_link = false;
            cx.notify();
        })
        .detach();
        let mut this = Self {
            connected: Vec::new(),
            default: None,
            link,
            shows_link: false,
            is_open: false,
            looking: Task::ready(()),
        };
        this.look(cx);
        this
    }

    /// Finds out what is connected, again and again while the list is open. That can take a moment,
    /// so it begins before the list opens.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.looking = cx.spawn(async move |this, cx| {
            loop {
                let found = cx.background_spawn(async {
                    let outputs = outputs().into_iter().map(|name| Output {
                        is_built_in: is_built_in(&name),
                        volume: own_volume(&name),
                        name: name.into(),
                    });
                    (outputs.collect::<Vec<_>>(), default_output())
                });
                let (connected, default) = found.await;
                let goes_on = this.update(cx, |this, cx| {
                    this.connected = connected.clone();
                    this.default = default.map(Into::into);
                    (this.link).update(cx, |link, cx| link.set_connected(connected, cx));
                    cx.notify();
                    this.is_open
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(LOOK).await;
            }
        });
    }

    /// Plays there, or on whatever the computer uses.
    fn pick(&mut self, name: Option<SharedString>, cx: &mut Context<Self>) {
        // Before the speakers are not linked any more, so that the music moves only once.
        set_output(name.as_deref());
        self.link.update(cx, |link, cx| link.turn_off(cx));
        settings::change(cx, |settings| {
            settings.play_on = name.map(|name| name.to_string());
        });
    }

    fn list(&self, popover: &Entity<PopoverState>, cx: &mut Context<Self>) -> Div {
        let link = self.link.read(cx);
        let (is_linked, link_state) = (link.is_on(), link.state());
        // What is not connected is not used either.
        let picked = (settings::get(cx).play_on.as_ref())
            .and_then(|pick| self.connected.iter().find(|output| *output.name == **pick))
            .map(|output| output.name.clone());
        let is_picked = |name: Option<&SharedString>| !is_linked && name == picked.as_ref();
        let default = self.default.clone();
        let default = self.row(None, default, is_picked(None), popover, cx);
        let connected: Vec<_> = (self.connected.iter())
            .map(|output| {
                let is_picked = is_picked(Some(&output.name));
                self.row(Some(output), None, is_picked, popover, cx)
            })
            .collect();
        let link = pressable_row("orbit-link", px(48.), cx)
            .accessibility_label(format!("Orbit Link: {link_state}"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.shows_link = true;
                cx.notify();
            }))
            .child(line(
                Glyph::Logo,
                "Orbit Link".into(),
                Some(link_state),
                is_linked,
                false,
                cx,
            ))
            .child(
                Icon::new(if is_linked {
                    Glyph::Check
                } else {
                    Glyph::ChevronRight
                })
                .flex_none()
                .size(px(16.))
                .when(!is_linked, |this| {
                    this.text_color(cx.theme().muted_foreground)
                }),
            );
        v_flex()
            .child(title(t!("Play on")).px(SIDE).pb_1())
            .child(
                v_flex()
                    .id("outputs")
                    .max_h(MOST_HEIGHT)
                    .overflow_y_scroll()
                    .child(default)
                    .children(connected),
            )
            .child(link.mt_2())
    }

    /// Without an output, it stands for whatever the computer uses, which is the detail.
    fn row(
        &self,
        output: Option<&Output>,
        detail: Option<SharedString>,
        is_picked: bool,
        popover: &Entity<PopoverState>,
        cx: &mut Context<Self>,
    ) -> Pressable {
        let name = output.map(|output| output.name.clone());
        let label = name.clone().unwrap_or(t!("System default").into());
        let id = SharedString::from(format!("output-{}", name.as_deref().unwrap_or_default()));
        let (glyph, height) = match output {
            Some(output) => (output.glyph(), px(40.)),
            None => (Glyph::Laptop, px(48.)),
        };
        let (this, popover) = (cx.entity(), popover.clone());
        pressable_row(id, height, cx)
            .accessibility_label(if is_picked {
                t!("{name}, chosen", name = label).into()
            } else {
                label.clone()
            })
            .on_click(move |_, window, cx| {
                this.update(cx, |this, cx| this.pick(name.clone(), cx));
                // This tells the button that the list closed, so the button must not be in use.
                popover.update(cx, |popover, cx| popover.dismiss(window, cx));
            })
            .child(line(glyph, label, detail, is_picked, false, cx))
            .when(is_picked, |this| {
                this.child(Icon::new(Glyph::Check).flex_none().size(px(16.)))
            })
    }
}

impl Output {
    fn glyph(&self) -> Glyph {
        if self.is_built_in {
            Glyph::Laptop
        } else {
            Glyph::Speaker
        }
    }
}

impl Render for OutputButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let list = Popover::new("output-list")
            .anchor(Anchor::BottomRight)
            .trigger(icon_button("output", Glyph::Speaker, t!("Play on"), cx))
            .p_2()
            .on_open_change(cx.listener(|this, is_open: &bool, _, cx| {
                this.is_open = *is_open;
                if *is_open {
                    this.shows_link = this.link.read(cx).is_on();
                    this.look(cx);
                }
            }))
            .content(move |_, _, cx| {
                let popover = cx.entity();
                let page = this.update(cx, |this, cx| {
                    if this.shows_link {
                        this.link.clone().into_any_element()
                    } else {
                        this.list(&popover, cx).into_any_element()
                    }
                });
                div().w(WIDTH).pt_1().child(page)
            });
        div()
            .id("output-place")
            .flex_none()
            .on_hover(cx.listener(|this, is_hovered, _, cx| {
                if *is_hovered {
                    this.look(cx);
                }
            }))
            .child(list)
    }
}

pub(super) fn title(title: &'static str) -> Div {
    div()
        .line_height(px(24.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

/// A row that can be pressed, without what is in it.
pub(super) fn pressable_row(id: impl Into<SharedString>, height: Pixels, cx: &App) -> Pressable {
    let theme = cx.theme();
    let raised = theme.secondary;
    Pressable::new(ElementId::from(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .justify_start()
        .gap_3()
        .w_full()
        .h(height)
        .px(SIDE)
        .rounded(theme.radius)
        .text_sm()
        .hover(move |style| style.bg(raised))
        .focus_visible(move |style| style.bg(raised))
}

/// The icon and the name of an output, which are quiet if it is not used.
pub(super) fn about(output: &Output, detail: Option<SharedString>, is_used: bool, cx: &App) -> Div {
    let name = output.name.clone();
    line(output.glyph(), name, detail, is_used, !is_used, cx)
}

pub(super) fn line(
    glyph: Glyph,
    label: SharedString,
    detail: Option<SharedString>,
    is_bright: bool,
    is_quiet: bool,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let (bright, muted) = (theme.foreground, theme.muted_foreground);
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_3()
        .child(
            Icon::new(glyph)
                .flex_none()
                .size(px(18.))
                .text_color(if is_bright { bright } else { muted }),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .items_start()
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .line_height(px(20.))
                        .when(is_quiet, |this| this.text_color(muted))
                        .child(label),
                )
                .children(detail.map(|detail| {
                    div()
                        .w_full()
                        .truncate()
                        .text_xs()
                        .line_height(px(16.))
                        .text_color(muted)
                        .child(detail)
                })),
        )
}
