//! Who is signed in, remembered between launches.

mod new_picture;
mod storage;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{App, AsyncApp, Context, Entity, Image, SharedString, Task, WeakEntity};

use crate::{
    library::Library,
    player::Playback,
    spotify::{self, Connection, Error, Login, ProfileEditor, SignIn},
    ui::picture,
};

pub use new_picture::{MIN_SIZE as MIN_PICTURE_SIZE, NewPicture, PictureProblem, Square};

/// A connection lost sooner than this is not restored by itself, which could go on forever.
const STABLE_AFTER: Duration = Duration::from_secs(30);

pub struct Account {
    status: Status,
    /// Gets to play music for as long as someone is signed in.
    playback: Entity<Playback>,
    /// Shows what the person saved, until they sign out.
    library: Entity<Library>,
    /// The sign-in or connection under way. Replacing it cancels it.
    task: Task<()>,
}

pub enum Status {
    /// Looking for a saved login.
    Loading,
    Connecting,
    SignedOut {
        /// Why the last attempt did not work out.
        problem: Option<SharedString>,
    },
    /// Waiting for the person to finish on this page in the browser.
    SigningIn {
        page: SharedString,
    },
    /// There is a saved login, but Spotify could not be used just now.
    Unavailable,
    SignedIn(User),
}

pub struct User {
    pub name: SharedString,
    pub picture: Option<Arc<Image>>,
    /// Without it, Spotify does not allow playing music here.
    pub premium: bool,
    editor: ProfileEditor,
}

impl User {
    /// How the person is shown, as opposed to other names on the screen.
    pub fn handle(&self) -> SharedString {
        format!("@{}", self.name).into()
    }
}

impl Account {
    /// Starts out by restoring the saved login, if there is one.
    pub fn new(
        playback: Entity<Playback>,
        library: Entity<Library>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            status: Status::Loading,
            playback,
            library,
            task: Task::ready(()),
        };
        this.restore(cx);
        this
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Connects with the saved login.
    pub fn restore(&mut self, cx: &mut Context<Self>) {
        self.set_status(Status::Loading, cx);
        let saved = storage::load(cx);
        self.task = cx.spawn(async move |this, cx| match saved.await {
            Ok(Some(login)) => {
                let _ = this.update(cx, |this, cx| this.set_status(Status::Connecting, cx));
                connect(this, login, cx).await;
            }
            Ok(None) => {
                let _ = this.update(cx, |this, cx| this.set_signed_out(None, cx));
            }
            Err(error) => {
                log::error!("Could not read the saved Spotify login: {error}");
                let _ = this.update(cx, |this, cx| this.set_status(Status::Unavailable, cx));
            }
        });
    }

    /// Opens Spotify in the browser and waits for the person to come back.
    pub fn sign_in(&mut self, cx: &mut Context<Self>) {
        self.task = cx.spawn(async move |this, cx| {
            let sign_in = match SignIn::begin().await {
                Ok(sign_in) => sign_in,
                Err(error) => {
                    log::error!("Could not start signing in: {error}");
                    let problem = Some("Couldn't start sign-in");
                    let _ = this.update(cx, |this, cx| this.set_signed_out(problem, cx));
                    return;
                }
            };
            let page = SharedString::from(sign_in.page().to_owned());
            let _ = this.update(cx, |this, cx| {
                cx.open_url(&page);
                this.set_status(Status::SigningIn { page }, cx);
            });
            let login = sign_in.finish().await;
            // Comes back to the front, since the browser is there now.
            cx.update(|cx| cx.activate(true));
            match login {
                Ok(login) => {
                    let _ = this.update(cx, |this, cx| this.set_status(Status::Connecting, cx));
                    connect(this, login, cx).await;
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| this.fail(error, cx));
                }
            }
        });
    }

    /// Opens the sign-in page again, in case the tab was closed.
    pub fn reopen_page(&self, cx: &App) {
        if let Status::SigningIn { page } = &self.status {
            cx.open_url(page);
        }
    }

    /// Changes the name on the person's Spotify profile. What they sign in with stays the same.
    pub fn set_name(&self, name: SharedString, cx: &mut Context<Self>) -> Task<Result<(), Error>> {
        let Status::SignedIn(user) = &self.status else {
            return Task::ready(Err(Error::Unavailable("nobody is signed in".into())));
        };
        let editor = user.editor.clone();
        cx.spawn(async move |this, cx| {
            editor.set_name(name.to_string()).await?;
            let _ = this.update(cx, |this, cx| {
                if let Status::SignedIn(user) = &mut this.status {
                    user.name = name;
                    cx.notify();
                }
            });
            Ok(())
        })
    }

    /// Changes the picture on the person's Spotify profile, or removes it.
    pub fn set_picture(
        &self,
        picture: Option<Arc<Image>>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Error>> {
        let Status::SignedIn(user) = &self.status else {
            return Task::ready(Err(Error::Unavailable("nobody is signed in".into())));
        };
        let editor = user.editor.clone();
        cx.spawn(async move |this, cx| {
            match &picture {
                Some(image) => {
                    let content_type = image.format.mime_type();
                    editor
                        .set_picture(image.bytes.clone(), content_type)
                        .await?;
                }
                None => editor.remove_picture().await?,
            }
            let _ = this.update(cx, |this, cx| {
                if let Status::SignedIn(user) = &mut this.status {
                    user.picture = picture;
                    cx.notify();
                }
            });
            Ok(())
        })
    }

    /// Forgets the login. Also cancels a sign-in under way.
    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.forget(None, cx);
    }

    fn fail(&mut self, error: Error, cx: &mut Context<Self>) {
        log::error!("Spotify: {error}");
        match error {
            Error::Declined => self.set_signed_out(Some("Sign-in was cancelled"), cx),
            Error::TimedOut => self.set_signed_out(Some("Sign-in timed out"), cx),
            Error::LoginExpired => self.forget(Some("Please sign in again"), cx),
            Error::NeedsPremium => self.forget(Some("Needs Spotify Premium"), cx),
            // Not the login's fault, so it stays saved.
            Error::Unavailable(_) => self.set_status(Status::Unavailable, cx),
        }
    }

    fn forget(&mut self, problem: Option<&'static str>, cx: &mut Context<Self>) {
        self.set_signed_out(problem, cx);
        let deleted = storage::delete(cx);
        self.task = cx.spawn(async move |_, _| {
            if let Err(error) = deleted.await {
                log::error!("Could not delete the saved Spotify login: {error}");
            }
        });
    }

    fn set_signed_out(&mut self, problem: Option<&'static str>, cx: &mut Context<Self>) {
        self.library.update(cx, Library::clear);
        let problem = problem.map(SharedString::from);
        self.set_status(Status::SignedOut { problem }, cx);
    }

    /// The music stops with the connection, so any other status takes the player away.
    fn set_status(&mut self, status: Status, cx: &mut Context<Self>) {
        if !matches!(status, Status::SignedIn(_)) {
            self.playback.update(cx, Playback::disconnect);
        }
        let connecting = matches!(status, Status::Loading | Status::Connecting);
        self.library
            .update(cx, |library, cx| library.set_connecting(connecting, cx));
        self.playback
            .update(cx, |playback, cx| playback.set_connecting(connecting, cx));
        self.status = status;
        cx.notify();
    }
}

/// Signs in with `login`, saves it, and stays until the connection is over.
async fn connect(this: WeakEntity<Account>, login: Login, cx: &mut AsyncApp) {
    let Ok((sound, volume)) = this.read_with(cx, |this, cx| {
        let playback = this.playback.read(cx);
        (playback.sound(), playback.audible_volume())
    }) else {
        return;
    };
    let connection = match spotify::connect(login.clone(), sound, volume).await {
        Ok(connection) => connection,
        Err(error) => {
            let _ = this.update(cx, |this, cx| this.fail(error, cx));
            return;
        }
    };
    let Connection {
        login: lasting,
        profile,
        profile_editor,
        library,
        playback: player,
        closed,
    } = connection;

    if lasting != login {
        let saved = cx.update(|cx| storage::save(&lasting, cx));
        if let Err(error) = saved.await {
            log::error!("Could not save the Spotify login: {error}");
        }
    }
    let _ = this.update(cx, |this, cx| {
        if let Some((player, _)) = &player {
            // It may have changed while connecting.
            player.set_sound(this.playback.read(cx).sound());
        }
        let user = User {
            name: profile.name.into(),
            picture: profile.picture.and_then(picture),
            premium: player.is_some(),
            editor: profile_editor,
        };
        this.set_status(Status::SignedIn(user), cx);
        this.library
            .update(cx, |this, cx| this.connect(library, cx));
        this.playback.update(cx, |playback, cx| match player {
            Some((player, events)) => playback.connect(player, events, cx),
            None => playback.require_premium(cx),
        });
    });

    let connected = Instant::now();
    let _ = closed.await;
    log::warn!("The connection to Spotify was lost");
    let _ = this.update(cx, |this, cx| {
        if connected.elapsed() > STABLE_AFTER {
            this.restore(cx);
        } else {
            this.set_status(Status::Unavailable, cx);
        }
    });
}
