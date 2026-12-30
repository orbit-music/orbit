//! What is most likely to change.

/// The invitation to the Discord server. While it is empty, the published site leaves it out.
pub const DISCORD: &str = "https://discord.gg/vpvwJjPFrs";

/// Where the site is, with a slash at the end. Change it when there is a domain.
pub const ADDRESS: &str = "https://orbit-music.github.io/orbit/";

/// On GitHub, as "owner/name".
pub const REPOSITORY: &str = "orbit-music/orbit";

/// How much memory the apps use, in MB. All the programs an app consists of count.
pub struct Memory {
    pub orbit: u32,
    pub spotify: u32,
}

/// From 30 December 2026, on a MacBook with an A18 Pro and macOS 27.3: Orbit 0.1.0 (34cc015) and
/// Spotify 1.3.14, both with their main window open and not playing. `footprint` shows the numbers.
pub const MEMORY: Memory = Memory {
    orbit: 104,
    spotify: 753,
};

pub fn repository_url() -> String {
    format!("https://github.com/{REPOSITORY}")
}
