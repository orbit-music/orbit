//! Looks for a newer version of the app, and gets it.

use std::time::Duration;

use gpui_kit::{
    App, Context, Entity, Global, Pixels, Task, base::Button as Pressable, component::ActiveTheme,
    prelude::*, px,
};
use tokio::{sync::watch, time::timeout};

use super::popup::{side_button, side_icon};
use crate::{
    releases::{Problem, Progress, Release, latest},
    spotify::spawn,
    ui::{Glyph, loading_ring, progress_ring},
    update,
};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const GITHUB: &str = "https://github.com/";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// How long looking may take.
const PATIENCE: Duration = Duration::from_secs(12);
/// How often the progress shown moves on.
const TICK: Duration = Duration::from_millis(100);

/// Whether there is a newer version, and how far getting it is. It goes on when the settings close.
pub struct Updates {
    state: State,
    task: Task<()>,
}

enum State {
    Unknown,
    Looking,
    LookingFailed,
    /// No version was published so far.
    Nothing,
    Latest,
    Newer(Release),
    Getting(Progress),
    /// Trying again may help.
    GettingFailed(Release),
    /// This copy cannot be replaced from here.
    OnlyOnline,
}

struct Shared(Entity<Updates>);

impl Global for Shared {}

impl Updates {
    pub fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(Shared(updates)) = cx.try_global() {
            return updates.clone();
        }
        let updates = cx.new(|_| Self {
            state: State::Unknown,
            task: Task::ready(()),
        });
        cx.set_global(Shared(updates.clone()));
        updates
    }

    fn set(&mut self, state: State, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    /// Does what the button says.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        match &self.state {
            State::Looking | State::Getting(_) => {}
            State::Newer(release) | State::GettingFailed(release) if update::is_possible() => {
                self.get(release.clone(), cx);
            }
            State::Newer(_) | State::GettingFailed(_) | State::OnlyOnline => cx.open_url(&page()),
            State::Unknown | State::LookingFailed | State::Nothing | State::Latest => self.look(cx),
        }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.set(State::Looking, cx);
        let found = spawn(async {
            let repository = REPOSITORY.trim_start_matches(GITHUB);
            let found = timeout(PATIENCE, latest(repository)).await;
            Ok(found.unwrap_or_else(|_| Err(Problem::Download("no answer in time".into()))))
        });
        self.task = cx.spawn(async move |this, cx| {
            let found = found.await.map_err(|error| error.to_string());
            let found = found.and_then(|found| found.map_err(|problem| problem.to_string()));
            let state = match found {
                Ok(None) => State::Nothing,
                Ok(Some(release)) if is_newer(&release.tag_name, CURRENT) => State::Newer(release),
                Ok(Some(_)) => State::Latest,
                Err(problem) => {
                    log::warn!("Could not look for updates: {problem}");
                    State::LookingFailed
                }
            };
            let _ = this.update(cx, |this, cx| this.set(state, cx));
        });
    }

    /// Gets this version and opens the app again with it.
    fn get(&mut self, release: Release, cx: &mut Context<Self>) {
        log::info!("Updating from {CURRENT} to {}", release.version());
        self.set(State::Getting(Progress::Beginning), cx);
        let (sender, mut progress) = watch::channel(Progress::default());
        let wanted = release.clone();
        let work = spawn(async move { Ok(update::install(wanted, sender).await) });
        self.task = cx.spawn(async move |this, cx| {
            // Over once the work is, which has the other end.
            while progress.changed().await.is_ok() {
                let now = *progress.borrow_and_update();
                let _ = this.update(cx, |this, cx| this.set(State::Getting(now), cx));
                cx.background_executor().timer(TICK).await;
            }
            let outcome = match work.await {
                Ok(Ok(next)) => cx
                    .update(|cx| update::restart(next, cx))
                    .map_err(Problem::from),
                Ok(Err(problem)) => Err(problem),
                Err(error) => Err(Problem::Other(error.to_string())),
            };
            let Err(problem) = outcome else { return };
            log::error!("Could not update: {problem}");
            let state = match problem {
                Problem::Download(_) => State::GettingFailed(release),
                Problem::Other(_) => State::OnlyOnline,
            };
            let _ = this.update(cx, |this, cx| this.set(state, cx));
        });
    }
}

/// Looks for a newer version, and gets it. It always says what comes next.
pub fn update_button(updates: &Entity<Updates>, cx: &App) -> Pressable {
    const ICON: Pixels = px(16.);
    let (glyph, label) = match &updates.read(cx).state {
        State::Unknown => (Glyph::Refresh, t!("Check for updates").to_owned()),
        State::Looking => (Glyph::Refresh, t!("Checking…").to_owned()),
        State::LookingFailed | State::GettingFailed(_) => {
            (Glyph::Refresh, t!("Failed, try again").to_owned())
        }
        State::Nothing => (Glyph::Check, t!("No updates yet").to_owned()),
        State::Latest => (Glyph::Check, t!("Up to date").to_owned()),
        State::Newer(release) => (
            Glyph::Download,
            t!("Get {version}", version = release.version()),
        ),
        State::Getting(_) => (Glyph::Download, t!("Updating…").to_owned()),
        State::OnlyOnline => (Glyph::Download, t!("Get it on GitHub").to_owned()),
    };
    let theme = cx.theme();
    let (bright, muted) = (theme.foreground, theme.muted_foreground);
    let ring = match &updates.read(cx).state {
        State::Looking => Some(loading_ring("looking", muted, cx)),
        State::Getting(progress) => Some(progress_ring("getting", progress.share(), bright, cx)),
        _ => None,
    };
    let is_busy = ring.is_some();
    let is_bright = matches!(
        updates.read(cx).state,
        State::Newer(_) | State::Getting(_) | State::OnlyOnline
    );
    let icon = match ring {
        Some(ring) => ring.size(ICON).flex_none().into_any_element(),
        None => side_icon(glyph).into_any_element(),
    };
    let updates = updates.clone();
    side_button("updates", label.clone(), cx)
        .when(!is_busy, |this| {
            this.on_click(move |_, _, cx| updates.update(cx, Updates::go_on))
        })
        .when(is_bright, |this| this.text_color(bright))
        .child(icon)
        .child(label)
}

/// Where people get the newest version themselves.
fn page() -> String {
    format!("{REPOSITORY}/releases/latest")
}

fn is_newer(tag: &str, current: &str) -> bool {
    numbers(tag) > numbers(current)
}

/// The three numbers of a version such as `v1.2.3`.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let version = version.trim_start_matches('v');
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_is_newer() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("v0.10.0", "0.9.0"));
        assert!(!is_newer("v1.0.0", "1.0.0"));
        assert!(!is_newer("v0.9.9", "1.0.0"));
    }

    #[test]
    fn a_tag_that_is_no_version_is_not_an_update() {
        for tag in ["nightly", "v1", "v2.0.0.1", "v2.0.0-beta", ""] {
            assert!(!is_newer(tag, "0.1.0"), "{tag}");
        }
    }

    #[test]
    fn this_version_can_be_compared() {
        assert!(numbers(CURRENT).is_some());
        assert!(REPOSITORY.starts_with(GITHUB));
    }
}
