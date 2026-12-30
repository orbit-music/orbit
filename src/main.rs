//! Orbit Music, a desktop music client.
//!
//! Code is grouped by feature: [`player`], [`sidebar`], [`library`] and [`account`] each keep their
//! own state, commands and views. [`home`] is the first page, [`search`] finds music, [`onboarding`]
//! welcomes new people and [`settings`] is what can be changed about the app. [`spotify`] talks to
//! Spotify and knows nothing of the interface, and [`youtube`] has the audio for Free accounts. [`lyrics`] is the
//! screen for singing along, with words from Spotify, [`lrclib`] or [`amll`]. [`app`] starts everything and
//! composes the window, [`theme`] colors it, [`ui`] holds the visual pieces more than one feature
//! uses, [`config`] keeps files, and [`local`] what
//! the person does not want to save on Spotify.

// A finished app on Windows opens no console next to its window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod account;
mod amll;
mod app;
mod config;
mod home;
mod library;
mod local;
mod lrclib;
mod lyrics;
mod onboarding;
mod player;
mod search;
mod settings;
mod sidebar;
mod spotify;
mod theme;
mod ui;
mod youtube;

/// What the app is called.
const NAME: &str = "Orbit Music";

fn main() {
    // Problems only, unless RUST_LOG asks for more. Fonts are looked for that may not exist or have
    // no letters, which is fine, but the text systems warn about each.
    let filter = env_logger::Env::default()
        .default_filter_or("warn,gpui::text_system=error,gpui_platform_apple::text_system=error");
    env_logger::Builder::from_env(filter).init();
    config::adopt_former_folder();
    app::run();
}
