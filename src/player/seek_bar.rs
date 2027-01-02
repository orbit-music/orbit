use std::time::Duration;

use gpui_kit::{
    App, Bounds, Context, Entity, FocusHandle, Hsla, MouseMoveEvent, Pixels, Task, Window,
    base::{Slider, SliderIndicator, SliderTrack, Transition, transition},
    canvas,
    component::{ActiveTheme, slider::SliderState},
    div, fill, point,
    prelude::*,
    px, size,
};

use super::{Blend, CoverColors, Playback, SongColors, TogglePlay, spectrum::Spectrum};
use crate::{
    settings::{self, MatchSong},
    spotify::Meter,
};

/// The width of a bar, the distance from one to the next, and its height when it is quiet.
const BAR: f32 = 4.;
const SPACING: f32 = 7.;
const QUIET: f32 = 4.;
/// How much the pointer raises the bars, and how far around it.
const SWELL: f32 = 7.;
const SWELL_RADIUS: f32 = 56.;
/// How much the loudest sound raises a bar, and the highest any bar gets.
const SOUND: f32 = 24.;
const MAX_HEIGHT: f32 = 28.;
pub const HEIGHT: Pixels = px(MAX_PLAYHEAD);
/// The width of the playhead, and its height when it is quiet and at most. It grows with the bars
/// around it and stays taller than them, or it would get lost among them.
const PLAYHEAD: f32 = 3.;
const QUIET_PLAYHEAD: f32 = 14.;
const MAX_PLAYHEAD: f32 = 34.;
/// The time between pictures while the sound moves the bars. The display then shows 30 of them a
/// second, as it waits for its next turn.
const FRAME: Duration = Duration::from_millis(25);
/// The same while another window is in front.
const BACKGROUND_FRAME: Duration = Duration::from_millis(42);
/// The same while only the playhead moves, which is slow.
const SLOW_FRAME: Duration = Duration::from_millis(64);
/// The seek bar: a row of bars that are colored up to the playhead and swell under the pointer.
/// While music plays they show the sound, from the bass on the left to the high tones on the right.
///
/// GPUI Kit's slider supplies the behavior (dragging, arrow keys, accessibility); this draws it.
pub struct SeekBar {
    slider: Entity<SliderState>,
    playback: Entity<Playback>,
    focus: FocusHandle,
    hovered: bool,
    pointer_x: Pixels,
    spectrum: Spectrum,
    /// What it follows while muted.
    silence: Meter,
    next_frame: Task<()>,
    colors: Entity<SongColors>,
}

impl SeekBar {
    pub fn new(
        slider: Entity<SliderState>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&slider, |_, _, cx| cx.notify()).detach();
        settings::observe_in_view(cx, |_, cx| cx.notify());
        let wanted = |choice| choice != MatchSong::Off;
        let colors = cx.new(|cx| SongColors::new(playback.clone(), wanted, cx));
        cx.observe(&colors, |_, _, cx| cx.notify()).detach();
        Self {
            slider,
            playback,
            focus: cx.focus_handle().tab_stop(true),
            hovered: false,
            pointer_x: px(0.),
            spectrum: Spectrum::new(),
            silence: Meter::default(),
            next_frame: Task::ready(()),
            colors,
        }
    }

    /// How much the sound raises each bar now, and the playhead.
    fn follow_sound(&mut self, window: &Window, cx: &mut Context<Self>) -> (Vec<f32>, f32) {
        let settings = settings::get(cx);
        let playback = self.playback.read(cx);
        let meter = playback
            .meter()
            .filter(|_| settings.visualizer && !cx.reduce_motion());
        let mut wait = playback.is_playing().then_some(SLOW_FRAME);
        let mut sound = (Vec::new(), 0.);
        if let Some(meter) = meter {
            let is_heard = playback.audible_volume() > 0.;
            let meter = if is_heard { meter } else { &self.silence };
            let sensitivity = f32::from(settings.visualizer_sensitivity.min(100)) / 100.;
            let count = bars_in(f32::from(window.viewport_size().width));
            self.spectrum
                .update(meter, count, sensitivity, self.progress(cx));
            if playback.is_playing() || !self.spectrum.is_flat() {
                // Often it is next to what the person is working in, where it need not be as smooth.
                let active = window.is_window_active();
                wait = Some(if active { FRAME } else { BACKGROUND_FRAME });
            }
            sound = (self.spectrum.heights(), self.spectrum.at_playhead());
        }
        if self.colors.read(cx).is_changing(cx) {
            wait = Some(FRAME);
        }
        if let Some(wait) = wait
            && !cx.reduce_motion()
        {
            self.next_frame = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            });
        }
        sound
    }

    /// How far the track is, from 0 to 1. The slider only finds out now and then.
    fn progress(&self, cx: &App) -> f32 {
        let playback = self.playback.read(cx);
        let duration = playback.duration();
        if duration > 0. {
            playback.position() / duration
        } else {
            0.
        }
    }
}

impl Render for SeekBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let swell = transition(
            "seek-swell",
            if self.hovered { 1. } else { 0. },
            Transition::new(cx.theme().motion.duration_normal),
            window,
            cx,
        );
        let focused = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let colors = self.colors.read(cx);
        let played = colors.blend(|theme| &theme.seek_bar, CoverColors::seek_bar, cx);
        let (sound, sound_at_playhead) = self.follow_sound(window, cx);
        let bars = Bars {
            sound,
            sound_at_playhead,
            progress: self.progress(cx),
            pointer_x: self.pointer_x,
            swell,
            played,
            playhead: if focused {
                cx.theme().ring
            } else {
                cx.theme().foreground
            },
            rest: cx.theme().scrollbar_thumb,
        };

        let slider = Slider::new(&self.slider)
            .accessibility_label(t!("Seek"))
            .track_focus(&self.focus)
            .w_full()
            .child(
                SliderTrack::new(&self.slider)
                    .w_full()
                    .h(HEIGHT)
                    .cursor_pointer()
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        this.pointer_x = event.position.x;
                        cx.notify();
                    }))
                    .child(
                        SliderIndicator::new(&self.slider)
                            .size_full()
                            .on_hover(cx.listener(|this, hovered, _, cx| {
                                this.hovered = *hovered;
                                cx.notify();
                            }))
                            .child(
                                canvas(
                                    |_, _, _| {},
                                    move |bounds, _, window, cx| bars.paint(bounds, window, cx),
                                )
                                .size_full(),
                            ),
                    ),
            );
        div()
            .flex_none()
            .w_full()
            .bg(cx.theme().status_bar)
            // A slider has no use for Space, but takes focus when it is dragged.
            .on_action(cx.listener(|this, _: &TogglePlay, _, cx| {
                this.playback.update(cx, |playback, cx| {
                    playback.toggle_play();
                    cx.notify();
                });
            }))
            .child(slider)
    }
}

struct Bars {
    sound: Vec<f32>,
    progress: f32,
    pointer_x: Pixels,
    swell: f32,
    played: Blend,
    playhead: Hsla,
    sound_at_playhead: f32,
    rest: Hsla,
}

impl Bars {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, _: &mut App) {
        let width = f32::from(bounds.size.width);
        let played = width * self.progress;
        let pointer = f32::from(self.pointer_x - bounds.origin.x);
        let bar = |window: &mut Window, x: f32, width: f32, height: f32, color: Hsla| {
            // Both halves get the same whole number of pixels, or the bar would wobble around its
            // middle as it grows.
            let half = window.pixel_snap(px(height / 2.));
            let origin = bounds.origin + point(px(x), bounds.size.height / 2. - half);
            let bar = Bounds::new(origin, size(px(width), half * 2.));
            window.paint_quad(fill(bar, color).corner_radii(px(width / 2.)));
        };

        let count = bars_in(width);
        // What is left over goes to both ends.
        let start = (width - count as f32 * SPACING + SPACING - BAR) / 2.;
        // None covers another, so none has to be put in front of the others.
        window.paint_layer(|window| {
            for ix in 0..count {
                let x = start + ix as f32 * SPACING;
                let middle = x + BAR / 2.;
                let sound = self.sound.get(ix).copied().unwrap_or(0.);
                let swell = SWELL * self.swell * swell_at(middle - pointer);
                let height = (QUIET + SOUND * sound + swell).min(MAX_HEIGHT);
                let color = if middle < played {
                    self.played.at(middle / played).into()
                } else {
                    // Brighter where it is louder, or the sound would hardly show on this side.
                    self.rest.blend(self.playhead.opacity(0.3 * sound))
                };
                bar(window, x, BAR, height, color);
            }
        });
        let playhead = (played - PLAYHEAD / 2.).clamp(0., (width - PLAYHEAD).max(0.));
        let height = QUIET_PLAYHEAD + (MAX_PLAYHEAD - QUIET_PLAYHEAD) * self.sound_at_playhead;
        bar(window, playhead, PLAYHEAD, height, self.playhead);
    }
}

/// How many bars fit in this width.
fn bars_in(width: f32) -> usize {
    (width / SPACING) as usize
}

/// How much a bar swells at this distance from the pointer: 1 under it, easing out to 0.
fn swell_at(distance: f32) -> f32 {
    let t = (1. - distance.abs() / SWELL_RADIUS).max(0.);
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_swell_only_near_the_pointer() {
        assert_eq!(swell_at(0.), 1.);
        assert!(swell_at(20.) > swell_at(40.));
        assert_eq!(swell_at(20.), swell_at(-20.));
        assert_eq!(swell_at(SWELL_RADIUS), 0.);
    }
}
