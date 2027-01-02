//! Orbit Music, a desktop music client.
//!
//! Code is grouped by feature: [`player`], [`sidebar`], [`library`] and [`account`] each keep their
//! own state, commands and views. [`home`] is the first page, [`search`] finds music, [`onboarding`]
//! welcomes new people and [`settings`] is what can be changed about the app. [`spotify`] talks to
//! Spotify and knows nothing of the interface, and [`youtube`] has the audio for Free accounts. [`lyrics`] is the
//! screen for singing along, with words from Spotify, [`lrclib`] or [`amll`]. [`app`] starts everything and
//! composes the window, [`theme`] colors it, [`ui`] holds the visual pieces more than one feature
//! uses, [`history`] knows what was played, [`config`] keeps files, [`logging`] writes down problems,
//! [`language`] has the
//! texts in other languages, [`releases`] downloads programs from GitHub, [`update`] replaces the app with a newer version, and [`local`] has what the person
//! does not want to save on Spotify.

// A finished app on Windows opens no console next to its window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// First, because its macros are used everywhere.
#[macro_use]
mod language;

mod account;
mod amll;
mod app;
mod config;
mod history;
mod home;
mod library;
mod local;
mod logging;
mod lrclib;
mod lyrics;
mod onboarding;
mod player;
mod releases;
mod search;
mod settings;
mod sidebar;
mod spotify;
mod theme;
mod ui;
mod update;
mod youtube;

/// What the app is called.
const NAME: &str = "Orbit Music";

fn main() {
    logging::init();
    config::adopt_former_folder();
    app::run();
}
