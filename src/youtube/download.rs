//! Getting audio with yt-dlp.

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use tokio::{process::Command, time::timeout};

use super::{Error, install};

const PATIENCE: Duration = Duration::from_secs(60);
/// AAC at 44.1 kHz, which is what the audio output plays. YouTube has 140 for nearly everything.
const FORMAT: &str = "140/bestaudio[ext=m4a][asr=44100]";
/// Where programs get installed that an app opened from the Dock is not told about.
#[cfg(unix)]
const MORE_FOLDERS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
#[cfg(not(unix))]
const MORE_FOLDERS: [&str; 0] = [];

/// Whether audio can be downloaded at all.
pub fn is_available() -> bool {
    program().is_some()
}

pub async fn audio(video: &str) -> Result<Arc<[u8]>, Error> {
    let mut command = Command::new(program().ok_or(Error::NoDownloader)?);
    if let Some(installed) = install::installed() {
        let mut engine = OsString::from("quickjs:");
        engine.push(installed.engine);
        command.arg("--js-runtimes").arg(engine);
    }
    command
        .args([
            "--ignore-config",
            "--no-playlist",
            "--quiet",
            "--no-warnings",
        ])
        // For YouTube, yt-dlp needs one of these. It only looks for Deno by itself.
        .args(["--js-runtimes", "deno", "--js-runtimes", "node"])
        .args(["--format", FORMAT, "--output", "-", "--"])
        .arg(format!("https://www.youtube.com/watch?v={video}"))
        .env("PATH", search_path())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(super::NO_WINDOW);

    let output = timeout(PATIENCE, command.output())
        .await
        .map_err(|_| Error::Failed("yt-dlp took too long".into()))?
        .map_err(|error| Error::Failed(format!("yt-dlp did not start: {error}")))?;
    if !output.status.success() || output.stdout.is_empty() {
        return Err(problem(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(output.stdout.into())
}

fn problem(message: &str) -> Error {
    if message.contains("not a bot") {
        return Error::Refused;
    }
    let last = message.lines().rfind(|line| !line.trim().is_empty());
    Error::Failed(last.unwrap_or("yt-dlp returned nothing").trim().to_owned())
}

/// The one that the app got and keeps up to date, or else one that the person installed.
fn program() -> Option<PathBuf> {
    if let Some(installed) = install::installed() {
        return Some(installed.yt_dlp);
    }
    let name = Path::new("yt-dlp").with_extension(env::consts::EXE_EXTENSION);
    folders()
        .into_iter()
        .map(|folder| folder.join(&name))
        .find(|path| path.is_file())
}

fn folders() -> Vec<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<_> = env::split_paths(&path).collect();
    folders.extend(MORE_FOLDERS.map(PathBuf::from));
    folders.extend(env::home_dir().map(|home| home.join(".local/bin")));
    folders
}

fn search_path() -> OsString {
    env::join_paths(folders()).unwrap_or_else(|_| env::var_os("PATH").unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_check_is_told_apart_from_other_problems() {
        let check = "ERROR: [youtube] x: Sign in to confirm you’re not a bot. Use --cookies";
        assert_eq!(problem(check), Error::Refused);
        assert_eq!(
            problem("something\nERROR: Video unavailable\n\n"),
            Error::Failed("ERROR: Video unavailable".into())
        );
        assert!(matches!(problem(""), Error::Failed(_)));
    }
}
