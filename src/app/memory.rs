use serde::{Deserialize, Serialize};

use crate::{config, player::Habits};

/// How the person left the app. Unlike the settings, nobody needs to know this has a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub listening: Habits,
    pub sidebar_collapsed: bool,
    /// Whether the person went through the steps after signing in for the first time.
    pub set_up: bool,
    pub tips: Tips,
}

/// The tips that were shown, which happens once each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tips {
    pub swipe: bool,
    pub lyrics: bool,
}

impl Memory {
    /// Starts fresh if there is nothing usable.
    pub fn load() -> Self {
        let saved = config::path("memory.json").and_then(|path| config::read(&path));
        match saved {
            Ok(Some(json)) => serde_json::from_slice(&json).unwrap_or_default(),
            _ => Self::default(),
        }
    }

    pub fn save(&self) {
        let json = serde_json::to_vec(self).expect("it is plain data");
        let saved = config::path("memory.json").and_then(|path| config::write(&path, &json));
        if let Err(error) = saved {
            log::warn!("Could not remember how the app was left: {error}");
        }
    }
}
