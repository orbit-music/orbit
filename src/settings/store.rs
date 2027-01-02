//! The settings and their file, which can be edited by hand while the app runs.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use gpui_kit::{App, Context, Global, SharedString};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    config,
    language::Language,
    spotify::{BANDS, Levels, MusicSource, Sound, SoundQuality, Speaker},
    theme::{self, Appearance, Color, Palette, Part, fonts},
};

use super::schema;

/// How often the file is looked at for changes.
const CHECK_INTERVAL: Duration = Duration::from_secs(1);

// Editors show the comments on everything here that is in the file.

/// The settings of Orbit Music. Whatever is left out has its default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[schemars(extend("additionalProperties" = false))]
pub struct Settings {
    /// Lets your editor suggest and check what is in this file.
    #[serde(rename = "$schema")]
    schema: String,
    /// The name of a theme, either one that comes with the app or one of your own from "themes".
    pub theme: String,
    /// The font of the whole app: one on this computer, or "System default".
    pub font: String,
    /// Whether the art on the home page flows.
    pub moving_art: bool,
    /// Whether the progress bar moves to the music.
    pub visualizer: bool,
    /// How strongly it does, from 0 to 100.
    #[schemars(range(max = 100))]
    pub visualizer_sensitivity: u8,
    /// What has the colors of the song's cover instead of the theme's.
    pub match_song: MatchSong,
    /// Turns all animations off. Otherwise your system decides.
    pub reduce_motion: bool,
    /// The page you see when the app opens.
    pub start_page: StartPage,
    /// Whether likes, follows, playlists and your profile are changed on Spotify, or only here.
    pub save_to_spotify: bool,
    /// Where the audio comes from. Left out, that depends on your account.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub music_from: Option<MusicSource>,
    /// The language of the app.
    pub language: Language,
    /// Whether your library on Spotify is loaded. Otherwise, the library here is only what you add to
    /// it in the app, and Spotify does not hear of it.
    pub sync_library: bool,
    /// How much room played songs from YouTube may take, in gigabytes.
    pub saved_songs_gb: u32,
    /// Whether the app opens with your last song and queue, ready to play, or with nothing.
    pub pick_up_where_left_off: bool,
    /// What swiping a song to the right with two fingers does.
    pub swipe_right: SwipeAction,
    /// What swiping a song to the left with two fingers does.
    pub swipe_left: SwipeAction,
    /// The name of the speakers or headphones to play on. Without one, music plays wherever your
    /// computer plays sound.
    pub play_on: Option<String>,
    /// Whether music pauses when your computer switches to other speakers or headphones. It always
    /// does when they are unplugged.
    pub pause_on_device_change: bool,
    /// The speakers that play together with Orbit Link.
    pub orbit_link: Vec<Speaker>,
    /// How good songs from Spotify sound. Changes with the next song.
    pub sound_quality: SoundQuality,
    /// Plays quiet and loud songs equally loud.
    pub even_volume: bool,
    /// For how many seconds the end of a song and the start of the next one are heard together, from
    /// 0 to 12.
    #[schemars(range(max = 12))]
    pub crossfade: u8,
    /// Whether the levels below change how music sounds.
    pub equalizer: bool,
    /// How much louder or quieter each part is, from the bass at 60 Hz to the treble at 15 kHz, in
    /// decibels.
    #[schemars(inner(range(min = -12, max = 12)))]
    pub equalizer_levels: Levels,
    /// Your own themes, by name.
    pub themes: BTreeMap<String, Palette>,
    /// Anything the app does not know, which stays in the file.
    #[serde(flatten)]
    #[schemars(skip)]
    unknown: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MatchSong {
    Off,
    ProgressBar,
    /// The progress bar and the art on the home page.
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StartPage {
    Home,
    Search,
    Library,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SwipeAction {
    Queue,
    PlayNext,
    Like,
    AddToPlaylist,
    Nothing,
}

impl SwipeAction {
    pub const ALL: [Self; 5] = [
        Self::Queue,
        Self::PlayNext,
        Self::Like,
        Self::AddToPlaylist,
        Self::Nothing,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Queue => t!("Add to queue"),
            Self::PlayNext => t!("Play next"),
            Self::Like => t!("Like"),
            Self::AddToPlaylist => t!("Add to playlist"),
            Self::Nothing => t!("Nothing"),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: format!("./{}", schema::FILE),
            theme: theme::DEFAULT.into(),
            font: fonts::SYSTEM.into(),
            moving_art: true,
            visualizer: true,
            visualizer_sensitivity: 25,
            match_song: MatchSong::Off,
            reduce_motion: false,
            start_page: StartPage::Home,
            save_to_spotify: true,
            music_from: None,
            language: Language::English,
            sync_library: true,
            saved_songs_gb: 1,
            pick_up_where_left_off: true,
            swipe_right: SwipeAction::Queue,
            swipe_left: SwipeAction::Like,
            play_on: None,
            pause_on_device_change: false,
            orbit_link: Vec::new(),
            sound_quality: SoundQuality::High,
            even_volume: false,
            crossfade: 0,
            equalizer: false,
            equalizer_levels: [0; BANDS],
            themes: BTreeMap::new(),
            unknown: Map::new(),
        }
    }
}

impl Settings {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut settings: Self =
            serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        // Was a setting once. Editors would point it out as a mistake.
        settings.unknown.remove("lyrics_style");
        if settings.find(&settings.theme).is_none() {
            return Err(format!("there is no theme called “{}”", settings.theme));
        }
        Ok(settings)
    }

    fn to_json(&self) -> Vec<u8> {
        let mut json = serde_json::to_vec_pretty(self).expect("settings are plain data");
        json.push(b'\n');
        json
    }

    /// Every theme there is, by name. The person's own come last, or in place of one of the app's
    /// with the same name.
    pub fn all_themes(&self) -> Vec<(SharedString, Palette)> {
        let built_in = theme::built_in().into_iter();
        built_in
            .filter(|(name, _)| !self.themes.contains_key(*name))
            .map(|(name, palette)| (name.into(), palette))
            .chain(self.themes.iter().map(|(name, palette)| {
                let name = SharedString::from(name.clone());
                (name, palette.clone())
            }))
            .collect()
    }

    /// Whether the chosen theme is one of the person's own, and not one of the app's.
    pub fn has_own_theme(&self) -> bool {
        self.themes.contains_key(&self.theme)
    }

    /// Changes the chosen theme. One of the app's stays as it is, and gets a copy to change.
    fn edit_theme(&mut self, edit: impl FnOnce(&mut Palette)) {
        if !self.has_own_theme() {
            self.copy_theme();
        }
        if let Some(palette) = self.themes.get_mut(&self.theme) {
            edit(palette);
        }
    }

    pub fn set_color(&mut self, part: Part, color: Color) {
        if self.palette().color(part) != Some(color) {
            self.edit_theme(|palette| palette.set_color(part, color));
        }
    }

    pub fn set_appearance(&mut self, appearance: Appearance) {
        if self.palette().appearance != appearance {
            self.edit_theme(|palette| palette.appearance = appearance);
        }
    }

    /// Gives one of the person's own themes another name, unless that is taken.
    pub fn rename_theme(&mut self, from: &str, to: &str) {
        let to = to.trim();
        if to.is_empty() || self.find(to).is_some() {
            return;
        }
        if let Some(palette) = self.themes.remove(from) {
            self.themes.insert(to.to_owned(), palette);
            if self.theme == from {
                self.theme = to.to_owned();
            }
        }
    }

    /// Deletes one of the person's own themes.
    pub fn delete_theme(&mut self, name: &str) {
        self.themes.remove(name);
        if self.find(&self.theme).is_none() {
            self.theme = theme::DEFAULT.into();
        }
    }

    fn find(&self, theme: &str) -> Option<Palette> {
        let mut themes = self.all_themes().into_iter();
        themes.find_map(|(name, palette)| (name == theme).then_some(palette))
    }

    /// The chosen theme's colors.
    pub fn palette(&self) -> Palette {
        self.find(&self.theme).unwrap_or_default()
    }

    pub fn sound(&self) -> Sound {
        Sound {
            quality: self.sound_quality,
            even_volume: self.even_volume,
        }
    }

    /// How the equalizer changes the music, which is not at all while it is off.
    pub fn levels(&self) -> Levels {
        if self.equalizer {
            self.equalizer_levels
        } else {
            [0; BANDS]
        }
    }

    /// Adds a theme of the person's own that starts out as a copy of the chosen one.
    pub fn copy_theme(&mut self) {
        let name = (1..)
            .map(|number| match number {
                1 => t!("My theme").to_owned(),
                _ => t!("My theme {number}", number),
            })
            .find(|name| !self.themes.contains_key(name))
            .expect("numbers do not run out");
        self.themes.insert(name.clone(), self.palette());
        self.theme = name;
    }
}

struct Store {
    settings: Settings,
    /// What is wrong with the file. The settings are the last good ones meanwhile.
    problem: Option<SharedString>,
}

impl Global for Store {}

/// Reads the settings, and again whenever their file changes.
pub fn init(cx: &mut App) {
    cx.set_global(Store {
        settings: Settings::default(),
        problem: None,
    });
    let path = match config::path("settings.json") {
        Ok(path) => path,
        Err(error) => {
            log::error!("There is no place for the settings: {error}");
            return;
        }
    };
    take_in(read(&path), cx);
    if lacks_schema(&path) {
        change(cx, |_| {});
    }
    schema::init(cx);

    cx.spawn(async move |cx| {
        let mut seen = last_change(&path);
        loop {
            cx.background_executor().timer(CHECK_INTERVAL).await;
            let path = path.clone();
            let changed = cx.background_executor().spawn(async move {
                let now = last_change(&path);
                (now != seen).then(|| (now, read(&path)))
            });
            if let Some((now, file)) = changed.await {
                seen = now;
                cx.update(|cx| take_in(file, cx));
            }
        }
    })
    .detach();
}

pub fn get(cx: &App) -> &Settings {
    &cx.global::<Store>().settings
}

pub fn problem(cx: &App) -> Option<&SharedString> {
    cx.global::<Store>().problem.as_ref()
}

/// Calls back after every change, for as long as the app runs.
pub fn observe(cx: &mut App, on_change: impl FnMut(&mut App) + 'static) {
    cx.observe_global::<Store>(on_change).detach();
}

/// Like [`observe`], for as long as the view exists.
pub fn observe_in_view<T: 'static>(
    cx: &mut Context<T>,
    on_change: impl FnMut(&mut T, &mut Context<T>) + 'static,
) {
    cx.observe_global::<Store>(on_change).detach();
}

/// Changes the settings and saves them.
///
/// A file with a mistake in it is left alone, so nobody loses what they were writing. The change
/// then lasts until the mistake is fixed or the app quits.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let path = config::path("settings.json");
    // The file may have changed since it was last looked at.
    if let Ok(path) = &path {
        take_in(read(path), cx);
    }
    let mut settings = get(cx).clone();
    change(&mut settings);
    let mut problem = problem(cx).cloned();
    if problem.is_none()
        && let Err(error) = path.and_then(|path| config::write(&path, &settings.to_json()))
    {
        log::error!("Could not save the settings: {error}");
        problem = Some(format!("could not be saved: {error}").into());
    }
    set(Store { settings, problem }, cx);
}

/// Changes the settings without saving them, while the person is still choosing.
pub fn preview(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut settings = get(cx).clone();
    change(&mut settings);
    let problem = problem(cx).cloned();
    set(Store { settings, problem }, cx);
}

/// Opens the file in the person's editor, and creates it first if necessary.
pub fn open_file(cx: &mut App) {
    let path = match config::path("settings.json") {
        Ok(path) => path,
        Err(_) => return,
    };
    if !path.exists() || lacks_schema(&path) {
        change(cx, |_| {});
    }
    if cfg!(target_os = "macos") {
        // Without an app for JSON, any text editor will do.
        cx.background_executor()
            .spawn(async move {
                let open = |command: &mut Command| {
                    command.arg(&path).status().is_ok_and(|done| done.success())
                };
                if !open(&mut Command::new("open")) && !open(Command::new("open").arg("-t")) {
                    log::error!("Could not open {}", path.display());
                }
            })
            .detach();
    } else {
        cx.open_with_system(&path);
    }
}

type File = Result<Option<Settings>, String>;

fn read(path: &Path) -> File {
    match config::read(path) {
        Ok(Some(bytes)) => Settings::parse(&bytes).map(Some),
        Ok(None) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Whether there is a file from before editors could help with it.
fn lacks_schema(path: &Path) -> bool {
    let file = config::read(path).ok().flatten();
    file.is_some_and(|json| !String::from_utf8_lossy(&json).contains("\"$schema\""))
}

fn last_change(path: &PathBuf) -> Option<std::time::SystemTime> {
    fs::metadata(path).and_then(|file| file.modified()).ok()
}

fn take_in(file: File, cx: &mut App) {
    let (settings, problem) = match file {
        Ok(Some(settings)) => (settings, None),
        // Some editors replace the file, so for a moment there is none.
        Ok(None) => (get(cx).clone(), None),
        Err(problem) => {
            log::warn!("settings.json: {problem}");
            (get(cx).clone(), Some(problem.into()))
        }
    };
    set(Store { settings, problem }, cx);
}

/// Only reports a change if there is one.
fn set(store: Store, cx: &mut App) {
    let old = cx.global::<Store>();
    if old.settings != store.settings || old.problem != store.problem {
        cx.set_global(store);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<Settings, String> {
        Settings::parse(json.as_bytes())
    }

    #[test]
    fn settings_are_read_as_they_are_written() {
        assert_eq!(parse("{}"), Ok(Settings::default()));

        let mut settings = parse(r#"{ "theme": "Dusk", "from_the_future": [1] }"#).unwrap();
        settings.copy_theme();
        settings.copy_theme();
        assert_eq!(settings.theme, "My theme 2");
        assert_eq!(settings.themes["My theme"], settings.palette());
        let json = String::from_utf8(settings.to_json()).unwrap();
        assert!(json.contains("from_the_future"));
        assert_eq!(parse(&json), Ok(settings));
    }

    #[test]
    fn changing_a_theme_of_the_app_changes_a_copy() {
        let mut settings = parse(r#"{ "theme": "Dusk" }"#).unwrap();
        let dusk = settings.palette();
        settings.set_color(Part::Text, dusk.text);
        assert_eq!(settings.theme, "Dusk");

        settings.set_color(Part::Text, Color(0x123456));
        settings.set_color(Part::Art(0), Color(0x654321));
        settings.set_appearance(Appearance::Light);
        assert_eq!(settings.theme, "My theme");
        assert_eq!(settings.themes.len(), 1);
        assert_eq!(settings.palette().text, Color(0x123456));
        assert_eq!(settings.palette().background, dusk.background);
        assert_eq!(settings.find("Dusk"), Some(dusk));
    }

    #[test]
    fn own_themes_can_be_renamed_and_deleted() {
        let mut settings = Settings::default();
        settings.copy_theme();
        for taken in ["", "  ", "Dusk", "My theme"] {
            settings.rename_theme("My theme", taken);
            assert_eq!(settings.theme, "My theme");
        }
        settings.rename_theme("My theme", " Mine ");
        assert_eq!(settings.theme, "Mine");
        assert!(settings.has_own_theme());

        settings.delete_theme("Mine");
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn a_theme_only_needs_the_colors_it_changes() {
        let json = r##"{ "theme": "Mine", "themes": { "Mine": { "background": "#101010" } } }"##;
        let palette = parse(json).unwrap().palette();
        assert_ne!(palette, Palette::default());
        assert_eq!(palette.text, Palette::default().text);
    }

    #[test]
    fn mistakes_are_explained() {
        let problem = |json| parse(json).unwrap_err();
        assert!(problem("{\n  \"theme\": \"Dusk\"\n  \"x\": 1 }").contains("line 3"));
        assert!(problem(r#"{ "theme": "Dsk" }"#).contains("Dsk"));
        assert!(problem(r#"{ "start_page": "attic" }"#).contains("library"));
        let color = r#"{ "themes": { "Mine": { "text": "white" } } }"#;
        assert!(problem(color).contains("white"));
        let typo = r##"{ "themes": { "Mine": { "txt": "#ffffff" } } }"##;
        assert!(problem(typo).contains("txt"));
    }

    #[test]
    fn a_theme_with_a_known_name_replaces_it() {
        let json = r#"{ "themes": { "Dusk": {} } }"#;
        let themes = parse(json).unwrap().all_themes();
        assert_eq!(themes.len(), theme::built_in().len());
        assert_eq!(themes.last().unwrap().0, "Dusk");
    }
}
