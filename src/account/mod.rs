//! Who is signed in, remembered between launches.

mod setup;
mod storage;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{App, AsyncApp, Context, Entity, Image, SharedString, Task, WeakEntity};

pub use setup::Setup;

use crate::{
    library::{Library, say},
    local::{self, Local, Picture},
    player::Playback,
    search::forget_recent,
    settings,
    spotify::{
        self, Connection, Error, Events, Login, MusicSource, Obstacle, Player, ProfileEditor,
        SignIn, YouTubePlayers,
    },
    ui::picture,
};

/// A connection lost sooner than this is not restored at once, which could go on forever.
const STABLE_AFTER: Duration = Duration::from_secs(30);
/// Spotify closes connections now and then. This many attempts to get another one can fail before
/// the person hears about it.
const QUIET_ATTEMPTS: usize = 3;
/// How long to wait before trying to reach Spotify again. It stays with the last one.
const TRY_AGAIN_AFTER: [u64; 5] = [5, 10, 20, 40, 60];

pub struct Account {
    status: Status,
    /// Gets to play music for as long as someone is signed in.
    playback: Entity<Playback>,
    /// Shows what the person saved, until they sign out.
    library: Entity<Library>,
    /// The sign-in or connection under way. Replacing it cancels it.
    task: Task<()>,
    /// How often Spotify could not be reached in a row.
    attempts: usize,
    /// Where the person wants music from, if they chose.
    chosen_source: Option<MusicSource>,
    /// A change of the source under way.
    switch: Task<()>,
    /// Changes from here are on their way to Spotify.
    sending: Option<Task<()>>,
    setup: Setup,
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
    source: MusicSource,
    youtube: YouTubePlayers,
    editor: ProfileEditor,
    /// The name and picture on Spotify, if others are shown here.
    on_spotify: (SharedString, Option<Arc<Image>>),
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
        chosen_source: Option<MusicSource>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            status: Status::Loading,
            playback,
            library,
            task: Task::ready(()),
            attempts: 0,
            chosen_source,
            switch: Task::ready(()),
            sending: None,
            setup: Setup::default(),
        };
        this.restore(cx);
        this
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Where music comes from.
    pub fn source(&self) -> MusicSource {
        match &self.status {
            Status::SignedIn(user) => user.source,
            _ => MusicSource::chosen_or_best(self.chosen_source, true),
        }
    }

    /// Why music cannot play although someone is signed in.
    pub fn obstacle(&self, cx: &App) -> Option<Obstacle> {
        self.playback.read(cx).obstacle()
    }

    /// Whether the song with this ID on Spotify is liked.
    pub fn likes(&self, id: &str, cx: &App) -> bool {
        let uri = format!("spotify:track:{id}");
        self.library.read(cx).is_liked(&uri) == Some(true)
    }

    /// Changes where music comes from, which stops what is playing.
    pub fn choose_source(&mut self, chosen: Option<MusicSource>, cx: &mut Context<Self>) {
        if self.chosen_source != chosen {
            self.chosen_source = chosen;
            self.follow_source(cx);
            cx.notify();
        }
    }

    fn follow_source(&mut self, cx: &mut Context<Self>) {
        let Status::SignedIn(user) = &mut self.status else {
            return;
        };
        let source = MusicSource::chosen_or_best(self.chosen_source, user.premium);
        if user.source == source {
            return;
        }
        user.source = source;
        if user.premium {
            // Spotify's player lives and dies with the connection.
            self.restore(cx);
            return;
        }
        self.switch = match source {
            MusicSource::Spotify => {
                self.playback.update(cx, |playback, cx| {
                    playback.obstruct(Obstacle::NeedsPremium, cx);
                });
                Task::ready(())
            }
            MusicSource::YouTube => {
                let volume = self.playback.read(cx).audible_volume();
                let opened = user.youtube.clone().open(volume);
                cx.spawn(async move |this, cx| match opened.await {
                    Ok(player) => {
                        let _ = this.update(cx, |this, cx| this.set_player(player, cx));
                    }
                    Err(error) => log::error!("Could not play from YouTube: {error}"),
                })
            }
        };
    }

    fn set_player(&mut self, player: Result<(Player, Events), Obstacle>, cx: &mut Context<Self>) {
        self.playback.update(cx, |playback, cx| match player {
            Ok((player, events)) => playback.connect(player, events, cx),
            Err(obstacle) => playback.obstruct(obstacle, cx),
        });
        cx.notify();
        // The player only says what is on the cover of a song once that plays.
        if let Some(uri) = self.playback.read(cx).missing_cover() {
            let cover = self
                .library
                .update(cx, |library, cx| library.cover(uri.to_string(), cx));
            cx.spawn(async move |this, cx| {
                if let Some(image) = cover.await {
                    let _ = this.update(cx, |this, cx| {
                        this.playback
                            .update(cx, |playback, cx| playback.show_cover(&uri, image, cx));
                    });
                }
            })
            .detach();
        }
    }

    /// Plays with yt-dlp now that it is there.
    fn look_for_downloader(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let volume = self.playback.read(cx).audible_volume();
        let Status::SignedIn(user) = &self.status else {
            return Task::ready(());
        };
        if self.obstacle(cx) != Some(Obstacle::NeedsDownloader) {
            return Task::ready(());
        }
        let opened = user.youtube.clone().open(volume);
        cx.spawn(async move |this, cx| match opened.await {
            Ok(player) => {
                let _ = this.update(cx, |this, cx| {
                    // The person may have chosen something else meanwhile.
                    if this.obstacle(cx) == Some(Obstacle::NeedsDownloader) {
                        this.set_player(player, cx);
                    }
                });
            }
            Err(error) => log::error!("Could not play from YouTube: {error}"),
        })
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
                let _ = this.update(cx, |this, cx| this.lose_touch(cx));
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
                    let problem = Some(t!("Sign-in failed"));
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
    pub fn set_name(
        &mut self,
        name: SharedString,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Error>> {
        let Status::SignedIn(user) = &self.status else {
            return Task::ready(Err(Error::Unavailable("nobody is signed in".into())));
        };
        if local::is_chosen(cx) {
            let saved = local::change(cx, |local| local.name = Some(name.to_string()));
            if saved.is_ok()
                && let Status::SignedIn(user) = &mut self.status
            {
                user.name = name;
                cx.notify();
            }
            return Task::ready(saved);
        }
        let editor = user.editor.clone();
        Self::tell_name(editor, name, cx)
    }

    fn tell_name(
        editor: ProfileEditor,
        name: SharedString,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Error>> {
        cx.spawn(async move |this, cx| {
            editor.set_name(name.to_string()).await?;
            let _ = this.update(cx, |this, cx| {
                told(cx, |local| local.name = None);
                if let Status::SignedIn(user) = &mut this.status {
                    user.on_spotify.0 = name.clone();
                    user.name = name;
                    cx.notify();
                }
            });
            Ok(())
        })
    }

    /// Changes the picture on the person's Spotify profile, or removes it.
    pub fn set_picture(
        &mut self,
        picture: Option<Arc<Image>>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Error>> {
        let Status::SignedIn(user) = &self.status else {
            return Task::ready(Err(Error::Unavailable("nobody is signed in".into())));
        };
        if local::is_chosen(cx) {
            let kept = match &picture {
                Some(image) => local::save_image(&image.bytes).map(Picture::Chosen),
                None => Ok(Picture::None),
            };
            let saved = kept.and_then(|kept| local::change(cx, |local| local.picture = Some(kept)));
            if saved.is_ok()
                && let Status::SignedIn(user) = &mut self.status
            {
                user.picture = picture;
                cx.notify();
            }
            return Task::ready(saved);
        }
        let editor = user.editor.clone();
        Self::tell_picture(editor, picture, cx)
    }

    fn tell_picture(
        editor: ProfileEditor,
        picture: Option<Arc<Image>>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Error>> {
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
                told(cx, |local| local.picture = None);
                if let Status::SignedIn(user) = &mut this.status {
                    user.on_spotify.1.clone_from(&picture);
                    user.picture = picture;
                    cx.notify();
                }
            });
            Ok(())
        })
    }

    pub fn is_sending(&self) -> bool {
        self.sending.is_some()
    }

    /// Sends every change that is only here to Spotify. What does not work stays here.
    pub fn send_local(&mut self, cx: &mut Context<Self>) {
        let Status::SignedIn(user) = &self.status else {
            return;
        };
        if self.is_sending() {
            return;
        }
        let editor = user.editor.clone();
        let library = self.library.update(cx, Library::send_local);
        self.sending = Some(cx.spawn(async move |this, cx| {
            library.await;
            let told = this.update(cx, |_, cx| {
                let local = local::get(cx);
                let name = local.name.clone();
                let shown = match &local.picture {
                    Some(Picture::Chosen(address)) => {
                        let image = local::read_image(address).ok().and_then(picture);
                        image.map(Some)
                    }
                    Some(Picture::None) => Some(None),
                    None => None,
                };
                let name = name.map(|name| Self::tell_name(editor.clone(), name.into(), cx));
                let shown = shown.map(|shown| Self::tell_picture(editor, shown, cx));
                [name, shown]
            });
            for told in told.into_iter().flatten().flatten() {
                if let Err(error) = told.await {
                    log::error!("Could not change the Spotify profile: {error}");
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.sending = None;
                let text = match local::get(cx).count() {
                    0 => t!("Everything is on Spotify now").to_owned(),
                    1 => t!("Couldn't send one change. Try again.").to_owned(),
                    count => t!("Couldn't send {count} changes. Try again.", count),
                };
                this.library.update(cx, |_, cx| say(text, cx));
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Goes back to what is on Spotify, and forgets every change that is only here.
    pub fn forget_local(&mut self, cx: &mut Context<Self>) {
        let forgotten = self.library.update(cx, Library::forget_local);
        if let Err(error) = forgotten {
            log::error!("Could not forget the changes on this computer: {error}");
            return;
        }
        if let Status::SignedIn(user) = &mut self.status {
            (user.name, user.picture) = user.on_spotify.clone();
        }
        cx.notify();
    }

    /// Forgets the login. Also cancels a sign-in under way.
    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.forget(None, cx);
        self.playback
            .update(cx, |playback, _| playback.forget_left_off());
        forget_recent();
    }

    fn fail(&mut self, error: Error, cx: &mut Context<Self>) {
        log::error!("Spotify: {error}");
        match error {
            Error::Declined => self.set_signed_out(Some(t!("Sign-in cancelled")), cx),
            Error::TimedOut => self.set_signed_out(Some(t!("Sign-in timed out")), cx),
            Error::LoginExpired => self.forget(Some(t!("Login has expired")), cx),
            Error::NeedsPremium => self.forget(Some(t!("Needs Premium")), cx),
            // Not the login's fault, so it stays saved.
            Error::Unavailable(_) => self.lose_touch(cx),
        }
    }

    /// Gets another connection without a word, since most of the app goes on without one. Only
    /// Spotify's own player ends with it.
    fn reconnect(&mut self, was_stable: bool, cx: &mut Context<Self>) {
        if !self.has_youtube_player() {
            self.playback.update(cx, Playback::disconnect);
        }
        if was_stable {
            self.attempts = 0;
            self.try_again(Duration::ZERO, cx);
        } else {
            self.lose_touch(cx);
        }
    }

    /// Whether music comes from YouTube, which does not need the connection.
    fn has_youtube_player(&self) -> bool {
        matches!(&self.status, Status::SignedIn(user) if user.source == MusicSource::YouTube)
    }

    /// Tries to reach Spotify again by itself until it can, and says so if that takes long.
    fn lose_touch(&mut self, cx: &mut Context<Self>) {
        let is_quiet = matches!(self.status, Status::SignedIn(_)) && self.attempts < QUIET_ATTEMPTS;
        if !is_quiet {
            self.set_status(Status::Unavailable, cx);
        }
        let wait = TRY_AGAIN_AFTER[self.attempts.min(TRY_AGAIN_AFTER.len() - 1)];
        self.attempts += 1;
        self.try_again(Duration::from_secs(wait), cx);
    }

    fn try_again(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self.task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            // The status stays as it is meanwhile, or the app would flicker with every attempt.
            let Ok(saved) = this.update(cx, |_, cx| storage::load(cx)) else {
                return;
            };
            match saved.await {
                Ok(Some(login)) => connect(this, login, cx).await,
                // Nobody ever finished signing in, so there is nothing to go back to.
                Ok(None) => {}
                Err(error) => {
                    log::error!("Could not read the saved Spotify login: {error}");
                    let _ = this.update(cx, |this, cx| this.lose_touch(cx));
                }
            }
        });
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
            self.switch = Task::ready(());
            self.sending = None;
            self.playback.update(cx, Playback::disconnect);
        }
        let connecting = matches!(status, Status::Loading | Status::Connecting);
        self.library
            .update(cx, |library, cx| library.set_connecting(connecting, cx));
        let out_of_reach = matches!(status, Status::Unavailable);
        self.library
            .update(cx, |library, cx| library.set_out_of_reach(out_of_reach, cx));
        self.status = status;
        cx.notify();
    }
}

/// The name and picture to show instead of these, if the person chose others only for here.
fn as_left(
    (name, shown): (SharedString, Option<Arc<Image>>),
    local: &Local,
) -> (SharedString, Option<Arc<Image>>) {
    let name = local.name.clone().map_or(name, SharedString::from);
    let shown = match &local.picture {
        Some(Picture::Chosen(address)) => {
            let image = local::image(address).and_then(Result::ok);
            image.and_then(picture).or(shown)
        }
        Some(Picture::None) => None,
        None => shown,
    };
    (name, shown)
}

/// Changes here are over once Spotify knows better.
fn told(cx: &mut App, change: impl FnOnce(&mut Local)) {
    if let Err(error) = local::change(cx, change) {
        log::error!("Could not save a change: {error}");
    }
}

/// Signs in with `login`, saves it, and stays until the connection is over.
async fn connect(this: WeakEntity<Account>, login: Login, cx: &mut AsyncApp) {
    let Ok((has_player, chosen, sound, volume)) = this.read_with(cx, |this, cx| {
        let playback = this.playback.read(cx);
        (
            this.has_youtube_player(),
            this.chosen_source,
            playback.sound(),
            playback.audible_volume(),
        )
    }) else {
        return;
    };
    let connection = match spotify::connect(login.clone(), chosen, sound, volume, has_player).await
    {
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
        premium,
        source,
        playback: player,
        youtube,
        closed,
    } = connection;

    if lasting != login {
        let saved = cx.update(|cx| storage::save(&lasting, cx));
        if let Err(error) = saved.await {
            log::error!("Could not save the Spotify login: {error}");
        }
    }
    let _ = this.update(cx, |this, cx| {
        if let Some(Ok((player, _))) = &player {
            // It may have changed while connecting.
            player.set_sound(this.playback.read(cx).sound());
        }
        local::open(library.username(), cx);
        let after_closing = settings::get(cx).pick_up_where_left_off;
        this.playback.update(cx, |playback, _| match &player {
            Some(_) => playback.recall(library.username(), after_closing),
            None => playback.reconnect(&youtube),
        });
        let on_spotify = (
            SharedString::from(profile.name),
            profile.picture.and_then(picture),
        );
        let (name, shown) = as_left(on_spotify.clone(), local::get(cx));
        let user = User {
            name,
            picture: shown,
            on_spotify,
            premium,
            source,
            youtube,
            editor: profile_editor,
        };
        this.set_status(Status::SignedIn(user), cx);
        this.library
            .update(cx, |this, cx| this.connect(library, cx));
        if let Some(player) = player {
            this.set_player(player, cx);
        }
        // It may have changed while connecting, too.
        this.follow_source(cx);
    });

    let connected = Instant::now();
    let _ = closed.await;
    log::warn!("The connection to Spotify was lost, getting another one");
    let _ = this.update(cx, |this, cx| {
        this.reconnect(connected.elapsed() > STABLE_AFTER, cx);
    });
}
