//! What is most likely to change.

/// The invitation to the Discord server. While it is empty, the published site leaves it out.
pub const DISCORD: &str = "";

/// Where the site is, with a slash at the end. Change it when there is a domain.
pub const ADDRESS: &str = "https://orbit-music.github.io/orbit/";

/// On GitHub, as "owner/name".
pub const REPOSITORY: &str = "orbit-music/orbit";

pub fn repository_url() -> String {
    format!("https://github.com/{REPOSITORY}")
}
