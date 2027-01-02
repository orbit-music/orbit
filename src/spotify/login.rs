//! Signing in on Spotify's own page, and the login that is kept afterwards.

use std::time::Duration;

use librespot_core::{SessionConfig, authentication::Credentials};
use librespot_oauth::{Authorization, OAuthClientBuilder, OAuthError};
use serde::{Deserialize, Serialize};

use super::{Error, runtime};

/// Where Spotify sends the browser back to. Only this computer can reach it.
const REDIRECT_URI: &str = "http://127.0.0.1:8898/login";
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// What is kept between launches. It is as good as a password.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Login {
    /// Identifies this computer to Spotify, so it stays one device in the person's list.
    pub(super) device_id: String,
    pub(super) credentials: Credentials,
}

impl Login {
    fn new(access_token: String) -> Self {
        Self {
            device_id: uuid::Uuid::new_v4().to_string(),
            credentials: Credentials::with_access_token(access_token),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a login is plain text")
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }
}

/// A sign-in waiting for the person to finish in the browser.
pub struct SignIn(Authorization);

impl SignIn {
    pub async fn begin() -> Result<Self, Error> {
        runtime::spawn(async {
            let client = OAuthClientBuilder::new(
                &SessionConfig::default().client_id,
                REDIRECT_URI,
                vec!["streaming"],
            )
            .with_custom_message(&page(
                t!("You can go back to Orbit Music"),
                t!("Spotify has sent your sign-in over. This tab can be closed."),
            ))
            .with_refusal_message(&page(
                t!("You are not signed in"),
                t!("Spotify did not get your permission. Go back to Orbit Music to try again."),
            ))
            .build()?;
            Ok(Self(client.begin().await?))
        })
        .await
    }

    /// The page where the person signs in and approves.
    pub fn page(&self) -> &str {
        self.0.url()
    }

    pub async fn finish(self) -> Result<Login, Error> {
        runtime::spawn(async {
            let token = tokio::time::timeout(PATIENCE, self.0.finish())
                .await
                .map_err(|_| Error::TimedOut)??;
            Ok(Login::new(token.access_token))
        })
        .await
    }
}

impl From<OAuthError> for Error {
    fn from(error: OAuthError) -> Self {
        match error {
            OAuthError::Refused { reason } if reason == "access_denied" => Error::Declined,
            error => Error::Unavailable(error.to_string()),
        }
    }
}

fn page(title: &str, detail: &str) -> String {
    include_str!("page.html")
        .replace("{title}", title)
        .replace("{detail}", detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_survives_saving() {
        let login = Login::new("secret".into());
        assert!(Login::from_bytes(&login.to_bytes()) == Some(login));
        assert!(Login::from_bytes(b"not json").is_none());
    }

    #[test]
    fn declining_is_told_apart_from_other_refusals() {
        let refused = |reason: &str| {
            Error::from(OAuthError::Refused {
                reason: reason.into(),
            })
        };
        assert_eq!(refused("access_denied"), Error::Declined);
        assert!(matches!(refused("server_error"), Error::Unavailable(_)));
    }
}
