//! Choosing the part of an image to use as a picture.

use gpui_kit::{
    Context, DragMoveEvent, EmptyView, Entity, MouseButton, MouseDownEvent, PinchEvent, Pixels,
    Point, ScrollEvent, Window,
    component::{
        ActiveTheme,
        slider::{Slider, SliderEvent, SliderState},
        v_flex,
    },
    div, img,
    prelude::*,
    px,
};

use super::new_picture::{MIN_SIZE as MIN_PICTURE_SIZE, NewPicture, Square};

const VIEW_SIZE: Pixels = px(260.);
const MAX_ZOOM: f32 = 5.;
/// How much one pixel of scrolling zooms.
const SCROLL_SPEED: f32 = 0.004;

/// Shows an image behind a window in the shape of the picture. Dragging moves it; scrolling, pinching or the slider
/// zooms.
pub struct Cropper {
    picture: NewPicture,
    framing: Framing,
    zoom: Entity<SliderState>,
    pointer: Point<Pixels>,
    /// How round the corners of the window are.
    radius: Pixels,
}

/// Marks a drag as moving the image.
struct Moving;

impl Cropper {
    /// For a round picture.
    pub fn round(picture: NewPicture, cx: &mut Context<Self>) -> Self {
        Self::new(picture, VIEW_SIZE / 2., cx)
    }

    /// For a square one.
    pub fn square(picture: NewPicture, cx: &mut Context<Self>) -> Self {
        let radius = cx.theme().radius_lg;
        Self::new(picture, radius, cx)
    }

    fn new(picture: NewPicture, radius: Pixels, cx: &mut Context<Self>) -> Self {
        let framing = Framing::new(picture.size());
        let zoom = cx.new(|_| {
            SliderState::new()
                .min(1.)
                .max(framing.max_zoom().max(1.01))
                .step(0.01)
        });
        cx.subscribe(&zoom, |this, _, event, cx| {
            if let SliderEvent::Change(value) = event {
                this.framing.zoom_to(value.end());
                cx.notify();
            }
        })
        .detach();
        Self {
            picture,
            framing,
            zoom,
            pointer: Point::default(),
            radius,
        }
    }

    /// The image and the part of it in the window.
    pub fn selection(&self) -> (NewPicture, Square) {
        (self.picture.clone(), self.framing.square())
    }

    fn drag(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let moved = to - self.pointer;
        self.pointer = to;
        self.framing.shift(moved.x / VIEW_SIZE, moved.y / VIEW_SIZE);
        cx.notify();
    }

    fn zoom_by(&mut self, factor: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.framing.zoom_to(self.framing.zoom * factor);
        let zoom = self.framing.zoom;
        self.zoom
            .update(cx, |slider, cx| slider.set_value(zoom, window, cx));
        cx.notify();
    }
}

impl Render for Cropper {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Framing { size, center, .. } = self.framing;
        let scale = VIEW_SIZE / self.framing.side();
        // A border thick enough to reach the corners leaves a hole in the right shape.
        let shade = VIEW_SIZE * 0.25;
        let image = img(self.picture.preview.clone())
            .absolute()
            .left(VIEW_SIZE / 2. - scale * center.0)
            .top(VIEW_SIZE / 2. - scale * center.1)
            .w(scale * size.0)
            .h(scale * size.1);
        v_flex()
            .items_center()
            .gap_4()
            .child(
                div()
                    .id("crop")
                    .relative()
                    .flex_none()
                    .size(VIEW_SIZE)
                    .overflow_hidden()
                    .cursor_grab()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, _| {
                            this.pointer = event.position;
                        }),
                    )
                    .on_drag(Moving, |_, _, _, cx| cx.new(|_| EmptyView))
                    .on_drag_move(cx.listener(|this, event: &DragMoveEvent<Moving>, _, cx| {
                        this.drag(event.event.position, cx);
                    }))
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                        let distance = event.delta.pixel_delta(px(20.)).y;
                        this.zoom_by((f32::from(distance) * SCROLL_SPEED).exp(), window, cx);
                        cx.stop_propagation();
                    }))
                    .on_pinch(cx.listener(|this, event: &PinchEvent, window, cx| {
                        this.zoom_by(1. + event.delta, window, cx);
                    }))
                    .child(image)
                    .child(
                        div()
                            .absolute()
                            .inset(-shade)
                            .rounded(shade + self.radius)
                            .border(shade)
                            .border_color(cx.theme().list_hover.opacity(0.75)),
                    ),
            )
            .child(
                div().w(VIEW_SIZE).child(
                    Slider::new(&self.zoom)
                        .accessibility_label(t!("Zoom"))
                        .disabled(self.framing.max_zoom() <= 1.),
                ),
            )
    }
}

/// Which square of an image is in view. Lengths are in the image's pixels.
#[derive(Clone, Copy)]
struct Framing {
    size: (f32, f32),
    center: (f32, f32),
    /// 1 fits the image's short side.
    zoom: f32,
}

impl Framing {
    fn new((width, height): (u32, u32)) -> Self {
        let size = (width as f32, height as f32);
        Self {
            size,
            center: (size.0 / 2., size.1 / 2.),
            zoom: 1.,
        }
    }

    fn side(&self) -> f32 {
        self.size.0.min(self.size.1) / self.zoom
    }

    /// Stops where the picture would become too small for Spotify.
    fn max_zoom(&self) -> f32 {
        (self.size.0.min(self.size.1) / MIN_PICTURE_SIZE as f32).min(MAX_ZOOM)
    }

    fn zoom_to(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(1., self.max_zoom());
        self.keep_inside();
    }

    /// Moves the image by these fractions of the view.
    fn shift(&mut self, x: f32, y: f32) {
        self.center.0 -= x * self.side();
        self.center.1 -= y * self.side();
        self.keep_inside();
    }

    fn keep_inside(&mut self) {
        let margin = self.side() / 2.;
        let keep = |center: f32, length: f32| center.min(length - margin).max(margin);
        self.center = (
            keep(self.center.0, self.size.0),
            keep(self.center.1, self.size.1),
        );
    }

    fn square(&self) -> Square {
        let side = (self.side().round() as u32).max(MIN_PICTURE_SIZE);
        let start = |center: f32, length: f32| {
            let start = (center - side as f32 / 2.).round().max(0.) as u32;
            start.min(length as u32 - side)
        };
        Square {
            x: start(self.center.0, self.size.0),
            y: start(self.center.1, self.size.1),
            side,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: u32, y: u32, side: u32) -> Square {
        Square { x, y, side }
    }

    #[test]
    fn starts_with_as_much_of_the_middle_as_fits() {
        assert_eq!(Framing::new((900, 600)).square(), square(150, 0, 600));
    }

    #[test]
    fn dragging_moves_the_image_but_never_past_its_edge() {
        let mut framing = Framing::new((900, 600));
        framing.shift(0.1, 0.5);
        assert_eq!(framing.square(), square(90, 0, 600));
        framing.shift(-9., 0.);
        assert_eq!(framing.square(), square(300, 0, 600));
    }

    #[test]
    fn zooming_stays_within_the_image_and_what_spotify_takes() {
        let mut framing = Framing::new((900, 600));
        framing.zoom_to(99.);
        assert_eq!(framing.square(), square(300, 150, 300));
        framing.shift(-9., -9.);
        assert_eq!(framing.square(), square(600, 300, 300));
        framing.zoom_to(0.1);
        assert_eq!(framing.square(), square(300, 0, 600));

        let mut smallest = Framing::new((300, 300));
        smallest.zoom_to(2.);
        assert_eq!(smallest.square(), square(0, 0, 300));
    }
}
