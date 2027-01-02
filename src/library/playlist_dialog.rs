//! Asks for the name and the cover of a playlist.

use std::{cell::Cell, sync::Arc};

use gpui_kit::{
    AnyElement, App, Context, Entity, Focusable, Image, ObjectFit, Pixels, SharedString, Window,
    base::Button as Pressable,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogEntrance,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div, img,
    prelude::*,
    px,
};

use super::{Library, artwork, menus::Batch};
use crate::{
    spotify::Collection,
    ui::{Cover, Cropper, Glyph, PictureProblem, choose_picture, cover},
};

const WIDTH: Pixels = px(420.);
const COVER_SIZE: Pixels = px(88.);
/// As in Spotify's own apps.
const MAX_LENGTH: usize = 100;

/// What it is about.
#[derive(Clone)]
pub enum Subject {
    /// A new playlist with these songs in it.
    New(Batch),
    Known(Collection),
}

/// What becomes of the cover. Nothing changes on Spotify until it is saved.
#[derive(Clone)]
enum CoverChange {
    None,
    Replace(Arc<Image>),
    Remove,
}

pub fn open(subject: Subject, library: Entity<Library>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let title = match subject {
        Subject::New(_) => t!("New playlist"),
        Subject::Known(_) => t!("Edit playlist"),
    };
    let popup = cx.new(|cx| Popup::new(subject, library, window, cx));
    let unfocused = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if unfocused.replace(false) {
            let name = popup.read(cx).name.focus_handle(cx);
            name.focus(window, cx);
        }
        let on_enter = popup.clone();
        dialog
            .title(title)
            .w(WIDTH)
            .centered()
            .p_5()
            .border_0()
            .bg(cx.theme().list_hover)
            .entrance(DialogEntrance::FadeSlide)
            .on_ok(move |_, window, cx| {
                on_enter.update(cx, |popup, cx| popup.confirm(window, cx));
                // It closes itself, unless something is missing.
                false
            })
            .child(popup.clone())
    });
}

struct Popup {
    subject: Subject,
    library: Entity<Library>,
    name: Entity<InputState>,
    cover: CoverChange,
    /// Choosing the part of an image to use.
    cropper: Option<Entity<Cropper>>,
    problem: Option<&'static str>,
}

impl Popup {
    fn new(
        subject: Subject,
        library: Entity<Library>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            let name = InputState::new(window, cx)
                .placeholder(t!("Name"))
                .validate(|name, _| name.chars().count() <= MAX_LENGTH);
            match &subject {
                Subject::New(_) => name,
                Subject::Known(playlist) => name.default_value(playlist.name.to_string()),
            }
        });
        cx.subscribe(&name, |_, _, event, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        })
        .detach();
        Self {
            subject,
            library,
            name,
            cover: CoverChange::None,
            cropper: None,
            problem: None,
        }
    }

    /// The name, unless there is none yet.
    fn chosen_name(&self, cx: &App) -> Option<String> {
        let name = self.name.read(cx).value();
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_owned())
    }

    /// Goes one step ahead: from the part of an image, or from everything.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cropper.is_some() {
            self.crop(cx);
        } else {
            self.save(window, cx);
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.chosen_name(cx) else {
            return;
        };
        window.close_dialog(cx);
        let library = self.library.clone();
        let cover = self.cover.clone();
        match self.subject.clone() {
            Subject::New(batch) => batch.gather(&self.library, cx, move |songs, cx| {
                let cover = match cover {
                    CoverChange::Replace(cover) => Some(cover),
                    _ => None,
                };
                library.update(cx, |library, cx| {
                    library.create_playlist(name, songs, cover, cx);
                });
            }),
            Subject::Known(playlist) => library.update(cx, |library, cx| {
                library.rename_playlist(&playlist, name, cx);
                match cover {
                    CoverChange::None => {}
                    CoverChange::Replace(cover) => {
                        library.change_cover(&playlist, Some(cover), cx);
                    }
                    CoverChange::Remove => library.change_cover(&playlist, None, cx),
                }
            }),
        }
    }

    fn choose_cover(&mut self, cx: &mut Context<Self>) {
        let chosen = choose_picture(cx);
        cx.spawn(async move |this, cx| {
            let Some(picture) = chosen.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                match picture {
                    Ok(picture) => {
                        this.cropper = Some(cx.new(|cx| Cropper::square(picture, cx)));
                        this.problem = None;
                    }
                    Err(problem) => this.problem = Some(problem.message()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes the part that was chosen.
    fn crop(&mut self, cx: &mut Context<Self>) {
        let Some(cropper) = &self.cropper else {
            return;
        };
        let (picture, square) = cropper.read(cx).selection();
        let cut = cx.background_spawn(async move { picture.cut_jpeg(square) });
        cx.spawn(async move |this, cx| {
            let cut = cut.await;
            let _ = this.update(cx, |this, cx| {
                this.cropper = None;
                match cut {
                    Ok(cover) => this.cover = CoverChange::Replace(cover),
                    Err(problem) => this.problem = Some(PictureProblem::message(&problem)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The cover as it will be, which can be pressed to choose another.
    fn render_cover(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let radius = theme.radius_lg;
        let empty = Cover {
            urls: &[],
            glyph: Glyph::ListMusic,
            size: COVER_SIZE,
            radius,
        };
        let art: AnyElement = match (&self.cover, &self.subject) {
            (CoverChange::Replace(image), _) => img(image.clone())
                .size(COVER_SIZE)
                .rounded(radius)
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            (CoverChange::None, Subject::Known(playlist)) => {
                artwork(playlist, &playlist.cover, COVER_SIZE, radius, cx).into_any_element()
            }
            _ => cover(empty, cx).into_any_element(),
        };
        let ring = theme.ring;
        Pressable::new("cover")
            .accessibility_label(t!("Choose a cover"))
            .flex_none()
            .size(COVER_SIZE)
            .rounded(radius)
            .cursor_pointer()
            .hover(|style| style.opacity(0.8))
            .focus_visible(move |style| style.border_2().border_color(ring))
            .on_click(cx.listener(|this, _, _, cx| this.choose_cover(cx)))
            .child(art)
    }

    fn has_cover(&self, cx: &App) -> bool {
        match (&self.cover, &self.subject) {
            (CoverChange::Replace(_), _) => true,
            (CoverChange::None, Subject::Known(playlist)) => {
                self.library.read(cx).has_own_cover(playlist)
            }
            _ => false,
        }
    }

    fn render_details(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let has_cover = self.has_cover(cx);
        let choose = if has_cover {
            t!("Change cover")
        } else {
            t!("Choose a cover")
        };
        let buttons = h_flex()
            .gap_2()
            .child(
                Button::new("choose-cover")
                    .secondary()
                    .label(choose)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_cover(cx))),
            )
            .when(has_cover, |this| {
                this.child(
                    Button::new("remove-cover")
                        .ghost()
                        .label(t!("Remove"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cover = match this.subject {
                                Subject::New(_) => CoverChange::None,
                                Subject::Known(_) => CoverChange::Remove,
                            };
                            cx.notify();
                        })),
                )
            });
        let action = match self.subject {
            Subject::New(_) => t!("Create"),
            Subject::Known(_) => t!("Save"),
        };
        v_flex()
            .gap_5()
            .child(
                h_flex().gap_5().child(self.render_cover(cx)).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_3()
                        .child(
                            Input::new(&self.name)
                                .aria_label(t!("Name"))
                                .focus_bordered(false),
                        )
                        .child(buttons),
                ),
            )
            .children(self.problem.map(|problem| {
                let text = div().text_sm().text_color(theme.danger);
                text.child(problem)
            }))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel")
                            .secondary()
                            .label(t!("Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(self.confirm_button(action, self.chosen_name(cx).is_some(), cx)),
            )
            .into_any_element()
    }

    fn render_cropper(&self, cropper: &Entity<Cropper>, cx: &Context<Self>) -> AnyElement {
        v_flex()
            .items_center()
            .gap_4()
            .child(cropper.clone())
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("Drag to move, scroll to zoom.")),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("back")
                            .secondary()
                            .label(t!("Back"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cropper = None;
                                cx.notify();
                            })),
                    )
                    .child(self.confirm_button(t!("Use"), true, cx)),
            )
            .into_any_element()
    }

    fn confirm_button(
        &self,
        label: impl Into<SharedString>,
        ready: bool,
        cx: &Context<Self>,
    ) -> Button {
        Button::new("confirm")
            .primary()
            .label(label)
            .disabled(!ready)
            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx)))
    }
}

impl Render for Popup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let contents = match &self.cropper {
            Some(cropper) => self.render_cropper(cropper, cx),
            None => self.render_details(cx),
        };
        div().pt_2().child(contents)
    }
}
