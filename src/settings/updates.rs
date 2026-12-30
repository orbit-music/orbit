//! Asks GitHub whether there is a newer version of the app.

use std::{sync::LazyLock, time::Duration};

use gpui_kit::{
    App, ClickEvent, Pixels, Task, Window,
    base::Button as Pressable,
    component::{ActiveTheme, Icon},
    prelude::*,
    px,
};
use reqwest::{Client, StatusCode, header::USER_AGENT};
use serde::Deserialize;

use super::popup::side_button;
use crate::{
    spotify::spawn,
    ui::{Glyph, loading_ring},
};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PATIENCE: Duration = Duration::from_secs(12);

static CLIENT: LazyLock<Client> = LazyLock::new(Client::new);

/// What came of looking.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// The version that is newer than this one.
    Newer(String),
    Latest,
    /// No version was published so far.
    Nothing,
}

/// Whether there is a newer version.
pub enum Updates {
    Unknown,
    Looking(#[expect(dead_code, reason = "stops when dropped")] Task<()>),
    Known(Result<Found, String>),
}

/// Looks for a newer version, and says here what came of it. If there is one, it opens its page.
pub fn update_button(
    updates: &Updates,
    look: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Pressable {
    const ICON: Pixels = px(16.);
    let (glyph, label) = match updates {
        Updates::Unknown => (Glyph::Refresh, "Check for updates".to_owned()),
        Updates::Looking(_) => (Glyph::Refresh, "Checking…".to_owned()),
        Updates::Known(Ok(Found::Newer(version))) => (Glyph::Download, format!("Get {version}")),
        Updates::Known(Ok(Found::Latest)) => (Glyph::Check, "Up to date".to_owned()),
        Updates::Known(Ok(Found::Nothing)) => (Glyph::Check, "No updates yet".to_owned()),
        Updates::Known(Err(_)) => (Glyph::Refresh, "Failed, try again".to_owned()),
    };
    let is_looking = matches!(updates, Updates::Looking(_));
    let is_newer = matches!(updates, Updates::Known(Ok(Found::Newer(_))));
    let icon = Icon::new(glyph).size(ICON).flex_none();
    let theme = cx.theme();
    let icon = if is_looking {
        loading_ring("looking", theme.muted_foreground, cx)
            .size(ICON)
            .flex_none()
            .into_any_element()
    } else {
        icon.into_any_element()
    };
    let bright = theme.foreground;
    side_button("updates", label.clone(), cx)
        .gap_2()
        .when(!is_looking, |this| {
            this.on_click(move |event, window, cx| {
                if is_newer {
                    cx.open_url(&page());
                } else {
                    look(event, window, cx);
                }
            })
        })
        .when(is_newer, |this| this.text_color(bright))
        .child(icon)
        .child(label)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// Where people get the newest version.
fn page() -> String {
    format!("{REPOSITORY}/releases/latest")
}

pub async fn look() -> Result<Found, String> {
    let address = REPOSITORY.replace("https://github.com/", "https://api.github.com/repos/");
    let address = format!("{address}/releases/latest");
    let answer = spawn(async move { Ok(ask(&address).await) }).await;
    let tag = answer.map_err(|error| error.to_string())??;
    Ok(tag.map_or(Found::Nothing, |tag| compare(&tag, CURRENT)))
}

/// The tag of the latest release, or nothing if there is none.
async fn ask(address: &str) -> Result<Option<String>, String> {
    let answer = async {
        // GitHub turns away requests that do not say what they are from.
        let request = CLIENT.get(address).header(USER_AGENT, crate::NAME);
        let response = request.timeout(PATIENCE).send().await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        response.error_for_status()?.bytes().await.map(Some)
    };
    let Some(bytes) = answer.await.map_err(|error| error.to_string())? else {
        return Ok(None);
    };
    let release: Release = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    Ok(Some(release.tag_name))
}

fn compare(tag: &str, current: &str) -> Found {
    if numbers(tag) > numbers(current) {
        Found::Newer(tag.trim_start_matches('v').to_owned())
    } else {
        Found::Latest
    }
}

/// The three numbers of a version such as `v1.2.3`.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let version = version.trim_start_matches('v');
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_is_newer() {
        assert_eq!(compare("v0.2.0", "0.1.9"), Found::Newer("0.2.0".into()));
        assert_eq!(compare("v0.10.0", "0.9.0"), Found::Newer("0.10.0".into()));
        assert_eq!(compare("v1.0.0", "1.0.0"), Found::Latest);
        assert_eq!(compare("v0.9.9", "1.0.0"), Found::Latest);
    }

    #[test]
    fn a_tag_that_is_no_version_is_not_an_update() {
        for tag in ["nightly", "v1", "v2.0.0.1", "v2.0.0-beta", ""] {
            assert_eq!(compare(tag, "0.1.0"), Found::Latest, "{tag}");
        }
    }

    #[test]
    fn this_version_can_be_compared() {
        assert!(numbers(CURRENT).is_some());
        assert!(REPOSITORY.starts_with("https://github.com/"));
    }
}
