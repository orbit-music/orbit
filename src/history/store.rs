use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use chrono::Utc;
use gpui_kit::{App, Context, Entity, Task, Window, prelude::*};

use super::{
    listening::Listening,
    plays::{Play, Plays},
};
use crate::{
    library::{Library, say_with_undo},
    player::Playback,
    spotify::Song,
    ui::Warning,
};

/// Playback changes several times a second while music plays. After a longer break, the computer
/// may have been asleep.
const LONGEST_MOMENT: Duration = Duration::from_secs(5);

/// Notes what is listened to, also while no window shows it.
pub struct History {
    library: Entity<Library>,
    playback: Entity<Playback>,
    plays: Plays,
    /// Who is or was signed in.
    username: Option<String>,
    listening: Option<Listening>,
    /// When the music was last seen to move.
    moved: Option<Instant>,
    /// What is known about songs that were played, or nothing for those that are gone.
    songs: HashMap<String, Option<Song>>,
    asked: HashSet<String>,
    /// Spotify did not answer.
    failed: bool,
    saving: Task<()>,
}

impl History {
    pub fn new(
        library: Entity<Library>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&playback, |this, _, cx| this.listen(cx))
            .detach();
        cx.observe(&library, |this, _, cx| this.recognize(cx))
            .detach();
        cx.on_app_quit(|this, _| {
            if this
                .listening
                .as_ref()
                .is_some_and(|one| one.play().is_some())
            {
                this.plays.save();
            }
            std::future::ready(())
        })
        .detach();
        Self {
            library,
            playback,
            plays: Plays::load(),
            username: None,
            listening: None,
            moved: None,
            songs: HashMap::new(),
            asked: HashSet::new(),
            failed: false,
            saving: Task::ready(()),
        }
    }

    fn recognize(&mut self, cx: &mut Context<Self>) {
        let username = self.library.read(cx).username();
        if self.username != username {
            self.username = username;
            self.listening = None;
            cx.notify();
        }
    }

    /// The latest are last.
    pub fn plays(&self) -> &[Play] {
        let username = self.username.as_deref();
        username.map_or(&[], |username| self.plays.of(username))
    }

    fn listen(&mut self, cx: &mut Context<Self>) {
        let playback = self.playback.read(cx);
        let (position, moves) = (playback.progress(), playback.is_moving());
        let track = playback.track();
        let track = track.filter(|track| track.uri().starts_with("spotify:track:"));
        let is_same = match (&self.listening, track) {
            (Some(old), Some(track)) => old.uri() == &**track.uri() && !old.begins_again(position),
            (None, None) => return,
            _ => false,
        };
        if !is_same {
            let next = track.map(|track| Listening::new(track.uri().to_string(), track.duration));
            let last = std::mem::replace(&mut self.listening, next);
            if last.is_some_and(|last| last.play().is_some()) {
                // Now it is known how much of it was heard.
                self.save(cx);
            }
        }
        let now = Instant::now();
        let before = std::mem::replace(&mut self.moved, moves.then_some(now));
        let (Some(listening), Some(username)) = (&mut self.listening, &self.username) else {
            return;
        };
        let moment = match before {
            Some(before) if moves && is_same => (now - before).min(LONGEST_MOMENT),
            _ => Duration::ZERO,
        };
        let is_new = listening.play().is_none();
        listening.hear(moment.as_secs_f32(), position, Utc::now().timestamp());
        if let Some(play) = listening.play() {
            self.plays.put(username, play);
            if is_new {
                self.save(cx);
                cx.notify();
            }
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let plays = self.plays.clone();
        let last = std::mem::replace(&mut self.saving, Task::ready(()));
        self.saving = cx.background_spawn(async move {
            // One after another, or an older version could be the one that stays.
            last.await;
            plays.save();
        });
    }

    /// Asks before forgetting everything this person played.
    pub fn ask_to_clear(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let this = this.clone();
        Warning {
            title: t!("Clear your listening history?").into(),
            detail: t!("History and My Week start over. Your songs and playlists stay.").into(),
            action: t!("Clear"),
            harmful: true,
        }
        .open(window, cx, move |_, cx| this.update(cx, Self::clear));
    }

    /// Offers a way to take that back.
    fn clear(&mut self, cx: &mut Context<Self>) {
        let Some(username) = self.username.clone() else {
            return;
        };
        let cleared = self.plays.clear(&username);
        if cleared.is_empty() {
            return;
        }
        // Or the song that is on would be back a moment later.
        self.listening = None;
        self.save(cx);
        cx.notify();
        let this = cx.weak_entity();
        self.library.update(cx, |_, cx| {
            say_with_undo(t!("Cleared your history"), cx, move |cx| {
                let _ = this.update(cx, |this, cx| {
                    this.plays.restore(&username, cleared);
                    this.save(cx);
                    cx.notify();
                });
            });
        });
    }

    /// What is known about the songs that were asked for.
    pub fn songs(&self) -> &HashMap<String, Option<Song>> {
        &self.songs
    }

    pub fn has_failed(&self) -> bool {
        self.failed
    }

    /// Lets the next page ask for what Spotify did not answer.
    pub fn ask_again(&mut self) {
        self.failed = false;
    }

    /// Fetches the titles of these songs, unless that was done before.
    pub fn look_up<'a>(&mut self, uris: impl Iterator<Item = &'a str>, cx: &mut Context<Self>) {
        if !self.library.read(cx).is_connected() {
            return;
        }
        let mut missing = Vec::new();
        for uri in uris {
            if !self.songs.contains_key(uri) && self.asked.insert(uri.to_owned()) {
                missing.push(uri.to_owned());
            }
        }
        if missing.is_empty() {
            return;
        }
        let songs = self
            .library
            .update(cx, |library, cx| library.songs(missing.clone(), cx));
        cx.spawn(async move |this, cx| {
            let songs = songs.await;
            let _ = this.update(cx, |this, cx| {
                for uri in &missing {
                    this.asked.remove(uri);
                }
                match songs {
                    Ok(songs) => this.songs.extend(missing.into_iter().zip(songs)),
                    Err(error) => {
                        log::error!("Could not load the titles of played songs: {error}");
                        this.failed = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
