//! Changing the person's Spotify profile.

use librespot_core::Session;

use super::{Error, runtime};

/// Lets the profile be changed for as long as the connection lasts.
#[derive(Clone)]
pub struct ProfileEditor(Session);

impl ProfileEditor {
    pub(super) fn new(session: Session) -> Self {
        Self(session)
    }

    pub async fn set_name(self, name: String) -> Result<(), Error> {
        runtime::spawn(async move { Ok(self.0.spclient().set_profile_name(&name).await?) }).await
    }

    /// Takes an encoded JPEG or PNG.
    pub async fn set_picture(
        self,
        image: Vec<u8>,
        content_type: &'static str,
    ) -> Result<(), Error> {
        runtime::spawn(async move {
            let client = self.0.spclient();
            Ok(client.set_profile_image(&image, content_type).await?)
        })
        .await
    }

    pub async fn remove_picture(self) -> Result<(), Error> {
        runtime::spawn(async move { Ok(self.0.spclient().remove_profile_image().await?) }).await
    }
}
