//! Songs that were played before, kept on disk so that they start at once.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use tokio::task::spawn_blocking;

use crate::config;

/// Room for about 300 songs. Those not played for the longest time make way for new ones.
const LIMIT: u64 = 1024 * 1024 * 1024;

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
        path.parent().map_or(Ok(()), |folder| trim(folder, LIMIT))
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
    let folder = config::cache_folder().ok()?.join("songs");
    Some(folder.join(key).with_extension("m4a"))
}

/// Removes the songs played longest ago until the rest fits into `limit` bytes.
fn trim(folder: &Path, limit: u64) -> io::Result<()> {
    let mut songs = Vec::new();
    for file in fs::read_dir(folder)? {
        let path = file?.path();
        if path.extension().is_some_and(|extension| extension == "m4a") {
            let about = fs::metadata(&path)?;
            songs.push((about.modified()?, about.len(), path));
        }
    }
    songs.sort();
    let mut size: u64 = songs.iter().map(|(_, size, _)| size).sum();
    for (_, bytes, path) in songs {
        if size <= limit {
            break;
        }
        config::remove(&path)?;
        size -= bytes;
    }
    Ok(())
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
        trim(&folder, 15).unwrap();
        let mut left: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|file| file.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["new.m4a", "other"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_key_cannot_lead_elsewhere() {
        assert!(path("6rqhFgbbKwnb9MLmUQDhG6").is_some());
        assert!(path("../login").is_none());
        assert!(path("").is_none());
    }
}
