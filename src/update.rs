//! Replaces the app with a newer version and opens it again.
//!
//! On macOS, the new app takes the place of the old one. On Windows, the installer does that after
//! the app has quit, and opens it again. On Linux, the AppImage is replaced. A `.deb` belongs to the
//! system, which asks for a password, so that one is left to the person.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
};

use gpui_kit::App;
use tokio::sync::watch;
use uuid::Uuid;

use crate::releases::{Problem, Progress, Release, download};

/// What the folder of an unfinished update begins with. Hidden, as it can be next to the app.
const DRAFT: &str = ".orbit-update-";

/// Where the app is, and so how it is replaced.
enum Place {
    /// The folder that is an app on macOS.
    Bundle(PathBuf),
    /// Wherever the installer for Windows put it.
    Installed,
    AppImage(PathBuf),
}

/// What is left to do once everything is there.
#[derive(Debug)]
pub enum Next {
    /// It was replaced already.
    Reopen(PathBuf),
    /// The installer replaces it once it has quit.
    Install(PathBuf),
}

impl Place {
    /// Nothing if this copy cannot be replaced, such as one that was built by hand.
    fn find() -> Option<Self> {
        let program = env::current_exe().ok()?;
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            bundle(&program).map(Place::Bundle)
        } else if cfg!(all(windows, target_arch = "x86_64")) {
            let uninstaller = program.with_file_name("unins000.exe");
            uninstaller.is_file().then_some(Place::Installed)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            // Programs started from another AppImage know that one.
            let contents = env::var_os("APPDIR")?;
            let image = PathBuf::from(env::var_os("APPIMAGE")?);
            (program.starts_with(contents) && image.is_file()).then_some(Place::AppImage(image))
        } else {
            None
        }
    }

    /// What the download is called. The scripts that build the app give it this name.
    fn file(&self, version: &str) -> String {
        let system = match self {
            Place::Bundle(_) => "mac-arm64.dmg",
            Place::Installed => "windows-x64-setup.exe",
            Place::AppImage(_) => "linux-x86_64.AppImage",
        };
        format!("Orbit-Music-{version}-{system}")
    }

    /// Where the new one gets ready. Next to the old one, so that they can trade places at once.
    fn folder(&self) -> PathBuf {
        match self {
            Place::Bundle(path) | Place::AppImage(path) => {
                path.parent().unwrap_or(Path::new("/")).to_owned()
            }
            Place::Installed => env::temp_dir(),
        }
    }

    fn replace(self, bytes: &[u8], draft: Draft) -> Result<Next, Problem> {
        match self {
            Place::Bundle(app) => {
                let new = unpack(bytes, &draft.0)?;
                trade(&new, &app, &draft.0.join("Old.app"))?;
                Ok(Next::Reopen(app))
            }
            Place::Installed => {
                let installer = draft.keep().join("setup.exe");
                fs::write(&installer, bytes)?;
                Ok(Next::Install(installer))
            }
            Place::AppImage(image) => {
                let new = draft.0.join("new");
                fs::write(&new, bytes)?;
                // May be started by the same people as the old one.
                fs::set_permissions(&new, fs::metadata(&image)?.permissions())?;
                fs::rename(&new, &image)?;
                Ok(Next::Reopen(image))
            }
        }
    }
}

/// Whether [`install`] can work for this copy of the app.
pub fn is_possible() -> bool {
    Place::find().is_some()
}

/// Downloads this version and gets it ready. Dropping this cancels the download.
pub async fn install(release: Release, progress: watch::Sender<Progress>) -> Result<Next, Problem> {
    let place = Place::find().ok_or_else(|| Problem::Other("nothing to replace".into()))?;
    let asset = release.asset(&place.file(release.version()))?;
    // Before the download, as the person may not be allowed to change anything there.
    let draft = Draft::new(&place.folder())?;
    let total = asset.size;
    let bytes = download(asset, |done| {
        progress.send_replace(Progress::Downloading { done, total });
    });
    let bytes = bytes.await?;
    progress.send_replace(Progress::Preparing);
    let replaced = tokio::task::spawn_blocking(move || place.replace(&bytes, draft));
    let replaced = replaced.await;
    replaced.map_err(|error| Problem::Other(error.to_string()))?
}

/// Quits the app, as if the person did, and opens the new one.
pub fn restart(next: Next, cx: &mut App) -> io::Result<()> {
    match next {
        Next::Reopen(path) => {
            cx.set_restart_path(path);
            cx.restart();
        }
        Next::Install(installer) => {
            // Shows how far it is, but asks nothing. It waits for this process to end.
            Command::new(installer)
                .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
                .arg(format!("/after={}", process::id()))
                .spawn()?;
            cx.quit();
        }
    }
    Ok(())
}

/// The app that this program is in.
fn bundle(program: &Path) -> Option<PathBuf> {
    let app = program.ancestors().nth(3)?;
    let is_app = app.extension().is_some_and(|extension| extension == "app");
    // macOS runs apps that were never moved from where they were downloaded as a copy elsewhere.
    let is_copy = app
        .components()
        .any(|part| part.as_os_str() == "AppTranslocation");
    (is_app && !is_copy).then(|| app.to_owned())
}

/// Takes the app out of a disk image.
fn unpack(image: &[u8], folder: &Path) -> Result<PathBuf, Problem> {
    let file = folder.join("Orbit.dmg");
    fs::write(&file, image)?;
    let new = folder.join("Orbit.app");
    let mounted = Mounted::new(&file, folder.join("image"))?;
    run(Command::new("/usr/bin/ditto")
        .arg(mounted.0.join("Orbit.app"))
        .arg(&new))?;
    drop(mounted);
    // All of it has to be there.
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(&new))?;
    Ok(new)
}

/// Puts the new one where the old one is. If that fails, the old one stays.
fn trade(new: &Path, place: &Path, old: &Path) -> io::Result<()> {
    fs::rename(place, old)?;
    fs::rename(new, place).inspect_err(|_| {
        if let Err(error) = fs::rename(old, place) {
            log::error!("Could not put the old version back: {error}");
        }
    })
}

/// A disk image that is open until this is dropped.
struct Mounted(PathBuf);

impl Mounted {
    fn new(image: &Path, at: PathBuf) -> Result<Self, Problem> {
        fs::create_dir(&at)?;
        run(Command::new("/usr/bin/hdiutil")
            .args(["attach", "-nobrowse", "-readonly", "-noautoopen"])
            .arg("-mountpoint")
            .arg(&at)
            .arg(image))?;
        Ok(Self(at))
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        let closed = run(Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force"])
            .arg(&self.0));
        if let Err(problem) = closed {
            log::warn!("Could not close the disk image: {problem}");
        }
    }
}

fn run(command: &mut Command) -> Result<(), Problem> {
    let output = command.stdin(Stdio::null()).output()?;
    if output.status.success() {
        return Ok(());
    }
    let program = command.get_program().display();
    let reason = String::from_utf8_lossy(&output.stderr);
    Err(Problem::Other(format!("{program}: {}", reason.trim())))
}

/// A folder that is gone again once the update is over.
struct Draft(PathBuf);

impl Draft {
    /// Also removes what an update left behind that never got to its end.
    fn new(parent: &Path) -> io::Result<Self> {
        for entry in fs::read_dir(parent)?.flatten() {
            if entry.file_name().to_string_lossy().starts_with(DRAFT) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        let folder = parent.join(format!("{DRAFT}{}", Uuid::new_v4()));
        fs::create_dir(&folder)?;
        Ok(Self(folder))
    }

    /// Leaves the folder for the installer. The next update removes it.
    fn keep(self) -> PathBuf {
        let mut this = std::mem::ManuallyDrop::new(self);
        std::mem::take(&mut this.0)
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> PathBuf {
        let folder = env::temp_dir().join(format!("orbit-update-test-{}", Uuid::new_v4()));
        fs::create_dir(&folder).unwrap();
        folder
    }

    #[test]
    fn only_a_whole_app_can_be_replaced() {
        let app = |path: &str| bundle(Path::new(path));
        let program = "Contents/MacOS/Orbit";
        assert_eq!(
            app(&format!("/Applications/Orbit.app/{program}")),
            Some("/Applications/Orbit.app".into())
        );
        assert_eq!(app("/code/orbit/target/debug/Orbit"), None);
        let copy = "/private/var/folders/x/AppTranslocation/1/d/Orbit.app";
        assert_eq!(app(&format!("{copy}/{program}")), None);
    }

    #[test]
    fn downloads_are_called_what_the_scripts_call_them() {
        let builds = [
            (
                Place::Bundle("".into()),
                include_str!("../scripts/mac-dmg.sh"),
            ),
            (Place::Installed, include_str!("../scripts/windows-app.ps1")),
            (
                Place::AppImage("".into()),
                include_str!("../scripts/linux-app.sh"),
            ),
        ];
        for (place, script) in builds {
            let (sh, ps1) = ("$(scripts/version.sh)", "$version");
            let is_there = script.contains(&place.file(sh)) || script.contains(&place.file(ps1));
            assert!(is_there, "{}", place.file(ps1));
        }
    }

    #[test]
    fn the_old_one_stays_if_the_new_one_is_missing() {
        let folder = folder();
        let (new, place, old) = (folder.join("new"), folder.join("app"), folder.join("old"));
        fs::write(&place, "1").unwrap();
        assert!(trade(&new, &place, &old).is_err());
        assert_eq!(fs::read(&place).unwrap(), b"1");
        fs::write(&new, "2").unwrap();
        trade(&new, &place, &old).unwrap();
        assert_eq!(fs::read(&place).unwrap(), b"2");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_is_left_behind() {
        let folder = folder();
        fs::write(folder.join("song"), "").unwrap();
        let kept = Draft::new(&folder).unwrap().keep();
        assert!(kept.is_dir());
        let draft = Draft::new(&folder).unwrap();
        assert!(!kept.exists() && draft.0.is_dir());
        drop(draft);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
