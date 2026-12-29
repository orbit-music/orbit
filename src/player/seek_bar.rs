use gpui_kit::{
    App, Bounds, Context, Entity, FocusHandle, Hsla, MouseMoveEvent, Pixels, Window,
    base::{Slider, SliderIndicator, SliderTrack, Transition, transition},
    canvas,
    component::{ActiveTheme, slider::SliderState},
    fill, point,
    prelude::*,
    px, size,
};

use crate::theme::{self, Gradient};

/// The distance between ticks, and how far around the pointer they swell.
const TICK_SPACING: f32 = 5.;
const SWELL_RADIUS: f32 = 56.;

/// The seek bar: a row of ticks that are colored up to the playhead and swell
/// under the pointer.
///
/// GPUI Kit's slider supplies the behavior (dragging, arrow keys, accessibility); this draws it.
pub struct SeekBar {
    slider: Entity<SliderState>,
    focus: FocusHandle,
    hovered: bool,
    pointer_x: Pixels,
}

impl SeekBar {
    pub fn new(slider: Entity<SliderState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&slider, |_, _, cx| cx.notify()).detach();
        Self {
            slider,
            focus: cx.focus_handle().tab_stop(true),
            hovered: false,
            pointer_x: px(0.),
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
        let ticks = Ticks {
            progress: self.slider.read(cx).percentage().end,
            pointer_x: self.pointer_x,
            swell,
            played: theme::active(cx).seek_bar.clone(),
            playhead: if focused {
                cx.theme().ring
            } else {
                cx.theme().foreground
            },
            rest: cx.theme().scrollbar_thumb,
        };

        Slider::new(&self.slider)
            .accessibility_label("Seek")
            .track_focus(&self.focus)
            .w_full()
            .child(
                SliderTrack::new(&self.slider)
                    .w_full()
                    .h(px(20.))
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
                                    move |bounds, _, window, cx| ticks.paint(bounds, window, cx),
                                )
                                .size_full(),
                            ),
                    ),
            )
    }
}

struct Ticks {
    progress: f32,
    pointer_x: Pixels,
    swell: f32,
    played: Gradient,
    playhead: Hsla,
    rest: Hsla,
}

impl Ticks {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, _: &mut App) {
        let width = f32::from(bounds.size.width);
        let played = width * self.progress;
        let pointer = f32::from(self.pointer_x - bounds.origin.x);
        let mut tick = |x: f32, height: f32, color: Hsla| {
            let origin = bounds.origin + point(px(x), (bounds.size.height - px(height)) / 2.);
            window.paint_quad(fill(Bounds::new(origin, size(px(2.), px(height))), color));
        };

        for ix in 0..(width / TICK_SPACING) as usize {
            let x = ix as f32 * TICK_SPACING + 1.;
            let lift = 7. * self.swell * swell_at(x - pointer);
            if x < played {
                let along = x / played;
                tick(x, 4. + 4. * along + lift, self.played.at(along).into());
            } else {
                tick(x, 3. + lift, self.rest);
            }
        }
        tick(played.min(width - 2.), 16., self.playhead);
    }
}

/// How much a tick swells at this distance from the pointer: 1 under it, easing out to 0.
fn swell_at(distance: f32) -> f32 {
    let t = (1. - distance.abs() / SWELL_RADIUS).max(0.);
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_swell_only_near_the_pointer() {
        assert_eq!(swell_at(0.), 1.);
        assert!(swell_at(20.) > swell_at(40.));
        assert_eq!(swell_at(20.), swell_at(-20.));
        assert_eq!(swell_at(SWELL_RADIUS), 0.);
    }
}
