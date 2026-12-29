//! Swiping a song to the right with two fingers adds it to the queue.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Context, ElementId, Global, Hsla, Pixels, Point, RenderOnce, ScrollEvent,
    Task, TouchPhase, Window, black,
    component::{ActiveTheme, Icon, h_flex},
    div,
    prelude::*,
    px, rgb,
};

use crate::ui::Glyph;

/// The same as Spotify's, in every theme.
const GREEN: u32 = 0x1ed760;
/// Letting go adds the song from this distance on.
const ENOUGH: f32 = 72.;
/// Past that, the row follows less and less, and never further than this.
const FURTHEST: f32 = 104.;
/// The fingers have to move this far before it is clear where they are going.
const DECIDED: f32 = 4.;
/// Movements further apart than this belong to different gestures.
const PAUSE: Duration = Duration::from_millis(150);
const RETURN: Duration = Duration::from_millis(260);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Undecided,
    Sideways,
    /// Scrolling the page, which is none of our business.
    UpOrDown,
}

/// What a movement means for the row under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Leave it to the page.
    Scroll,
    /// Nothing moves, not even the page.
    Hold,
    /// The fingers are this far to the right of where they started.
    Pull(f32),
    /// The fingers left the trackpad.
    LetGo,
}

/// Two fingers moving over the songs. There is one for all of them, since scrolling the page
/// brings other songs under the pointer.
struct Gesture {
    way: Way,
    moved: Point<f32>,
    last: Option<Instant>,
    /// The fingers are gone. The system keeps sending movements for a while, to let pages glide.
    over: bool,
    /// Whether the device tells when the fingers come and go.
    tells: bool,
}

impl Global for Gesture {}

impl Default for Gesture {
    fn default() -> Self {
        Self {
            way: Way::Undecided,
            moved: Point::default(),
            last: None,
            over: false,
            tells: false,
        }
    }
}

impl Gesture {
    fn step(&mut self, phase: TouchPhase, by: Point<f32>, now: Instant) -> Step {
        let paused = self.last.is_none_or(|last| now - last > PAUSE);
        // Fingers can rest on the trackpad for as long as they like.
        let resting = self.tells && !self.over;
        if phase == TouchPhase::Started || (paused && !resting) {
            *self = Self {
                tells: phase == TouchPhase::Started,
                ..Self::default()
            };
        }
        self.last = Some(now);
        if !self.over {
            self.moved.x += by.x;
            self.moved.y += by.y;
        }
        let (x, y) = (self.moved.x.abs(), self.moved.y.abs());
        if self.way == Way::Undecided && x.max(y) >= DECIDED {
            self.way = if x > y * 1.5 {
                Way::Sideways
            } else {
                Way::UpOrDown
            };
        }
        let ends = matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled);
        let was_over = self.over;
        self.over |= ends;
        match self.way {
            Way::UpOrDown => Step::Scroll,
            Way::Undecided if x > y => Step::Hold,
            Way::Undecided => Step::Scroll,
            Way::Sideways if was_over => Step::Hold,
            Way::Sideways if ends => Step::LetGo,
            Way::Sideways => Step::Pull(self.moved.x),
        }
    }
}

/// How far the row goes along.
fn offset(pulled: f32) -> f32 {
    if pulled <= ENOUGH {
        return pulled.max(0.);
    }
    let room = FURTHEST - ENOUGH;
    let beyond = pulled - ENOUGH;
    ENOUGH + room * beyond / (beyond + room * 2.)
}

/// Where one row is.
#[derive(Default)]
struct Row {
    pulled: f32,
    /// Set while it goes back to its place.
    let_go: Option<Instant>,
    /// Lets go if the device does not tell.
    quiet: Option<Task<()>>,
}

impl Row {
    fn is_enough(&self) -> bool {
        self.pulled >= ENOUGH
    }

    /// Sends the row back. Returns whether it was pulled far enough.
    fn let_go(&mut self, cx: &mut Context<Self>) -> bool {
        self.quiet = None;
        if self.pulled <= 0. || self.let_go.is_some() {
            return false;
        }
        self.let_go = Some(Instant::now());
        cx.notify();
        self.is_enough()
    }

    /// The offset now, and whether it is about to change by itself.
    fn position(&mut self, still: bool) -> (f32, bool) {
        let Some(let_go) = self.let_go else {
            return (offset(self.pulled), false);
        };
        let done = let_go.elapsed().as_secs_f32() / RETURN.as_secs_f32();
        if still || done >= 1. {
            *self = Self::default();
            return (0., false);
        }
        (offset(self.pulled) * (1. - done).powi(3), true)
    }
}

type OnSwipe = Rc<dyn Fn(&mut App)>;

/// A row that can be swiped to the right.
#[derive(IntoElement)]
pub struct Swipeable {
    id: ElementId,
    contents: AnyElement,
    on_swipe: OnSwipe,
}

pub fn swipeable(
    id: impl Into<ElementId>,
    contents: impl IntoElement,
    on_swipe: impl Fn(&mut App) + 'static,
) -> Swipeable {
    Swipeable {
        id: id.into(),
        contents: contents.into_any_element(),
        on_swipe: Rc::new(on_swipe),
    }
}

impl RenderOnce for Swipeable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let still = cx.reduce_motion();
        let row = window.use_keyed_state(self.id.clone(), cx, |_, _| Row::default());
        let is_enough = row.read(cx).is_enough();
        let (offset, moving) = row.update(cx, |row, _| row.position(still));
        if moving {
            window.request_animation_frame();
        }
        let green = Hsla::from(rgb(GREEN));
        let (background, icon) = if is_enough {
            (green, black())
        } else {
            (green.opacity(0.2), green)
        };
        let radius = cx.theme().radius;
        let leaving = row.clone();
        let on_swipe = self.on_swipe;
        div()
            .id((self.id, "swipe"))
            .relative()
            .w_full()
            .when(offset > 0., |this| {
                this.overflow_hidden().child(
                    h_flex()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        // Leaves a gap to the row.
                        .w(px((offset - 4.).max(0.)))
                        .justify_center()
                        .overflow_hidden()
                        .rounded(radius)
                        .bg(background)
                        .child(
                            Icon::new(Glyph::ListEnd)
                                .flex_none()
                                .size(px(18.))
                                .text_color(icon),
                        ),
                )
            })
            .child(div().relative().left(px(offset)).child(self.contents))
            // Nothing says so if the fingers leave while the pointer is elsewhere.
            .on_hover(move |there, _, cx| {
                if !there {
                    leaving.update(cx, |row, cx| row.let_go(cx));
                }
            })
            .on_scroll(move |event: &ScrollEvent, _, cx| {
                if !event.delta.precise() {
                    return;
                }
                let by = event.delta.pixel_delta(Pixels::ZERO).map(f32::from);
                let gesture = cx.default_global::<Gesture>();
                let step = gesture.step(event.touch_phase, by, Instant::now());
                let tells = gesture.tells;
                match step {
                    Step::Scroll => return,
                    Step::Hold => {}
                    Step::Pull(pulled) => row.update(cx, |row, cx| {
                        row.pulled = pulled;
                        row.let_go = None;
                        row.quiet = (!tells).then(|| {
                            let on_swipe = on_swipe.clone();
                            cx.spawn(async move |row, cx| {
                                cx.background_executor().timer(PAUSE).await;
                                cx.update(|cx| {
                                    let enough = row.update(cx, |row, cx| row.let_go(cx));
                                    if let Ok(true) = enough {
                                        on_swipe(cx);
                                    }
                                });
                            })
                        });
                        cx.notify();
                    }),
                    Step::LetGo => {
                        let enough = row.update(cx, |row, cx| row.let_go(cx));
                        if enough && event.touch_phase != TouchPhase::Cancelled {
                            on_swipe(cx);
                        }
                    }
                }
                // The page would scroll along.
                cx.stop_propagation();
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::point;

    use super::*;

    /// Goes through movements that are 10 ms apart, and returns what they mean.
    fn steps(gesture: &mut Gesture, moves: &[(TouchPhase, f32, f32)]) -> Vec<Step> {
        let start = gesture.last.unwrap_or_else(Instant::now);
        let moves = moves.iter().zip(1..);
        moves
            .map(|((phase, x, y), ix)| {
                let now = start + Duration::from_millis(10 * ix);
                gesture.step(*phase, point(*x, *y), now)
            })
            .collect()
    }

    use TouchPhase::{Ended, Moved, Started};

    #[test]
    fn a_swipe_pulls_the_row_until_the_fingers_leave() {
        let moves = [
            (Started, 0., 0.),
            (Moved, 3., 0.),
            (Moved, 40., 5.),
            (Moved, 40., -2.),
            (Ended, 0., 0.),
            // The page would glide on.
            (Moved, 30., 0.),
        ];
        let steps = steps(&mut Gesture::default(), &moves);
        assert_eq!(steps[1..3], [Step::Hold, Step::Pull(43.)]);
        assert_eq!(steps[3..], [Step::Pull(83.), Step::LetGo, Step::Hold]);
    }

    #[test]
    fn scrolling_the_page_stays_scrolling() {
        let moves = [(Started, 0., 0.), (Moved, 1., -9.), (Moved, 90., 0.)];
        let mut gesture = Gesture::default();
        assert_eq!(steps(&mut gesture, &moves), [Step::Scroll; 3]);
        // Also while the page glides.
        let moves = [(Ended, 0., 0.), (Moved, 9., 0.)];
        assert_eq!(steps(&mut gesture, &moves), [Step::Scroll; 2]);
        // Until the fingers are back.
        let moves = [(Started, 0., 0.), (Moved, 9., 0.)];
        assert_eq!(steps(&mut gesture, &moves)[1], Step::Pull(9.));
    }

    #[test]
    fn fingers_can_rest() {
        let mut gesture = Gesture::default();
        steps(&mut gesture, &[(Started, 0., 0.), (Moved, 50., 0.)]);
        let later = gesture.last.unwrap() + PAUSE * 9;
        let step = gesture.step(Moved, point(30., 0.), later);
        assert_eq!(step, Step::Pull(80.));
    }

    #[test]
    fn devices_that_do_not_tell_start_over_after_a_pause() {
        let mut gesture = Gesture::default();
        assert_eq!(steps(&mut gesture, &[(Moved, 50., 0.)]), [Step::Pull(50.)]);
        let later = gesture.last.unwrap() + PAUSE * 2;
        let step = gesture.step(Moved, point(30., 0.), later);
        assert_eq!(step, Step::Pull(30.));
    }

    #[test]
    fn rows_only_go_right_and_not_too_far() {
        assert_eq!(offset(-50.), 0.);
        assert_eq!(offset(ENOUGH), ENOUGH);
        assert!(offset(ENOUGH + 20.) > ENOUGH);
        assert!(offset(5000.) < FURTHEST);
    }
}
