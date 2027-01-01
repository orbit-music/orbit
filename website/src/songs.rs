//! The songs in the part about the lyrics. Each theme has the one whose cover goes with it.

pub struct Song {
    theme: &'static str,
    pub title: &'static str,
    pub artist: &'static str,
    /// The name of the picture.
    cover: &'static str,
    /// Colors from the cover: at the top right, the bottom, the top left, and behind them.
    glow: [&'static str; 4],
}

const SONGS: [Song; 6] = [
    Song {
        theme: "Midnight",
        title: "BIRDS OF A FEATHER",
        artist: "Billie Eilish",
        cover: "birds-of-a-feather",
        glow: ["#1f5c8f", "#0d3a6e", "#24495c", "#040d1a"],
    },
    Song {
        theme: "Graphite",
        title: "In the End",
        artist: "Linkin Park",
        cover: "in-the-end",
        glow: ["#5c5a59", "#6b1d1f", "#3f3e40", "#141314"],
    },
    Song {
        theme: "Ember",
        title: "Dancing In The Flames",
        artist: "The Weeknd",
        cover: "dancing-in-the-flames",
        glow: ["#a8571a", "#6b3013", "#4a2410", "#140a05"],
    },
    Song {
        theme: "Aurora",
        title: "National Anthem",
        artist: "Lana Del Rey",
        cover: "national-anthem",
        glow: ["#6f6a3a", "#7a5a2c", "#25584f", "#0c130f"],
    },
    Song {
        theme: "Dusk",
        title: "My Only Vice",
        artist: "Justice, The Weeknd",
        cover: "my-only-vice",
        glow: ["#7a2a8c", "#3b2f9e", "#4a1450", "#0d0618"],
    },
    Song {
        theme: "Daylight",
        title: "Espresso",
        artist: "Sabrina Carpenter",
        cover: "espresso",
        glow: ["#2f6f93", "#8a5240", "#1b3f66", "#0a1626"],
    },
];

impl Song {
    pub fn of(theme: &str) -> &'static Song {
        let song = SONGS.iter().find(|song| song.theme == theme);
        song.unwrap_or_else(|| panic!("{theme} has no song"))
    }

    pub fn picture(&self) -> String {
        format!("images/{}.jpg", self.cover)
    }

    /// The colors, for the style sheet.
    pub fn style(&self) -> String {
        let [right, bottom, left, behind] = self.glow;
        format!("--right:{right};--bottom:{bottom};--left:{left};--behind:{behind}")
    }
}
