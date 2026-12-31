//! The folder the app keeps its files in.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// From when the app had other names, the latest first.
const FORMER_FOLDERS: [&str; 2] = [".config/dense-music", ".config/music-client"];

/// Moves the files to where they belong now that the app has another name.
pub fn adopt_former_folder() {
    let Some(home) = std::env::home_dir() else {
        return;
    };
    let Ok(folder) = folder() else {
        return;
    };
    for former in FORMER_FOLDERS {
        if let Err(error) = move_folder(&home.join(former), &folder) {
            log::error!("Could not move the settings and login: {error}");
        }
    }
}

/// Moves a folder, unless there is nothing to move or already something in its place.
fn move_folder(from: &Path, to: &Path) -> io::Result<()> {
    if from.exists() && !to.exists() {
        fs::rename(from, to)?;
    }
    Ok(())
}

/// Where the file with this name is, whether it exists or not.
pub fn path(name: &str) -> io::Result<PathBuf> {
    Ok(folder()?.join(name))
}

#[cfg(windows)]
fn folder() -> io::Result<PathBuf> {
    let app_data = std::env::var_os("APPDATA").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(app_data).join("Orbit Music"))
}

#[cfg(not(windows))]
fn folder() -> io::Result<PathBuf> {
    let home = std::env::home_dir().ok_or(io::ErrorKind::NotFound)?;
    Ok(home.join(".config/orbit-music"))
}

/// Where files go that can be made again. The system or the person may delete them at any time.
pub fn cache_folder() -> io::Result<PathBuf> {
    let home = || std::env::home_dir().ok_or(io::ErrorKind::NotFound);
    let set = |name| std::env::var_os(name).map(PathBuf::from);
    if cfg!(windows) {
        let app_data = set("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
        Ok(app_data.join("Orbit Music").join("Cache"))
    } else if cfg!(target_os = "macos") {
        Ok(home()?.join("Library/Caches/com.krixiup.orbit-music"))
    } else {
        let caches = set("XDG_CACHE_HOME").filter(|path| path.is_absolute());
        let caches = caches.map_or_else(|| home().map(|home| home.join(".cache")), Ok)?;
        Ok(caches.join("orbit-music"))
    }
}

/// Where notes about problems go. On macOS, the Console app shows them too.
pub fn log_folder() -> io::Result<PathBuf> {
    let home = || std::env::home_dir().ok_or(io::ErrorKind::NotFound);
    let set = |name| std::env::var_os(name).map(PathBuf::from);
    if cfg!(windows) {
        let app_data = set("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
        Ok(app_data.join("Orbit Music").join("Logs"))
    } else if cfg!(target_os = "macos") {
        Ok(home()?.join("Library/Logs/Orbit Music"))
    } else {
        let states = set("XDG_STATE_HOME").filter(|path| path.is_absolute());
        let states = states.map_or_else(|| home().map(|home| home.join(".local/state")), Ok)?;
        Ok(states.join("orbit-music"))
    }
}

/// Where the programs are that the app got for itself. They belong to this computer, so on Windows
/// they do not follow the person to others like the settings may.
pub fn programs_folder() -> io::Result<PathBuf> {
    let base = if cfg!(windows) {
        let app_data = std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
        PathBuf::from(app_data).join("Orbit Music")
    } else {
        folder()?
    };
    Ok(base.join("programs"))
}

/// Reads a file, if it exists.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes a file that only its owner can read.
///
/// It is replaced in one step, so a crash cannot leave half of it behind.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Some people keep their settings elsewhere and only link to them from here.
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let draft = path.with_extension("draft");
    remove(&draft)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&draft)?.write_all(bytes)?;
    fs::rename(draft, path)
}

/// Removes a file, if it exists.
pub fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_private_and_can_be_replaced_and_removed() {
        let folder = std::env::temp_dir().join(format!("orbit-music-{}", std::process::id()));
        let path = folder.join("file.json");
        assert_eq!(read(&path).unwrap(), None);

        for contents in [b"first", b"other"] {
            write(&path, contents).unwrap();
            assert_eq!(read(&path).unwrap().unwrap(), contents);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);

            let link = folder.join("link.json");
            symlink(&path, &link).unwrap();
            write(&link, b"through the link").unwrap();
            assert_eq!(read(&path).unwrap().unwrap(), b"through the link");
            assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
            remove(&link).unwrap();
        }

        remove(&path).unwrap();
        remove(&path).unwrap();
        assert_eq!(read(&path).unwrap(), None);
        fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn a_folder_moves_once_and_replaces_nothing() {
        let base = std::env::temp_dir().join(format!("orbit-music-move-{}", std::process::id()));
        let (old, new) = (base.join("old"), base.join("new"));
        fs::create_dir_all(&base).unwrap();
        move_folder(&old, &new).unwrap();
        assert!(!new.exists());

        write(&old.join("file"), b"kept").unwrap();
        move_folder(&old, &new).unwrap();
        assert!(!old.exists());
        assert_eq!(read(&new.join("file")).unwrap().unwrap(), b"kept");

        write(&old.join("file"), b"other").unwrap();
        move_folder(&old, &new).unwrap();
        assert_eq!(read(&new.join("file")).unwrap().unwrap(), b"kept");
        fs::remove_dir_all(base).unwrap();
    }
}
