//! Where the login is kept between launches.
//!
//! Finished builds use the system's keychain. Development builds use a file only the owner can
//! read, because to macOS every rebuild is a different app, and it would ask for the keychain
//! password after each one.

use std::{io, path::PathBuf};

use gpui_kit::{App, Result, Task};

use crate::{config, spotify::Login};

const USE_KEYCHAIN: bool = !cfg!(debug_assertions);
const KEYCHAIN_ENTRY: &str = "https://accounts.spotify.com/orbit-music";

pub fn load(cx: &App) -> Task<Result<Option<Login>>> {
    if !USE_KEYCHAIN {
        return Task::ready(
            development_file()
                .and_then(|path| config::read(&path))
                .map(|saved| saved.and_then(|bytes| Login::from_bytes(&bytes)))
                .map_err(Into::into),
        );
    }
    let saved = cx.read_credentials(KEYCHAIN_ENTRY);
    cx.background_executor().spawn(async move {
        let saved = saved.await?;
        Ok(saved.and_then(|(_, bytes)| Login::from_bytes(&bytes)))
    })
}

pub fn save(login: &Login, cx: &App) -> Task<Result<()>> {
    if !USE_KEYCHAIN {
        let saved = development_file().and_then(|path| config::write(&path, &login.to_bytes()));
        return Task::ready(saved.map_err(Into::into));
    }
    cx.write_credentials(KEYCHAIN_ENTRY, "spotify", &login.to_bytes())
}

pub fn delete(cx: &App) -> Task<Result<()>> {
    if !USE_KEYCHAIN {
        return Task::ready(
            development_file()
                .and_then(|path| config::remove(&path))
                .map_err(Into::into),
        );
    }
    cx.delete_credentials(KEYCHAIN_ENTRY)
}

fn development_file() -> io::Result<PathBuf> {
    config::path("development-login.json")
}
