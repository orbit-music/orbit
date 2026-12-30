//! The newest release and the people behind Orbit, from GitHub.

use std::env;

use serde::{Deserialize, de::DeserializeOwned};

use crate::config::REPOSITORY;

type Error = Box<dyn std::error::Error>;

#[derive(Debug, Deserialize)]
pub struct Release {
    pub tag_name: String,
    pub assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
}

/// Where to download the newest version, for every system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Downloads {
    pub version: String,
    pub mac: String,
    pub windows: String,
    pub linux: String,
    pub debian: String,
}

impl Downloads {
    /// Fails if the release misses a file, so that no button leads nowhere.
    pub fn of(release: &Release) -> Result<Self, String> {
        // The names also contain the version, so only their endings are always the same.
        let find = |ending: &str| {
            let asset = release
                .assets
                .iter()
                .find(|asset| asset.name.ends_with(ending));
            asset
                .map(|asset| asset.browser_download_url.clone())
                .ok_or_else(|| format!("{} has no {ending} file", release.tag_name))
        };
        Ok(Self {
            version: release.tag_name.trim_start_matches('v').to_owned(),
            mac: find(".dmg")?,
            windows: find(".exe")?,
            linux: find(".AppImage")?,
            debian: find(".deb")?,
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Contributor {
    pub login: String,
    pub html_url: String,
    pub avatar_url: String,
    #[serde(rename = "type")]
    pub kind: String,
}

/// Someone who worked on Orbit. The picture is only missing without internet, on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub url: String,
    pub picture: Option<Vec<u8>>,
}

/// Only the people among them, those who did the most first.
pub fn people(contributors: Vec<Contributor>) -> Vec<Contributor> {
    let is_person = |one: &Contributor| one.kind == "User" && !one.login.ends_with("[bot]");
    contributors.into_iter().filter(is_person).collect()
}

/// `None` before the first release.
pub fn downloads() -> Result<Option<Downloads>, Error> {
    match get::<Release>("releases/latest") {
        Ok(release) => Ok(Some(Downloads::of(&release)?)),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub fn contributors() -> Result<Vec<Person>, Error> {
    let contributors = get("contributors?per_page=100")
        .map_err(|error| format!("{REPOSITORY} on GitHub, which may be private: {error}"))?;
    let person = |one: Contributor| {
        Ok(Person {
            picture: Some(picture(&format!("{}&s=192", one.avatar_url))?),
            name: one.login,
            url: one.html_url,
        })
    };
    people(contributors).into_iter().map(person).collect()
}

/// Someone's picture on GitHub, without asking who works on Orbit.
pub fn picture_of(name: &str) -> Result<Vec<u8>, ureq::Error> {
    picture(&format!("https://github.com/{name}.png?size=192"))
}

fn picture(address: &str) -> Result<Vec<u8>, ureq::Error> {
    ureq::get(address).call()?.into_body().read_to_vec()
}

fn get<T: DeserializeOwned>(what: &str) -> Result<T, ureq::Error> {
    let address = format!("https://api.github.com/repos/{REPOSITORY}/{what}");
    let mut request = ureq::get(address).header("Accept", "application/vnd.github+json");
    // GitHub Actions has one. Without it, a private repository looks as if it didn't exist.
    if let Ok(token) = env::var("GITHUB_TOKEN") {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    request.call()?.into_body().read_json()
}
