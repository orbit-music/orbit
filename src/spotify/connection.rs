//! Connecting with a login: who it belongs to, and a player.

use std::{
    sync::{Arc, PoisonError},
    time::Duration,
};

use librespot_connect::{ConnectConfig, Spirc};
use librespot_core::{
    Session, SessionConfig, authentication::Credentials, cache::Cache, config::DeviceType,
    spclient::SpClientResult,
};
use librespot_playback::{
    config::PlayerConfig,
    mixer::{Mixer, MixerConfig, NoOpVolume},
};
use serde::Deserialize;
use tokio::{sync::oneshot, time::timeout};

use super::{
    Error, Events, Library, Login, MusicSource, Obstacle, Player, ProfileEditor, Sound,
    direct::DirectPlayer,
    meter::Meter,
    output::{Inbox, Line, Output},
    player::{self, ConnectPlayer},
    runtime,
    volume::Volume,
};
use crate::youtube;

/// The profile is a nicety, so a slow answer does not hold up signing in.
const PROFILE_PATIENCE: Duration = Duration::from_secs(10);
/// Spotify says what kind of account it is just after connecting.
const ACCOUNT_TYPE_PATIENCE: Duration = Duration::from_secs(5);
const SESSION_CHECK_INTERVAL: Duration = Duration::from_secs(1);

pub struct Connection {
    /// The login to save. It lasts, unlike the one a sign-in returns.
    pub login: Login,
    pub profile: Profile,
    pub profile_editor: ProfileEditor,
    pub library: Library,
    pub premium: bool,
    /// Where the player gets its audio.
    pub source: MusicSource,
    /// Nothing if the one from before the connection was lost goes on.
    pub playback: Option<Result<(Player, Events), Obstacle>>,
    pub youtube: YouTubePlayers,
    /// Resolves when the connection is over. Dropping it ends the connection.
    pub closed: oneshot::Receiver<()>,
}

/// Makes players with audio from YouTube, for as long as the connection lasts.
#[derive(Clone)]
pub struct YouTubePlayers {
    session: Session,
    library: Library,
}

impl YouTubePlayers {
    pub async fn open(self, volume: f32) -> Result<Result<(Player, Events), Obstacle>, Error> {
        runtime::spawn(async move { self.start(volume) }).await
    }

    /// Lets a player that is there go on with this connection.
    pub fn take_over(&self, player: &Player) {
        if let Player::Direct(player) = player {
            player.reconnect(self.session.clone(), self.library.clone());
        }
    }

    fn start(&self, volume: f32) -> Result<Result<(Player, Events), Obstacle>, Error> {
        if !youtube::is_available() {
            return Ok(Err(Obstacle::NeedsDownloader));
        }
        tokio::spawn(async {
            youtube::warm_up().await;
            youtube::keep_up_to_date().await;
        });
        let mixer = open_mixer(volume)?;
        let (player, events) = DirectPlayer::new(self.session.clone(), self.library.clone(), mixer);
        Ok(Ok((Player::Direct(player), events)))
    }
}

pub struct Profile {
    pub name: String,
    /// An encoded image.
    pub picture: Option<Vec<u8>>,
}

/// Connects, with the player starting out with this sound and `volume` (0 to 1). If there is a
/// player with audio from YouTube already, no other one is made for that.
pub async fn connect(
    login: Login,
    chosen: Option<MusicSource>,
    sound: Sound,
    volume: f32,
    has_player: bool,
) -> Result<Connection, Error> {
    runtime::spawn(async move {
        let config = SessionConfig {
            device_id: login.device_id.clone(),
            ..Default::default()
        };
        let cache = Cache::new(None::<&str>, None, None, None)?.with_memory_credentials();
        let session = Session::new(config, Some(cache.clone()));
        session.connect(login.credentials, true).await?;
        let (ended, closed) = oneshot::channel();
        tokio::spawn(watch(session.clone(), ended));

        let credentials = cache
            .credentials()
            .ok_or_else(|| Error::Unavailable("Spotify returned no login".into()))?;
        let library = Library::new(session.clone());
        let premium = has_premium(&session).await;
        let youtube = YouTubePlayers {
            session: session.clone(),
            library: library.clone(),
        };
        let source = MusicSource::chosen_or_best(chosen, premium);
        let playback = match source {
            MusicSource::YouTube if has_player => None,
            MusicSource::YouTube => Some(youtube.start(volume)?),
            MusicSource::Spotify if premium => Some(Ok(start_player(
                &session,
                credentials.clone(),
                sound,
                volume,
            )
            .await?)),
            MusicSource::Spotify => Some(Err(Obstacle::NeedsPremium)),
        };
        Ok(Connection {
            login: Login {
                device_id: login.device_id,
                credentials,
            },
            profile: profile(&session).await,
            profile_editor: ProfileEditor::new(session.clone()),
            library,
            premium,
            source,
            playback,
            youtube,
            closed,
        })
    })
    .await
}

/// Reports when the session is over, and ends it once nobody waits for that anymore.
async fn watch(session: Session, mut ended: oneshot::Sender<()>) {
    while !session.is_invalid() {
        tokio::select! {
            _ = tokio::time::sleep(SESSION_CHECK_INTERVAL) => {}
            _ = ended.closed() => {
                // Leaves the player a moment to tell Spotify it is going.
                tokio::time::sleep(SESSION_CHECK_INTERVAL).await;
                session.shutdown();
            }
        }
    }
    let _ = ended.send(());
}

fn open_mixer(volume: f32) -> Result<Arc<dyn Mixer>, Error> {
    let mixer = Volume::open(MixerConfig::default())?;
    mixer.set_volume(player::to_volume(volume));
    Ok(Arc::new(mixer))
}

/// Makes the app one of the person's Spotify devices.
async fn start_player(
    session: &Session,
    credentials: Credentials,
    sound: Sound,
    volume: f32,
) -> Result<(Player, Events), Error> {
    let mixer = open_mixer(volume)?;
    let meter = Meter::default();
    let line = Line::new(mixer.get_soft_volume(), meter.clone());
    let inbox = Inbox::default();
    let engine = librespot_playback::player::Player::new(
        PlayerConfig {
            bitrate: sound.quality.into(),
            normalisation: sound.even_volume,
            ..Default::default()
        },
        session.clone(),
        // The line applies it instead, as the player is half a second ahead of what is heard.
        Box::new(NoOpVolume),
        {
            let (line, inbox) = (line.clone(), inbox.clone());
            move || Box::new(Output::following(line, inbox))
        },
    );
    *inbox.lock().unwrap_or_else(PoisonError::into_inner) = Some(engine.get_player_event_channel());
    let events = player::events(
        engine.get_player_event_channel(),
        session.clone(),
        line.clone(),
    );

    let device = ConnectConfig {
        name: crate::NAME.into(),
        device_type: DeviceType::Computer,
        initial_volume: player::to_volume(volume),
        emit_set_queue_events: true,
        ..Default::default()
    };
    let (spirc, running) = Spirc::new(
        device,
        session.clone(),
        credentials,
        engine.clone(),
        mixer.clone(),
    )
    .await?;
    tokio::spawn({
        let session = session.clone();
        async move {
            running.await;
            session.shutdown();
        }
    });
    Ok((
        Player::Connect(ConnectPlayer::new(
            spirc,
            engine,
            mixer,
            meter,
            line,
            session.username(),
        )),
        events,
    ))
}

/// Gives the benefit of the doubt when Spotify does not say in time. The player checks again.
async fn has_premium(session: &Session) -> bool {
    let answer = async {
        loop {
            if let Some(premium) = session.is_premium() {
                return premium;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(ACCOUNT_TYPE_PATIENCE, answer).await.unwrap_or(true)
}

/// The person's name and picture, or just their username if Spotify does not give those.
async fn profile(session: &Session) -> Profile {
    let username = session.username();
    let fetch = async {
        let response = session
            .spclient()
            .get_user_profile(&username, Some(0), Some(0))
            .await;
        let details = parse_profile(response)?;
        let picture = match details.picture_url() {
            Some(url) => fetch_image(session, url).await,
            None => None,
        };
        Ok::<_, Error>(Profile {
            name: details.name.unwrap_or_else(|| username.clone()),
            picture,
        })
    };
    let problem = match timeout(PROFILE_PATIENCE, fetch).await {
        Ok(Ok(profile)) => return profile,
        Ok(Err(error)) => error,
        Err(_) => Error::TimedOut,
    };
    log::warn!("Could not get the Spotify profile: {problem}");
    Profile {
        name: username,
        picture: None,
    }
}

pub(super) async fn fetch_image(session: &Session, url: &str) -> Option<Vec<u8>> {
    match session.spclient().request_url(url).await {
        Ok(bytes) => Some(bytes.to_vec()),
        Err(error) => {
            log::warn!("Could not get a picture: {error}");
            None
        }
    }
}

#[derive(Debug, Deserialize)]
struct ProfileDetails {
    name: Option<String>,
    image_url: Option<String>,
}

impl ProfileDetails {
    fn picture_url(&self) -> Option<&str> {
        self.image_url
            .as_deref()
            .filter(|url| url.starts_with("https://"))
    }
}

fn parse_profile(response: SpClientResult) -> Result<ProfileDetails, Error> {
    serde_json::from_slice(&response?).map_err(|error| Error::Unavailable(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &'static str) -> ProfileDetails {
        parse_profile(Ok(json.as_bytes().into())).unwrap()
    }

    #[test]
    fn a_profile_may_lack_a_name_or_picture() {
        let full = parse(
            r#"{"uri":"spotify:user:u","name":"Someone","image_url":"https://i.scdn.co/image/a"}"#,
        );
        assert_eq!(full.name.as_deref(), Some("Someone"));
        assert_eq!(full.picture_url(), Some("https://i.scdn.co/image/a"));

        let bare = parse(r#"{"uri":"spotify:user:u","image_url":""}"#);
        assert_eq!((bare.name.as_deref(), bare.picture_url()), (None, None));
    }
}
