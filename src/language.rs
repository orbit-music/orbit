//! The language of the app. Texts are written in English where they are used, as `t!("…")`, and each
//! language has a file in `assets/languages` that says what they are called in it.

use std::{
    collections::HashMap,
    fmt::{Display, Write},
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};

use chrono::{Datelike, NaiveDate, Timelike, Weekday};
use gpui_kit::App;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{app, settings, ui::Glyph};

/// A text in the person's language. What goes in between is given by name, like for `format!`:
/// `t!("Added to “{name}”", name = playlist.name)`.
macro_rules! t {
    (@value $name:ident) => { $name };
    (@value $name:ident $value:expr) => { $value };
    ($text:literal) => { $crate::language::translate($text) };
    ($text:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        $crate::language::fill(
            $crate::language::translate($text),
            &[$((stringify!($name), &t!(@value $name $($value)?))),+],
        )
    };
}

/// A text in a constant, which [`translate`] turns into the person's language later.
macro_rules! text {
    ($text:literal) => {
        $text
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "fr")]
    French,
    #[serde(rename = "de")]
    German,
    #[serde(rename = "pt")]
    Portuguese,
}

/// The one in use, as its place in [`Language::ALL`]. Texts are also needed where there is no
/// access to the settings.
static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Language {
    pub const ALL: [Self; 5] = [
        Self::English,
        Self::Spanish,
        Self::French,
        Self::German,
        Self::Portuguese,
    ];

    pub fn current() -> Self {
        Self::ALL[usize::from(CURRENT.load(Ordering::Relaxed))]
    }

    /// That of a country that speaks it. The texts in Portuguese are those of Brazil.
    pub fn flag(self) -> Glyph {
        match self {
            Self::English => Glyph::FlagUnitedKingdom,
            Self::Spanish => Glyph::FlagSpain,
            Self::French => Glyph::FlagFrance,
            Self::German => Glyph::FlagGermany,
            Self::Portuguese => Glyph::FlagBrazil,
        }
    }

    /// What its speakers call it, so that they find it whatever the app is in.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Spanish => "Español",
            Self::French => "Français",
            Self::German => "Deutsch",
            Self::Portuguese => "Português",
        }
    }

    /// What the text fields and lists of the toolkit know it as.
    fn locale(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Spanish => "es",
            Self::French => "fr",
            Self::German => "de",
            Self::Portuguese => "pt-BR",
        }
    }

    fn file(self) -> Option<&'static str> {
        match self {
            Self::English => None,
            Self::Spanish => Some(include_str!("../assets/languages/es.json")),
            Self::French => Some(include_str!("../assets/languages/fr.json")),
            Self::German => Some(include_str!("../assets/languages/de.json")),
            Self::Portuguese => Some(include_str!("../assets/languages/pt.json")),
        }
    }

    /// Every text by what it is in English. Read once it is needed.
    fn texts(self) -> &'static HashMap<String, String> {
        static TEXTS: [OnceLock<HashMap<String, String>>; Language::ALL.len()] =
            [const { OnceLock::new() }; Language::ALL.len()];
        TEXTS[self as usize].get_or_init(|| match self.file() {
            Some(file) => serde_json::from_str(file).expect("the tests read this file"),
            None => HashMap::new(),
        })
    }

    fn translate(self, text: &'static str) -> &'static str {
        self.texts().get(text).map_or(text, String::as_str)
    }
}

/// Follows the setting, for as long as the app runs.
pub fn init(cx: &mut App) {
    follow(cx);
    settings::observe(cx, |cx| {
        if settings::get(cx).language != Language::current() {
            follow(cx);
            app::set_menus(cx);
            cx.refresh_windows();
        }
    });
}

fn follow(cx: &App) {
    let language = settings::get(cx).language;
    CURRENT.store(language as u8, Ordering::Relaxed);
    gpui_kit::component::set_locale(language.locale());
}

pub fn translate(text: &'static str) -> &'static str {
    Language::current().translate(text)
}

/// Puts the values where their names are. What is in a value stays as it is.
pub fn fill(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut filled = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        let Some((name, after)) = after.split_once('}') else {
            break;
        };
        if let Some((_, value)) = values.iter().find(|(known, _)| *known == name) {
            let _ = write!(filled, "{value}");
        }
        rest = after;
    }
    filled.push_str(rest);
    filled
}

pub fn weekday(date: NaiveDate) -> &'static str {
    match date.weekday() {
        Weekday::Mon => t!("Monday"),
        Weekday::Tue => t!("Tuesday"),
        Weekday::Wed => t!("Wednesday"),
        Weekday::Thu => t!("Thursday"),
        Weekday::Fri => t!("Friday"),
        Weekday::Sat => t!("Saturday"),
        Weekday::Sun => t!("Sunday"),
    }
}

pub fn short_weekday(date: NaiveDate) -> &'static str {
    match date.weekday() {
        Weekday::Mon => t!("Mon"),
        Weekday::Tue => t!("Tue"),
        Weekday::Wed => t!("Wed"),
        Weekday::Thu => t!("Thu"),
        Weekday::Fri => t!("Fri"),
        Weekday::Sat => t!("Sat"),
        Weekday::Sun => t!("Sun"),
    }
}

fn month(date: NaiveDate) -> &'static str {
    match date.month() {
        1 => t!("January"),
        2 => t!("February"),
        3 => t!("March"),
        4 => t!("April"),
        5 => t!("May"),
        6 => t!("June"),
        7 => t!("July"),
        8 => t!("August"),
        9 => t!("September"),
        10 => t!("October"),
        11 => t!("November"),
        _ => t!("December"),
    }
}

pub fn day(date: NaiveDate) -> String {
    t!("{month} {day}", month = month(date), day = date.day())
}

pub fn day_and_year(date: NaiveDate) -> String {
    t!(
        "{month} {day}, {year}",
        month = month(date),
        day = date.day(),
        year = date.year()
    )
}

/// The days from `first` to `last`.
pub fn days(first: NaiveDate, last: NaiveDate) -> String {
    if first.month() == last.month() {
        t!(
            "{month} {first} – {last}",
            month = month(first),
            first = first.day(),
            last = last.day()
        )
    } else {
        format!("{} – {}", day(first), day(last))
    }
}

/// The time of day. Only English counts to twelve.
pub fn clock(time: impl Timelike) -> String {
    let minute = time.minute();
    if Language::current() != Language::English {
        return format!("{}:{minute:02}", time.hour());
    }
    let (is_afternoon, hour) = time.hour12();
    let half = if is_afternoon { "PM" } else { "AM" };
    format!("{hour}:{minute:02} {half}")
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use super::*;

    /// Git ends lines with `\r\n` on Windows.
    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap().replace("\r\n", "\n")
    }

    /// Everything between `t!("` or `text!("` and the end of that text, in all of the code.
    fn used() -> BTreeSet<String> {
        fn look_in(folder: &Path, used: &mut BTreeSet<String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    look_in(&path, used);
                } else if !path.ends_with("language.rs") {
                    texts_in(&read(&path), used);
                } else {
                    let code = read(&path);
                    let (code, _) = code.split_once("#[cfg(test)]").unwrap();
                    let (_, code) = code.split_once("pub fn weekday").unwrap();
                    texts_in(code, used);
                }
            }
        }
        let mut used = BTreeSet::new();
        look_in(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut used,
        );
        used
    }

    fn texts_in(code: &str, used: &mut BTreeSet<String>) {
        for (at, name) in code.match_indices("t!(") {
            let before = code[..at].chars().next_back();
            let is_text = code[..at].ends_with("tex");
            if !is_text && before.is_some_and(|before| before.is_alphanumeric() || before == '_') {
                continue;
            }
            let Some(rest) = code[at + name.len()..].trim_start().strip_prefix('"') else {
                continue;
            };
            let mut text = String::new();
            let mut letters = rest.chars().peekable();
            while let Some(letter) = letters.next() {
                match letter {
                    '"' => break,
                    '\\' => match letters.next() {
                        Some('\n') => {
                            while letters.next_if(|next| next.is_whitespace()).is_some() {}
                        }
                        Some(escaped) => text.push(escaped),
                        None => break,
                    },
                    _ => text.push(letter),
                }
            }
            used.insert(text);
        }
    }

    fn names(text: &str) -> BTreeSet<&str> {
        let parts = text.split('{').skip(1);
        parts
            .filter_map(|part| Some(part.split_once('}')?.0))
            .collect()
    }

    #[test]
    fn every_language_has_every_text() {
        let used = used();
        assert!(used.len() > 400, "only found {}", used.len());
        for language in Language::ALL {
            if language == Language::English {
                continue;
            }
            let texts = language.texts();
            let missing: Vec<_> = used
                .iter()
                .filter(|text| !texts.contains_key(*text))
                .collect();
            assert!(missing.is_empty(), "{language:?} lacks {missing:#?}");
            let unused: Vec<_> = texts.keys().filter(|text| !used.contains(*text)).collect();
            assert!(unused.is_empty(), "{language:?} has unused {unused:#?}");
        }
    }

    #[test]
    fn nothing_is_lost_in_translation() {
        for language in Language::ALL {
            for (text, translated) in language.texts() {
                assert_eq!(names(text), names(translated), "{language:?}: {text}");
                assert!(!translated.trim().is_empty(), "{language:?}: {text}");
                let ends = |text: &str| text.ends_with('…');
                assert_eq!(ends(text), ends(translated), "{language:?}: {text}");
            }
        }
    }

    #[test]
    fn values_go_where_their_names_are() {
        let values: [(&str, &dyn Display); 2] = [("count", &3), ("name", &"{count} Doors Down")];
        assert_eq!(
            fill("{count} von “{name}”", &values),
            "3 von “{count} Doors Down”"
        );
        assert_eq!(fill("Nothing", &[]), "Nothing");
    }

    #[test]
    fn what_has_no_translation_stays_english() {
        assert_eq!(Language::German.translate("No such text"), "No such text");
    }
}
