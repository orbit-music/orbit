//! The app's icon set, compiled into the executable.

use gpui_kit::{SharedString, component::IconNamed};

macro_rules! glyphs {
    ($($variant:ident => $file:literal),* $(,)?) => {
        /// Every icon the app draws. Sources live in `assets/icons` (Lucide, ISC license, except
        /// for our own logo and those of Spotify and PayPal).
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Glyph {
            $($variant),*
        }

        impl IconNamed for Glyph {
            fn path(self) -> SharedString {
                match self {
                    $(Glyph::$variant => concat!("app/", $file, ".svg")),*
                }
                .into()
            }
        }

        const FILES: &[(&str, &[u8])] = &[
            $((
                concat!("app/", $file, ".svg"),
                include_bytes!(concat!("../../assets/icons/", $file, ".svg")),
            )),*
        ];

        #[cfg(test)]
        const ALL: &[Glyph] = &[$(Glyph::$variant),*];
    };
}

glyphs! {
    ArrowLeft => "arrow-left",
    AudioLines => "audio-lines",
    ChevronRight => "chevron-right",
    Coffee => "coffee",
    Heart => "heart",
    HeartFilled => "heart-filled",
    History => "history",
    House => "house",
    Library => "library",
    ListMusic => "list-music",
    Logo => "logo",
    Maximize => "maximize-2",
    MicVocal => "mic-vocal",
    PanelLeft => "panel-left",
    Pause => "pause-filled",
    PayPal => "paypal",
    Play => "play-filled",
    Repeat => "repeat",
    RepeatOne => "repeat-1",
    Search => "search",
    Settings => "settings",
    Shuffle => "shuffle",
    SkipBack => "skip-back",
    SkipForward => "skip-forward",
    Sparkles => "sparkles",
    Spotify => "spotify",
    User => "user",
    Users => "users",
    VolumeHigh => "volume-2",
    VolumeLow => "volume-1",
    VolumeMuted => "volume-x",
}

pub fn load(path: &str) -> Option<&'static [u8]> {
    FILES
        .iter()
        .find(|(name, _)| *name == path)
        .map(|(_, bytes)| *bytes)
}

pub fn paths() -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_embedded() {
        for glyph in ALL {
            let bytes = load(&glyph.path()).expect("glyph is embedded");
            assert!(String::from_utf8_lossy(bytes).contains("<svg"), "{glyph:?}");
        }
    }

    #[test]
    fn unknown_paths_are_not_found() {
        assert!(load("app/nope.svg").is_none());
    }
}
