//! The app's icon set, compiled into the executable.

use gpui_kit::{SharedString, component::IconNamed};

macro_rules! glyphs {
    ($($variant:ident => $file:literal),* $(,)?) => {
        /// Every icon the app draws. Sources live in `assets/icons` (Lucide, ISC license, except
        /// for the flags, our own logo, and those of Spotify, Ko-fi and YouTube).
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
    ArrowUpDown => "arrow-up-down",
    AudioLines => "audio-lines",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    CirclePlay => "circle-play",
    Close => "x",
    Disc => "disc-3",
    Download => "download",
    Ellipsis => "ellipsis",
    FlagBrazil => "flags/br",
    FlagFrance => "flags/fr",
    FlagGermany => "flags/de",
    FlagSpain => "flags/es",
    FlagUnitedKingdom => "flags/gb",
    HardDrive => "hard-drive",
    Headphones => "headphones",
    Heart => "heart",
    HeartFilled => "heart-filled",
    HeartLeft => "heart-left",
    HeartRight => "heart-right",
    History => "history",
    House => "house",
    Info => "info",
    Keyboard => "keyboard",
    KoFi => "ko-fi",
    Laptop => "laptop",
    Library => "library",
    ListEnd => "list-end",
    ListMusic => "list-music",
    ListPlus => "list-plus",
    ListStart => "list-start",
    Logo => "logo",
    Maximize => "maximize-2",
    MicVocal => "mic-vocal",
    Palette => "palette",
    PanelLeft => "panel-left",
    Pause => "pause-filled",
    Pencil => "pencil",
    Play => "play-filled",
    Plus => "plus",
    Refresh => "refresh-cw",
    Repeat => "repeat",
    RepeatOne => "repeat-1",
    Search => "search",
    Settings => "settings",
    Shield => "shield",
    Shuffle => "shuffle",
    SkipBack => "skip-back",
    SkipForward => "skip-forward",
    Sliders => "sliders-horizontal",
    Sparkles => "sparkles",
    Speaker => "speaker",
    Spotify => "spotify",
    Trash => "trash",
    Undo => "undo-2",
    User => "user",
    VolumeHigh => "volume-2",
    VolumeLow => "volume-1",
    VolumeMuted => "volume-x",
    Wind => "wind",
    YouTube => "youtube",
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
