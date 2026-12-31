use serde::{Deserialize, Serialize};

use crate::{config, player::Habits, spotify::from_steep};

/// How the person left the app. Unlike the settings, nobody needs to know this has a file.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub listening: Habits,
    /// Whether half the volume sounds half as loud. It was a lot quieter up to Orbit 0.2.
    #[serde(default)]
    pub volume_is_true: bool,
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

impl Default for Memory {
    fn default() -> Self {
        Self {
            listening: Habits::default(),
            volume_is_true: true,
            sidebar_collapsed: false,
            set_up: false,
            tips: Tips::default(),
        }
    }
}

impl Memory {
    /// Starts fresh if there is nothing usable.
    pub fn load() -> Self {
        let saved = config::path("memory.json").and_then(|path| config::read(&path));
        match saved {
            Ok(Some(json)) => Self::read(&json),
            _ => Self::default(),
        }
    }

    fn read(json: &[u8]) -> Self {
        let mut memory: Self = serde_json::from_slice(json).unwrap_or_default();
        if !memory.volume_is_true {
            memory.listening.volume = from_steep(memory.listening.volume);
            memory.volume_is_true = true;
        }
        memory
    }

    pub fn save(&self) {
        let json = serde_json::to_vec(self).expect("it is plain data");
        let saved = config::path("memory.json").and_then(|path| config::write(&path, &json));
        if let Err(error) = saved {
            log::warn!("Could not remember how the app was left: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_volume_is_changed_once() {
        let mut old = serde_json::to_value(Memory::default()).unwrap();
        old["listening"]["volume"] = 0.8.into();
        old["set_up"] = true.into();
        old.as_object_mut().unwrap().remove("volume_is_true");
        let memory = Memory::read(old.to_string().as_bytes());
        assert_eq!(memory.listening.volume, from_steep(0.8));
        assert!(memory.set_up && memory.volume_is_true);
        let saved = serde_json::to_vec(&memory).unwrap();
        assert_eq!(Memory::read(&saved), memory);
        // Someone new begins with the usual one.
        assert_eq!(Memory::read(b""), Memory::default());
    }
}
