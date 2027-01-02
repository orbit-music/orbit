//! Getting what playing from YouTube takes, which is the same wherever the person starts it.

use std::time::{Duration, Instant};

use gpui_kit::{App, Context, Task};
use tokio::sync::watch;

use super::{Account, Status};
use crate::{
    library::say,
    releases::{Problem, Progress},
    spotify::{MusicSource, Obstacle, spawn},
    youtube,
};

/// How often the progress shown moves on.
const TICK: Duration = Duration::from_millis(100);
/// How long a download runs before it says how fast it is.
const SETTLED: Duration = Duration::from_secs(2);

#[derive(Default)]
pub enum Setup {
    #[default]
    Idle,
    Running(Download),
    /// What went wrong, for the person.
    Failed(&'static str),
}

/// A download under way.
pub struct Download {
    progress: Progress,
    /// When the first bytes came.
    since: Option<Instant>,
    #[expect(dead_code, reason = "stops when dropped")]
    task: Task<()>,
}

impl Download {
    pub fn progress(&self) -> Progress {
        self.progress
    }

    fn advance(&mut self, progress: Progress) {
        self.progress = progress;
        if matches!(progress, Progress::Downloading { .. }) {
            self.since.get_or_insert_with(Instant::now);
        }
    }

    /// How long the download still takes, in words, once there is an idea of it.
    pub fn time_left(&self) -> Option<String> {
        let Progress::Downloading { done, total } = self.progress else {
            return None;
        };
        let elapsed = self.since?.elapsed();
        (elapsed >= SETTLED).then(|| in_words(remaining(done, total, elapsed.as_secs_f32())))
    }
}

/// In seconds, if it goes on like this.
fn remaining(done: u64, total: u64, elapsed: f32) -> f32 {
    total.saturating_sub(done) as f32 * elapsed / done.max(1) as f32
}

/// Rounded, as a number that jumps around says less.
fn in_words(seconds: f32) -> String {
    match seconds.ceil() as u32 {
        0..=5 => t!("A few seconds left").into(),
        seconds @ 6..=55 => t!(
            "About {count} seconds left",
            count = seconds.next_multiple_of(5)
        ),
        56..=90 => t!("About a minute left").into(),
        seconds => t!("About {count} minutes left", count = (seconds + 30) / 60),
    }
}

impl Account {
    /// Whether only the download is missing to play music.
    pub fn needs_setup(&self, cx: &App) -> bool {
        self.obstacle(cx) == Some(Obstacle::NeedsDownloader)
    }

    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    /// Downloads yt-dlp and begins to play with it. It goes on whatever is in view.
    pub fn set_up_playback(&mut self, cx: &mut Context<Self>) {
        if matches!(self.setup, Setup::Running(..)) {
            return;
        }
        let (sender, mut progress) = watch::channel(Progress::default());
        let work = spawn(async move { Ok(youtube::install(sender).await) });
        let task = cx.spawn(async move |this, cx| {
            // Over once the work is, which has the other end.
            while progress.changed().await.is_ok() {
                let now = *progress.borrow_and_update();
                let _ = this.update(cx, |this, cx| {
                    if let Setup::Running(download) = &mut this.setup {
                        download.advance(now);
                        this.tell_player(cx);
                    }
                });
                cx.background_executor().timer(TICK).await;
            }
            let outcome = match work.await {
                Ok(Ok(())) => Setup::Idle,
                Ok(Err(problem)) => failed(problem),
                Err(error) => failed(Problem::Other(error.to_string())),
            };
            let is_awaited = this
                .read_with(cx, |this, cx| this.playback.read(cx).has_wish())
                .unwrap_or_default();
            if matches!(outcome, Setup::Idle)
                && let Ok(ready) = this.update(cx, Self::look_for_downloader)
            {
                ready.await;
            }
            let _ = this.update(cx, |this, cx| {
                let has_failed = matches!(outcome, Setup::Failed(_));
                this.setup = outcome;
                this.tell_player(cx);
                if is_awaited {
                    // The song begins to play, or a popup says why not.
                    if has_failed {
                        this.playback
                            .update(cx, |playback, cx| playback.ask_again(cx));
                    }
                    return;
                }
                let text = if has_failed {
                    t!("The download didn't work. Press play to try again.")
                } else {
                    t!("Ready to play")
                };
                this.library.update(cx, |_, cx| say(text, cx));
            });
        });
        self.setup = Setup::Running(Download {
            progress: Progress::default(),
            since: None,
            task,
        });
        self.tell_player(cx);
    }

    /// Deletes yt-dlp again. Without it, nothing plays from YouTube.
    pub fn remove_setup(&mut self, cx: &mut Context<Self>) {
        let removed = spawn(async { Ok(youtube::remove().await) });
        cx.spawn(async move |this, cx| {
            if let Ok(Err(problem)) = removed.await {
                log::error!("Could not remove yt-dlp: {problem}");
            }
            let _ = this.update(cx, |this, cx| {
                let is_needed = matches!(&this.status, Status::SignedIn(user)
                    if user.source == MusicSource::YouTube);
                // The person may also have installed it themselves.
                if is_needed && !youtube::is_available() {
                    this.playback.update(cx, |playback, cx| {
                        playback.obstruct(Obstacle::NeedsDownloader, cx);
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cancel_setup(&mut self, cx: &mut Context<Self>) {
        self.setup = Setup::Idle;
        self.playback
            .update(cx, |playback, _| playback.forget_wish());
        self.tell_player(cx);
    }

    /// The player shows how far it is, too.
    fn tell_player(&self, cx: &mut Context<Self>) {
        let share = match &self.setup {
            Setup::Running(download) => Some(download.progress().share()),
            _ => None,
        };
        self.playback
            .update(cx, |playback, cx| playback.set_preparing(share, cx));
        cx.notify();
    }
}

fn failed(problem: Problem) -> Setup {
    log::error!("Could not set up yt-dlp: {problem}");
    Setup::Failed(match problem {
        Problem::Download(_) => t!("Check your internet connection and try again"),
        Problem::Other(_) => t!("It could not be set up on this computer"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_left_follows_from_the_speed() {
        assert_eq!(remaining(25, 100, 5.), 15.);
        assert_eq!(remaining(100, 100, 5.), 0.);
    }

    #[test]
    fn the_time_left_is_rounded() {
        assert_eq!(in_words(0.2), "A few seconds left");
        assert_eq!(in_words(12.3), "About 15 seconds left");
        assert_eq!(in_words(55.), "About 55 seconds left");
        assert_eq!(in_words(70.), "About a minute left");
        assert_eq!(in_words(125.), "About 2 minutes left");
    }
}
