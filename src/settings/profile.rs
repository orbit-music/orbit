//! The part of the popup about the account: who the person is on Spotify, and signing out.

use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, Hsla, Pixels, SharedString, Window,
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

use super::{
    group::{Group, row},
    picture_dialog,
};
use crate::{
    account::{Account, Status, User},
    local,
    spotify::Error,
    ui::{Warning, avatar, choose_picture, loading_ring},
};

const PICTURE_SIZE: Pixels = px(88.);
/// As in Spotify's own apps.
const MAX_NAME_LENGTH: usize = 32;
pub const NOT_SAVED: &str = text!("Couldn't save the change. Try again later.");

pub struct Profile {
    account: Entity<Account>,
    /// The name on Spotify, which is in the field unless the person is changing it.
    saved_name: SharedString,
    name: Entity<InputState>,
    /// Whether the picture is about to go. Nothing changes on Spotify until it is saved.
    removing_picture: bool,
    saving: bool,
    problem: Option<SharedString>,
    /// Gets it back from the popup for the picture. Otherwise a section on the left would, and look
    /// as if it were chosen.
    focus: FocusHandle,
}

impl Profile {
    pub fn new(account: Entity<Account>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("Name"))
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
            removing_picture: false,
            saving: false,
            problem: None,
            focus: cx.focus_handle(),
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

    /// Undoes everything that was not saved.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_name(window, cx);
        self.set_removing(false, cx);
    }

    fn set_removing(&mut self, removing: bool, cx: &mut Context<Self>) {
        self.removing_picture = removing;
        self.problem = None;
        cx.notify();
    }

    fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = choose_picture(cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(picture) = chosen.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| match picture {
                Ok(picture) => {
                    this.set_removing(false, cx);
                    this.focus.focus(window, cx);
                    let account = this.account.clone();
                    picture_dialog::open(picture, account, cx.weak_entity(), window, cx);
                }
                Err(problem) => this.fail(problem.message(), cx),
            });
        })
        .detach();
    }

    /// Saves everything that was changed. Finishes even if the popup is closed meanwhile.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.new_name(cx);
        let removing = self.removing_picture;
        if self.saving || (name.is_none() && !removing) {
            return;
        }
        if name.as_ref().is_some_and(|name| name.is_empty()) {
            self.fail(t!("Enter a name."), cx);
            return;
        }
        self.saving = true;
        self.problem = None;
        cx.notify();

        let account = self.account.clone();
        cx.spawn(async move |this, cx| {
            let saved = async {
                if let Some(name) = name {
                    let saved = account.update(cx, |account, cx| account.set_name(name, cx));
                    saved.await?;
                }
                if removing {
                    let saved = account.update(cx, |account, cx| account.set_picture(None, cx));
                    saved.await?;
                }
                Ok::<_, Error>(())
            }
            .await;
            if let Err(error) = &saved {
                log::error!("Could not change the Spotify profile: {error}");
            }
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match saved {
                    Ok(()) => this.set_removing(false, cx),
                    Err(_) => this.fail(NOT_SAVED, cx),
                }
            });
        })
        .detach();
    }

    pub fn fail(&mut self, problem: &'static str, cx: &mut Context<Self>) {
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

    fn render_profile(&self, user: &User, window: &Window, cx: &Context<Self>) -> AnyElement {
        let editing = self.name.read(cx).focus_handle(cx).is_focused(window);
        let removing = self.removing_picture;
        let picture = user.picture.as_ref().filter(|_| !removing);
        let changed = removing || self.new_name(cx).is_some();
        let note = if changed {
            if local::is_chosen(cx) {
                t!("Only you will see this, on this computer.")
            } else {
                t!("Everyone on Spotify will see this.")
            }
        } else if user.premium {
            t!("Spotify Premium")
        } else {
            t!("Spotify Free")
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
                            .aria_label(t!("Name"))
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
        let sign_out = Button::new("sign-out")
            .danger()
            .label(t!("Sign out"))
            .on_click(move |_, window, cx| {
                let account = account.clone();
                Warning {
                    title: t!("Sign out of Spotify?").into(),
                    detail: t!(
                        "The music stops, and you'll need to sign in again to see your library."
                    )
                    .into(),
                    action: t!("Sign out"),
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
                t!("Sign out"),
                t!("Forgets your login on this computer"),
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
                    .label(t!("Open again"))
                    .on_click(cx.listener(|this, _, _, cx| this.account.read(cx).reopen_page(cx))),
            )
            .child(
                Button::new("cancel-sign-in")
                    .secondary()
                    .label(t!("Cancel"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        Self::sign_out(&this.account, window, cx);
                    })),
            );
        Group::untitled()
            .child(row(
                t!("Signing in…"),
                t!("Finish in your browser"),
                buttons,
                cx,
            ))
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
                .label(if self.saving {
                    t!("Saving…")
                } else {
                    t!("Save")
                })
                .when(self.saving, |this| {
                    let color = cx.theme().primary_foreground;
                    this.icon(loading_ring("saving", color, cx)).loading(true)
                })
                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            Button::new("cancel")
                .ghost()
                .label(t!("Cancel"))
                .disabled(self.saving)
                .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
        ]
    }

    fn picture_buttons(&self, user: &User, cx: &Context<Self>) -> Vec<Button> {
        let mut buttons = vec![
            Button::new("choose-picture")
                .secondary()
                .label(t!("Change picture"))
                .on_click(cx.listener(|this, _, window, cx| this.choose_picture(window, cx))),
        ];
        if user.picture.is_some() {
            buttons.push(
                Button::new("remove-picture")
                    .ghost()
                    .label(t!("Remove"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_removing(true, cx);
                    })),
            );
        }
        buttons
    }
}

impl Render for Profile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let contents = match self.account.read(cx).status() {
            Status::SignedIn(user) => self.render_profile(user, window, cx),
            Status::SigningIn { .. } => self.render_signing_in(cx),
            _ => div()
                // In line with the groups of the other sections.
                .px(px(4.))
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(t!("Sign in with Spotify to change your profile."))
                .into_any_element(),
        };
        div().track_focus(&self.focus).child(contents)
    }
}
