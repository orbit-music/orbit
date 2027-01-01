//! What is new in every version, from `news.json`.

use serde::Deserialize;

use crate::github::Published;

#[derive(Debug, Deserialize)]
pub struct News {
    pub version: String,
    /// The largest changes, each with a picture.
    #[serde(default)]
    pub features: Vec<Feature>,
    #[serde(default)]
    pub new: Vec<Change>,
    #[serde(default)]
    pub better: Vec<String>,
    /// Something to know, in small text.
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Feature {
    pub title: String,
    pub text: String,
    /// A file in `assets/images`.
    pub picture: String,
    /// How wide and tall it is, so that nothing moves when it shows up.
    pub size: [u32; 2],
    /// What the picture shows, for those who can't see it.
    pub shows: String,
}

#[derive(Debug, Deserialize)]
pub struct Change {
    pub title: String,
    pub text: String,
}

/// Everything in `news.json`, the newest version first.
pub fn all() -> Vec<News> {
    serde_json::from_str(include_str!("../news.json")).expect("news.json is what News describes")
}

/// Only the versions that are out, so that the news can be written before a release.
pub fn released(published: &[Published]) -> Vec<(News, &Published)> {
    let find = |news: &News| published.iter().find(|one| one.version == news.version);
    all()
        .into_iter()
        .filter_map(|news| find(&news).map(|published| (news, published)))
        .collect()
}
