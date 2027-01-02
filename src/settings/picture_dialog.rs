//! Asks which part of an image becomes the profile picture. Lies on top of the settings.

use gpui_kit::{
    App, Context, Entity, FocusHandle, Pixels, SharedString, WeakEntity, Window,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::{DialogEntrance, DialogId},
        h_flex, v_flex,
    },
    div,
    prelude::*,
    px,
};

use super::profile::{NOT_SAVED, Profile};
use crate::{
    account::Account,
    language::translate,
    ui::{Cropper, NewPicture, dim_behind, loading_ring},
};

const WIDTH: Pixels = px(380.);

pub fn open(
    picture: NewPicture,
    account: Entity<Account>,
    profile: WeakEntity<Profile>,
    window: &mut Window,
    cx: &mut App,
) {
    let popup = cx.new(|cx| Popup {
        account,
        profile,
        cropper: cx.new(|cx| Cropper::round(picture, cx)),
        id: None,
        focus: cx.focus_handle(),
        saving: false,
        problem: None,
    });
    let shown = popup.clone();
    let id = window.open_dialog(cx, move |dialog, _, cx| {
        let on_enter = shown.clone();
        dialog
            .title(t!("Crop picture"))
            .w(WIDTH)
            .centered()
            .p_5()
            .border_0()
            .bg(cx.theme().list_hover)
            .shadow(dim_behind())
            .entrance(DialogEntrance::FadeSlide)
            .on_ok(move |_, window, cx| {
                on_enter.update(cx, |popup, cx| popup.save(window, cx));
                // It closes itself once the picture is saved.
                false
            })
            .child(shown.clone())
    });
    popup.update(cx, |popup, cx| {
        popup.id = Some(id);
        popup.focus.focus(window, cx);
    });
}

struct Popup {
    account: Entity<Account>,
    /// Tells the problem if this one is closed by then.
    profile: WeakEntity<Profile>,
    cropper: Entity<Cropper>,
    id: Option<DialogId>,
    /// Has it at first, so that the slider is not marked as if someone had chosen it.
    focus: FocusHandle,
    saving: bool,
    problem: Option<SharedString>,
}

impl Popup {
    /// Cuts the chosen part out and saves it. Finishes even if the popup is closed meanwhile.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.filter(|_| !self.saving) else {
            return;
        };
        self.saving = true;
        self.problem = None;
        cx.notify();

        let (picture, square) = self.cropper.read(cx).selection();
        let cut = cx.background_spawn(async move { picture.cut(square) });
        let (account, profile) = (self.account.clone(), self.profile.clone());
        cx.spawn_in(window, async move |this, cx| {
            let saved = async {
                let picture = cut.await.map_err(|problem| problem.message().to_owned())?;
                let saved =
                    account.update(cx, |account, cx| account.set_picture(Some(picture), cx));
                saved.await.map_err(|error| error.to_string())
            }
            .await;
            if let Err(error) = &saved {
                log::error!("Could not change the picture on Spotify: {error}");
            }
            let _ = cx.update(|window, cx| match saved {
                Ok(()) => window.close_dialog_by_id(id, cx),
                Err(_) if window.active_dialog(cx) == Some(id) => {
                    let _ = this.update(cx, |this, cx| {
                        this.saving = false;
                        this.problem = Some(translate(NOT_SAVED).into());
                        cx.notify();
                    });
                }
                Err(_) => {
                    let _ = profile.update(cx, |profile, cx| profile.fail(NOT_SAVED, cx));
                }
            });
        })
        .detach();
    }
}

impl Render for Popup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (note, color) = match &self.problem {
            Some(problem) => (problem.clone(), theme.danger),
            None => (
                t!("Drag to move, scroll to zoom.").into(),
                theme.muted_foreground,
            ),
        };
        let cancel = Button::new("cancel")
            .secondary()
            .label(t!("Cancel"))
            .disabled(self.saving)
            .on_click(|_, window, cx| window.close_dialog(cx));
        let save = Button::new("save")
            .primary()
            .label(if self.saving {
                t!("Saving…")
            } else {
                t!("Save")
            })
            .when(self.saving, |this| {
                let color = theme.primary_foreground;
                this.icon(loading_ring("saving", color, cx)).loading(true)
            })
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        v_flex()
            .track_focus(&self.focus)
            .pt_2()
            .items_center()
            .gap_4()
            .child(self.cropper.clone())
            .child(div().text_sm().text_color(color).child(note))
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(cancel)
                    .child(save),
            )
    }
}
