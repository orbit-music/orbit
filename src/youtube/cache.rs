//! Songs that were played before, kept on disk so that they start at once.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::SystemTime,
};

use tokio::task::spawn_blocking;

use crate::config;

const GIGABYTE: u64 = 1024 * 1024 * 1024;
/// How many gigabytes there are for songs. Each has room for about 300 of them. Those not played
/// for the longest time make way for new ones.
static LIMIT: AtomicU32 = AtomicU32::new(1);

/// What is kept on disk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedSongs {
    /// What each is saved under, and its bytes.
    pub songs: Vec<(String, u64)>,
}

/// Counts from the next song that is saved.
pub fn set_limit(gigabytes: u32) {
    LIMIT.store(gigabytes, Ordering::Relaxed);
}

fn bytes(gigabytes: u32) -> u64 {
    // The next song has to be there when its turn comes.
    u64::from(gigabytes.max(1)) * GIGABYTE
}

/// Removes the songs that are too many for this many gigabytes, and says what is left.
pub fn keep(gigabytes: u32) -> io::Result<SavedSongs> {
    trim(&folder()?, bytes(gigabytes))
}

/// Removes all songs. They are downloaded again when they are played.
pub fn clear() -> io::Result<SavedSongs> {
    trim(&folder()?, 0)
}

fn folder() -> io::Result<PathBuf> {
    Ok(config::cache_folder()?.join("songs"))
}

pub async fn get(key: &str) -> Option<Arc<[u8]>> {
    let path = path(key)?;
    spawn_blocking(move || {
        let audio = config::read(&path)
            .inspect_err(|error| log::warn!("Could not read a saved song: {error}"))
            .ok()??;
        // Marks it as played just now.
        let file = fs::File::options().append(true).open(&path);
        if let Err(error) = file.and_then(|file| file.set_modified(SystemTime::now())) {
            log::warn!("Could not mark a saved song as played: {error}");
        }
        Some(audio.into())
    })
    .await
    .ok()?
}

pub async fn put(key: &str, audio: Arc<[u8]>) {
    let Some(path) = path(key) else { return };
    let saved = spawn_blocking(move || {
        config::write(&path, &audio)?;
        keep(LIMIT.load(Ordering::Relaxed))
    });
    if let Ok(Err(error)) = saved.await {
        log::warn!("Could not save a song: {error}");
    }
}

/// Removes a song, in case its file is damaged.
pub fn forget(key: &str) {
    if let Some(path) = path(key)
        && let Err(error) = config::remove(&path)
    {
        log::warn!("Could not remove a saved song: {error}");
    }
}

fn path(key: &str) -> Option<PathBuf> {
    // It becomes part of a path, so it must not lead anywhere else.
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(folder().ok()?.join(key).with_extension("m4a"))
}

/// Removes the songs played longest ago until the rest fits into `limit` bytes.
fn trim(folder: &Path, limit: u64) -> io::Result<SavedSongs> {
    let files = match fs::read_dir(folder) {
        Ok(files) => files,
        // Nothing was ever saved.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(SavedSongs::default()),
        Err(error) => return Err(error),
    };
    let mut songs = Vec::new();
    for file in files {
        let path = file?.path();
        if path.extension().is_some_and(|extension| extension == "m4a")
            // It may have been removed in the meantime.
            && let Ok(about) = fs::metadata(&path)
        {
            songs.push((about.modified()?, about.len(), path));
        }
    }
    songs.sort();
    let mut size: u64 = songs.iter().map(|(_, size, _)| size).sum();
    let mut left = SavedSongs::default();
    for (_, bytes, path) in songs {
        if size > limit {
            config::remove(&path)?;
            size -= bytes;
        } else if let Some(key) = path.file_stem().and_then(|name| name.to_str()) {
            left.songs.push((key.to_owned(), bytes));
        }
    }
    Ok(left)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn songs_played_longest_ago_make_way() {
        let folder = std::env::temp_dir().join(format!("orbit-music-songs-{}", std::process::id()));
        for (name, age) in [
            ("old.m4a", 30),
            ("new.m4a", 10),
            ("older.m4a", 40),
            ("other", 90),
        ] {
            let path = folder.join(name);
            config::write(&path, &[0; 10]).unwrap();
            let file = fs::File::options().append(true).open(&path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age))
                .unwrap();
        }
        let left = trim(&folder, 15).unwrap();
        assert_eq!(left.songs, [("new".to_owned(), 10)]);
        let mut left: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|file| file.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["new.m4a", "other"]);
        assert_eq!(trim(&folder, 0).unwrap(), SavedSongs::default());
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(trim(&folder, 0).unwrap(), SavedSongs::default());
    }

    #[test]
    fn a_key_cannot_lead_elsewhere() {
        assert!(path("6rqhFgbbKwnb9MLmUQDhG6").is_some());
        assert!(path("../login").is_none());
        assert!(path("").is_none());
    }
}
