use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{App, Context, Entity, Image, Rgba, SharedString, Task};

use super::{Playback, cover_colors::CoverColors};
use crate::{
    settings::{self, MatchSong},
    theme::{self, Appearance, Gradient, Palette},
};

/// How long the colors of the next song take to come in.
const CHANGE: Duration = Duration::from_millis(600);
/// How long the colors of the last song stay while the next one has no cover. It mostly comes
/// sooner, and some songs have none.
const COVER_WAIT: Duration = Duration::from_secs(3);

/// The colors of the song that plays, for a part of the app that may have them instead of the
/// theme's. They fade into those of the next one.
pub struct SongColors {
    playback: Entity<Playback>,
    /// Whether the person wants that here.
    wanted: fn(MatchSong) -> bool,
    followed: Followed,
    /// Those of the cover. Without them, the theme's are shown.
    colors: Option<CoverColors>,
    /// What `colors` were before, and since when they are not.
    before: Option<CoverColors>,
    changed: Option<Instant>,
    finding: Task<()>,
}

/// The song and cover that the colors are for, or will be soon. Nothing while they are the theme's.
type Followed = Option<(SharedString, Option<Arc<Image>>)>;

impl SongColors {
    pub fn new(
        playback: Entity<Playback>,
        wanted: fn(MatchSong) -> bool,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&playback, |this, _, cx| this.follow(cx))
            .detach();
        settings::observe_in_view(cx, |this, cx| this.follow(cx));
        let mut this = Self {
            playback,
            wanted,
            followed: None,
            colors: None,
            before: None,
            changed: None,
            finding: Task::ready(()),
        };
        this.follow(cx);
        this
    }

    /// Finds the colors of the cover when there is another one.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let track = self.playback.read(cx).track();
        let now = track
            .filter(|_| (self.wanted)(settings::get(cx).match_song))
            .map(|track| (track.uri().clone(), track.cover.clone()));
        if now == self.followed {
            return;
        }
        self.followed = now.clone();
        let Some((_, cover)) = now else {
            self.finding = Task::ready(());
            self.change(None, cx);
            return;
        };
        self.finding = cx.spawn(async move |this, cx| {
            let colors = match cover {
                Some(cover) => {
                    let colors = async move { CoverColors::new(&cover.bytes) };
                    cx.background_executor().spawn(colors).await
                }
                None => {
                    cx.background_executor().timer(COVER_WAIT).await;
                    None
                }
            };
            let _ = this.update(cx, |this, cx| this.change(colors, cx));
        });
    }

    fn change(&mut self, colors: Option<CoverColors>, cx: &mut Context<Self>) {
        if self.colors != colors {
            self.before = std::mem::replace(&mut self.colors, colors);
            self.changed = Some(Instant::now());
            cx.notify();
        }
    }

    /// How much of the colors from before is left.
    fn left(&self, cx: &App) -> Option<f32> {
        let since = self.changed.filter(|_| !cx.reduce_motion())?;
        let left = 1. - since.elapsed().as_secs_f32() / CHANGE.as_secs_f32();
        (left > 0.).then_some(left)
    }

    /// Whether they fade now, which takes more pictures.
    pub fn is_changing(&self, cx: &App) -> bool {
        self.left(cx).is_some()
    }

    /// The colors now: the theme's, or what is made of the cover's.
    pub fn blend(
        &self,
        of_theme: fn(&Palette) -> &Gradient,
        of_cover: fn(&CoverColors, Appearance) -> Gradient,
        cx: &App,
    ) -> Blend {
        let palette = theme::active(cx);
        let gradient = |colors: &Option<CoverColors>| match colors {
            Some(colors) => of_cover(colors, palette.appearance),
            None => of_theme(palette).clone(),
        };
        Blend {
            now: gradient(&self.colors),
            before: self.left(cx).map(|left| (gradient(&self.before), left)),
        }
    }
}

/// A gradient that may still be on its way from another one.
#[derive(Clone, PartialEq)]
pub struct Blend {
    now: Gradient,
    /// The colors that are on their way out, and how much of them is left.
    before: Option<(Gradient, f32)>,
}

impl Blend {
    /// The color at a place from 0 to 1.
    pub fn at(&self, place: f32) -> Rgba {
        let now = self.now.at(place);
        match &self.before {
            Some((before, left)) => theme::mix(now, before.at(place), *left),
            None => now,
        }
    }
}
