//! Describes settings.json to editors, so that they can suggest what to write and point out
//! mistakes. The description is a file next to it.

use gpui_kit::{App, AppContext, SharedString};
use schemars::generate::SchemaSettings;
use serde_json::{Value, json};

use super::{Settings, get, observe};
use crate::{
    config,
    theme::fonts::{self, SYSTEM},
};

pub const FILE: &str = "settings.schema.json";

/// Writes the description, and again whenever there are other themes or fonts to choose from.
pub fn init(cx: &mut App) {
    fonts::observe(cx, write);
    let mut known = theme_names(get(cx));
    observe(cx, move |cx| {
        let names = theme_names(get(cx));
        if names != known {
            known = names;
            write(cx);
        }
    });
}

fn write(cx: &mut App) {
    let fonts = fonts::all(cx).to_vec();
    if fonts.is_empty() {
        // They are still being looked for.
        return;
    }
    let themes = theme_names(get(cx));
    cx.background_spawn(async move {
        let mut json = serde_json::to_vec_pretty(&describe(&themes, &fonts))
            .expect("the description is plain data");
        json.push(b'\n');
        let written = config::path(FILE).and_then(|path| {
            if config::read(&path)?.as_deref() == Some(&json) {
                return Ok(());
            }
            config::write(&path, &json)
        });
        if let Err(error) = written {
            log::error!("Could not describe the settings to editors: {error}");
        }
    })
    .detach();
}

fn theme_names(settings: &Settings) -> Vec<SharedString> {
    let themes = settings.all_themes().into_iter();
    themes.map(|(name, _)| name).collect()
}

fn describe(themes: &[SharedString], fonts: &[SharedString]) -> Value {
    // The newest version of JSON Schema that editors fully know.
    let generator = SchemaSettings::draft07().into_generator();
    let mut schema = generator.into_root_schema_for::<Settings>().to_value();
    let properties = &mut schema["properties"];
    // A theme that was just added to the file is not a mistake.
    properties["theme"]["anyOf"] = json!([{ "enum": names(themes) }, { "type": "string" }]);
    let mut all_fonts = vec![SYSTEM];
    all_fonts.extend(names(fonts));
    properties["font"]["enum"] = json!(all_fonts);
    schema
}

fn names(names: &[SharedString]) -> Vec<&str> {
    names.iter().map(SharedString::as_ref).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn described() -> Value {
        describe(&["Midnight".into()], &["Avenir".into()])
    }

    #[test]
    fn every_setting_is_explained() {
        let schema = described();
        let settings = serde_json::to_value(Settings::default()).unwrap();
        for name in settings.as_object().unwrap().keys() {
            let property = &schema["properties"][name];
            assert!(property["description"].is_string(), "{name}: {property}");
            assert_eq!(property["default"], settings[name], "{name}");
        }
        assert_eq!(schema["additionalProperties"], false);
    }

    #[test]
    fn themes_and_fonts_are_suggested() {
        let schema = described();
        let properties = &schema["properties"];
        assert_eq!(properties["theme"]["anyOf"][0]["enum"], json!(["Midnight"]));
        assert_eq!(properties["font"]["enum"], json!([SYSTEM, "Avenir"]));
    }
}
