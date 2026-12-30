//! The part of the popup about the account: who the person is on Spotify, and signing out.

use gpui_kit::{
    AnyElement, App, Context, Entity, Focusable, Hsla, Pixels, SharedString, Window,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    div,
    prelude::*,
    px,
};

use super::group::{Group, row};
use crate::{
    account::{Account, Status, User},
    local,
    ui::{Cropper, PictureProblem, Warning, avatar, choose_picture, loading_ring},
};

const PICTURE_SIZE: Pixels = px(88.);
/// As in Spotify's own apps.
const MAX_NAME_LENGTH: usize = 32;

pub struct Profile {
    account: Entity<Account>,
    /// The name on Spotify, which is in the field unless the person is changing it.
    saved_name: SharedString,
    name: Entity<InputState>,
    /// What the picture is about to become. Nothing changes on Spotify until it is saved.
    new_picture: Option<PictureChange>,
    saving: bool,
    problem: Option<SharedString>,
}

#[derive(Clone)]
enum PictureChange {
    Replace(Entity<Cropper>),
    Remove,
}

impl Profile {
    pub fn new(account: Entity<Account>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Name")
                .validate(|name, _| name.chars().count() <= MAX_NAME_LENGTH)
        });
        cx.subscribe(&name, |this, _, event, cx| {
            if let InputEvent::Change = event {
                this.problem = None;
                cx.notify();
            }
        })
        .detach();
        cx.observe_in(&account, window, |this, _, window, cx| {
            this.show_saved_name(window, cx);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            account,
            saved_name: "".into(),
            name,
            new_picture: None,
            saving: false,
            problem: None,
        };
        this.show_saved_name(window, cx);
        this
    }

    /// Puts the name in the field again if it became another one on Spotify.
    fn show_saved_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = match self.account.read(cx).status() {
            Status::SignedIn(user) => user.name.clone(),
            _ => return,
        };
        if name != self.saved_name {
            self.saved_name = name;
            self.reset_name(window, cx);
        }
    }

    fn reset_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.saved_name.clone();
        self.name
            .update(cx, |input, cx| input.set_value(name, window, cx));
    }

    /// The name in the field, if it is not the one on Spotify.
    fn new_name(&self, cx: &App) -> Option<SharedString> {
        let name = self.name.read(cx).value();
        let name = name.trim();
        (name != self.saved_name.trim()).then(|| SharedString::from(name.to_owned()))
    }

    fn set_new_picture(&mut self, change: Option<PictureChange>, cx: &mut Context<Self>) {
        self.new_picture = change;
        self.problem = None;
        cx.notify();
    }

    /// Goes one step back: from choosing a part of a picture, or from everything else changed.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.new_picture, Some(PictureChange::Replace(_))) {
            self.reset_name(window, cx);
        }
        self.set_new_picture(None, cx);
    }

    fn choose_picture(&mut self, cx: &mut Context<Self>) {
        let chosen = choose_picture(cx);
        cx.spawn(async move |this, cx| {
            let Some(picture) = chosen.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| match picture {
                Ok(picture) => {
                    let cropper = cx.new(|cx| Cropper::round(picture, cx));
                    this.set_new_picture(Some(PictureChange::Replace(cropper)), cx);
                }
                Err(problem) => this.fail(PictureProblem::message(&problem), cx),
            });
        })
        .detach();
    }

    /// Saves everything that was changed. Finishes even if the popup is closed meanwhile.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.new_name(cx);
        if self.saving || (name.is_none() && self.new_picture.is_none()) {
            return;
        }
        if name.as_ref().is_some_and(|name| name.is_empty()) {
            self.fail("Enter a name.", cx);
            return;
        }
        let picture = self.new_picture.as_ref().map(|change| match change {
            PictureChange::Replace(cropper) => Some(cropper.read(cx).selection()),
            PictureChange::Remove => None,
        });
        self.saving = true;
        self.problem = None;
        cx.notify();

        let account = self.account.clone();
        cx.spawn(async move |this, cx| {
            let saved = async {
                if let Some(name) = name {
                    let saved = account.update(cx, |account, cx| account.set_name(name, cx));
                    saved.await.map_err(|error| error.to_string())?;
                }
                if let Some(selection) = picture {
                    let picture = match selection {
                        Some((picture, square)) => {
                            let cut = cx
                                .background_executor()
                                .spawn(async move { picture.cut(square) });
                            Some(cut.await.map_err(|problem| problem.message().to_owned())?)
                        }
                        None => None,
                    };
                    let saved = account.update(cx, |account, cx| account.set_picture(picture, cx));
                    saved.await.map_err(|error| error.to_string())?;
                }
                Ok::<_, String>(())
            }
            .await;
            if let Err(error) = &saved {
                log::error!("Could not change the Spotify profile: {error}");
            }
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match saved {
                    Ok(()) => this.set_new_picture(None, cx),
                    Err(_) => this.fail("Couldn't save the change. Try again later.", cx),
                }
            });
        })
        .detach();
    }

    fn fail(&mut self, problem: &'static str, cx: &mut Context<Self>) {
        self.problem = Some(problem.into());
        cx.notify();
    }

    /// The problem, if there is one, or else `usual`.
    fn note(&self, usual: &'static str, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (text, color): (SharedString, Hsla) = match &self.problem {
            Some(problem) => (problem.clone(), theme.danger),
            None => (usual.into(), theme.muted_foreground),
        };
        div().text_sm().text_color(color).child(text)
    }

    fn render_cropper(&self, cropper: &Entity<Cropper>, cx: &Context<Self>) -> AnyElement {
        v_flex()
            .items_center()
            .gap_4()
            .child(cropper.clone())
            .child(self.note("Drag to move, scroll to zoom.", cx))
            .child(h_flex().gap_2().children(self.save_or_cancel(cx)))
            .into_any_element()
    }

    fn render_profile(&self, user: &User, window: &Window, cx: &Context<Self>) -> AnyElement {
        let editing = self.name.read(cx).focus_handle(cx).is_focused(window);
        let removing = matches!(self.new_picture, Some(PictureChange::Remove));
        let picture = user.picture.as_ref().filter(|_| !removing);
        let changed = removing || self.new_name(cx).is_some();
        let note = if changed {
            if local::is_chosen(cx) {
                "Only you will see this, on this computer."
            } else {
                "Everyone on Spotify will see this."
            }
        } else if user.premium {
            "Spotify Premium"
        } else {
            "Spotify Free"
        };
        let buttons = if changed {
            self.save_or_cancel(cx)
        } else {
            self.picture_buttons(user, cx)
        };
        let person = h_flex()
            .gap_5()
            .child(avatar(&user.name, picture, PICTURE_SIZE, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(
                        Input::new(&self.name)
                            .aria_label("Name")
                            .prefix(div().text_color(cx.theme().muted_foreground).child("@"))
                            .disabled(self.saving)
                            .focus_bordered(false)
                            .when(editing, |this| {
                                this.border_color(cx.theme().foreground.opacity(0.4))
                            }),
                    )
                    .child(self.note(note, cx))
                    .child(h_flex().mt_1().gap_2().children(buttons)),
            );
        let account = self.account.clone();
        let sign_out =
            Button::new("sign-out")
                .danger()
                .label("Sign out")
                .on_click(move |_, window, cx| {
                    let account = account.clone();
                    Warning {
                        title: "Sign out of Spotify?".into(),
                        detail:
                            "The music stops, and you'll need to sign in again to see your library."
                                .into(),
                        action: "Sign out",
                        harmful: true,
                    }
                    .open(window, cx, move |window, cx| {
                        Self::sign_out(&account, window, cx);
                    });
                });
        v_flex()
            .gap_8()
            .child(person)
            .child(Group::untitled().child(row(
                "Sign out",
                "Forgets your login on this computer",
                sign_out,
                cx,
            )))
            .into_any_element()
    }

    /// For while the person is on Spotify's page in the browser.
    fn render_signing_in(&self, cx: &Context<Self>) -> AnyElement {
        let buttons = h_flex()
            .gap_2()
            .child(
                Button::new("reopen-page")
                    .secondary()
                    .label("Open again")
                    .on_click(cx.listener(|this, _, _, cx| this.account.read(cx).reopen_page(cx))),
            )
            .child(
                Button::new("cancel-sign-in")
                    .secondary()
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, window, cx| {
                        Self::sign_out(&this.account, window, cx);
                    })),
            );
        Group::untitled()
            .child(row("Signing in…", "Finish in your browser", buttons, cx))
            .into_any_element()
    }

    /// Also cancels a sign-in under way.
    fn sign_out(account: &Entity<Account>, window: &mut Window, cx: &mut App) {
        window.close_dialog(cx);
        account.update(cx, Account::sign_out);
    }

    fn save_or_cancel(&self, cx: &Context<Self>) -> Vec<Button> {
        vec![
            Button::new("save")
                .primary()
                .label(if self.saving { "Saving…" } else { "Save" })
                .when(self.saving, |this| {
                    let color = cx.theme().primary_foreground;
                    this.icon(loading_ring("saving", color, cx)).loading(true)
                })
                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            Button::new("cancel")
                .ghost()
                .label("Cancel")
                .disabled(self.saving)
                .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
        ]
    }

    fn picture_buttons(&self, user: &User, cx: &Context<Self>) -> Vec<Button> {
        let mut buttons = vec![
            Button::new("choose-picture")
                .secondary()
                .label("Change picture")
                .on_click(cx.listener(|this, _, _, cx| this.choose_picture(cx))),
        ];
        if user.picture.is_some() {
            buttons.push(
                Button::new("remove-picture")
                    .ghost()
                    .label("Remove")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_new_picture(Some(PictureChange::Remove), cx);
                    })),
            );
        }
        buttons
    }
}

impl Render for Profile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match (self.account.read(cx).status(), &self.new_picture) {
            (Status::SignedIn(_), Some(PictureChange::Replace(cropper))) => {
                self.render_cropper(cropper, cx)
            }
            (Status::SignedIn(user), _) => self.render_profile(user, window, cx),
            (Status::SigningIn { .. }, _) => self.render_signing_in(cx),
            _ => div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Sign in with Spotify to change your profile.")
                .into_any_element(),
        }
    }
}
