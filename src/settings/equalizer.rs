//! The part of the popup that changes how music sounds, from the bass to the treble.

use gpui_kit::{
    Anchor, App, Bounds, Context, Div, Entity, Hsla, IntoElement, PathBuilder, Pixels, Point,
    ScrollHandle, SharedString, Window,
    base::{Transition, transition},
    canvas,
    component::{
        ActiveTheme, Side,
        button::{Button, ButtonVariants},
        h_flex,
        menu::{DropdownMenu, PopupMenuItem},
        slider::{Slider, SliderEvent, SliderState},
        switch::Switch,
        v_flex,
    },
    div, fill, point,
    prelude::*,
    px, size,
};

use super::{
    change,
    group::row,
    store::{self, get, observe_in_view},
};
use crate::{
    language::translate,
    spotify::{BANDS, FREQUENCIES, Levels, MOST},
};

const HEIGHT: Pixels = px(140.);
const LABEL_HEIGHT: Pixels = px(16.);
/// Between the dots below the curve, which are like the art on the home page.
const DOT_SPACING: Pixels = px(8.);
/// Without the first one. Even, so that there is one at 0 dB.
const DOT_ROWS: usize = 18;
/// How far they stay away from it.
const DOT_GAP: Pixels = px(5.);
/// How far down they are bigger and brighter.
const DOT_REACH: Pixels = px(72.);
/// Of the levels on the left.
const SCALE_WIDTH: Pixels = px(52.);
/// Of everything below the switch.
const OPEN_HEIGHT: Pixels = px(192.);

/// Levels to start from, by name.
const PRESETS: [(&str, Levels); 9] = [
    (text!("Flat"), [0; BANDS]),
    (text!("Acoustic"), [3, 2, 0, 1, 2, 2]),
    (text!("Bass boost"), [6, 4, 1, 0, 0, 0]),
    (text!("Electronic"), [5, 3, 0, -1, 2, 4]),
    (text!("Hip-hop"), [5, 4, 1, -1, 1, 3]),
    (text!("Pop"), [-1, 1, 3, 3, 1, -1]),
    (text!("Rock"), [4, 2, -1, 0, 2, 4]),
    (text!("Treble boost"), [0, 0, 0, 1, 4, 6]),
    (text!("Vocals"), [-3, -1, 2, 4, 3, 0]),
];

pub struct EqualizerPanel {
    /// What it is in, which follows it as it opens.
    scroll: ScrollHandle,
    follows: bool,
    sliders: [Entity<SliderState>; BANDS],
}

impl EqualizerPanel {
    pub fn new(scroll: ScrollHandle, cx: &mut Context<Self>) -> Self {
        observe_in_view(cx, |_, cx| cx.notify());
        let most = f32::from(MOST);
        let sliders = std::array::from_fn(|band| {
            let slider = cx.new(|_| SliderState::new().min(-most).max(most).step(1.));
            cx.subscribe(&slider, move |_, _, event, cx| match event {
                SliderEvent::Change(value) => {
                    let level = value.end() as i8;
                    store::preview(cx, |settings| settings.equalizer_levels[band] = level);
                }
                SliderEvent::Release(value) => {
                    let level = value.end() as i8;
                    change(cx, |settings| settings.equalizer_levels[band] = level);
                }
            })
            .detach();
            slider
        });
        Self {
            scroll,
            follows: false,
            sliders,
        }
    }

    /// The sliders follow the settings, which may also change in their file.
    fn sync(&self, window: &mut Window, cx: &mut Context<Self>) {
        let levels = get(cx).equalizer_levels;
        for (slider, level) in self.sliders.iter().zip(levels) {
            let level = f32::from(level.clamp(-MOST, MOST));
            if slider.read(cx).value().end() != level {
                slider.update(cx, |slider, cx| slider.set_value(level, window, cx));
            }
        }
    }

    /// Keeps the end of the panel in view while it opens. Otherwise it could open out of sight.
    fn follow(&self, is_open: bool, cx: &Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let scroll = self.scroll.clone();
        canvas(
            move |bounds, window, cx| {
                let hidden = bounds.bottom() - scroll.bounds().bottom();
                if hidden > px(0.5) {
                    let offset = scroll.offset();
                    scroll.set_offset(point(offset.x, offset.y - hidden));
                    window.request_animation_frame();
                } else if is_open {
                    this.update(cx, |this, _| this.follows = false);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    fn render_graph(&self, cx: &App) -> Div {
        let theme = cx.theme();
        let levels = get(cx)
            .equalizer_levels
            .map(|level| level.clamp(-MOST, MOST));
        let label = |text: SharedString| {
            div()
                .text_xs()
                .line_height(LABEL_HEIGHT)
                .text_color(theme.muted_foreground)
                .child(text)
        };
        let scale = v_flex()
            .flex_none()
            .w(SCALE_WIDTH)
            // The middle of each label is at its line.
            .my(-LABEL_HEIGHT / 2.)
            .h(HEIGHT + LABEL_HEIGHT)
            .justify_between()
            .children([MOST, 0, -MOST].map(|level| label(decibels(level))));
        let sliders = self.sliders.iter().zip(FREQUENCIES).map(|(slider, hertz)| {
            h_flex().flex_1().justify_center().child(
                Slider::new(slider)
                    .vertical()
                    .flex_none()
                    .h(HEIGHT)
                    // The curve is there instead of a bar.
                    .bg(theme.transparent)
                    .accessibility_label(frequency(hertz)),
            )
        });
        let graph = h_flex()
            .relative()
            .flex_1()
            .child(curve(levels, theme.slider_bar))
            .children(sliders);
        let frequencies = FREQUENCIES.map(|hertz| {
            h_flex()
                .flex_1()
                .justify_center()
                .child(label(frequency(hertz)))
        });
        v_flex()
            .gap_3()
            .child(h_flex().items_start().child(scale).child(graph))
            .child(h_flex().pl(SCALE_WIDTH).children(frequencies))
    }
}

/// How high the curve is at this place.
fn height_at(places: &[Point<Pixels>; BANDS], x: Pixels) -> Pixels {
    let next = places.iter().position(|place| place.x >= x);
    let (from, to) = match next {
        Some(0) => return places[0].y,
        Some(next) => (places[next - 1], places[next]),
        None => return places[BANDS - 1].y,
    };
    let goal = f32::from(x - from.x) / f32::from(to.x - from.x);
    // Where the curve is after a part of its way, halving what is left until it is close enough.
    let (mut least, mut most) = (0_f32, 1_f32);
    for _ in 0..12 {
        let part = (least + most) / 2.;
        if 1.5 * part * (1. - part) + part.powi(3) < goal {
            least = part;
        } else {
            most = part;
        }
    }
    from.y + (to.y - from.y) * (least * least * (3. - 2. * least))
}

/// A line through all the levels, with dots below that shrink and fade out.
fn curve(levels: Levels, color: Hsla) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
        let (left, right, top) = (bounds.left(), bounds.right(), bounds.top());
        let column = bounds.size.width / BANDS as f32;
        let places: [_; BANDS] = std::array::from_fn(|band| {
            let up = (f32::from(levels[band]) / f32::from(MOST) + 1.) / 2.;
            point(
                left + column * (band as f32 + 0.5),
                top + bounds.size.height * (1. - up),
            )
        });

        let columns = (bounds.size.width / DOT_SPACING).round() as usize;
        for column in 0..columns {
            let x = left + bounds.size.width * ((column as f32 + 0.5) / columns as f32);
            let line = height_at(&places, x);
            for row in 0..=DOT_ROWS {
                let y = top + bounds.size.height * (row as f32 / DOT_ROWS as f32);
                let below = y - line;
                // None are cut by the line.
                if below < DOT_GAP {
                    continue;
                }
                let glow = (1. - below / DOT_REACH).max(0.);
                // Whole pixels, or some would look blurry.
                let side = window.pixel_snap(px(1.5 + 3. * glow));
                let corner = point(x - side / 2., y - side / 2.).map(|at| window.pixel_snap(at));
                let dot = fill(
                    Bounds::new(corner, size(side, side)),
                    color.opacity(0.12 + 0.5 * glow),
                );
                window.paint_quad(dot.corner_radii(side / 2.));
            }
        }

        // It goes on to both sides at the height of the outer levels.
        let trace = |mut path: PathBuilder| {
            path.move_to(point(left, places[0].y));
            path.line_to(places[0]);
            for (from, to) in places.into_iter().zip(places.into_iter().skip(1)) {
                let middle = (from.x + to.x) / 2.;
                path.cubic_bezier_to(to, point(middle, from.y), point(middle, to.y));
            }
            path.line_to(point(right, places[BANDS - 1].y));
            path
        };
        if let Ok(line) = trace(PathBuilder::stroke(px(2.))).build() {
            window.paint_path(line, color);
        }
    };
    canvas(|_, _, _| {}, paint).absolute().inset_0()
}

impl Render for EqualizerPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(window, cx);
        let is_on = get(cx).equalizer;
        let switch = Switch::new("equalizer")
            .accessibility_label(t!("Equalizer"))
            .checked(is_on)
            .on_change(cx.listener(|this, on, _, cx| {
                this.follows = *on;
                change(cx, |settings| settings.equalizer = *on);
            }));
        let motion = &cx.theme().motion;
        let slide = Transition::new(motion.duration_slow).easing(motion.easing_move.clone());
        let goal = if is_on { 1. } else { 0. };
        let open = transition("equalizer-open", goal, slide, window, cx);
        let controls = h_flex()
            .gap_4()
            .when(is_on, |this| {
                this.child(preset_picker(get(cx).equalizer_levels))
            })
            .child(switch);
        v_flex()
            .relative()
            .child(row(
                t!("Equalizer"),
                t!("More or less bass, vocals, and treble"),
                controls,
                cx,
            ))
            .when(open > 0., |this| {
                this.child(
                    div()
                        .h(OPEN_HEIGHT * open)
                        .overflow_hidden()
                        .child(self.render_graph(cx).pt_6()),
                )
            })
            .when(self.follows, |this| this.child(self.follow(open == 1., cx)))
    }
}

fn preset_picker(levels: Levels) -> impl IntoElement {
    let chosen = PRESETS.iter().find(|(_, preset)| *preset == levels);
    let name = translate(chosen.map_or(text!("Custom"), |(name, _)| *name));
    Button::new("equalizer-preset")
        .secondary()
        .label(name)
        .accessibility_label(t!("Equalizer preset: {name}", name))
        .dropdown_caret(true)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let menu = menu.check_side(Side::Right);
            PRESETS.into_iter().fold(menu, |menu, (name, preset)| {
                menu.item(
                    PopupMenuItem::new(translate(name))
                        .checked(preset == levels)
                        .on_click(move |_, _, cx| {
                            change(cx, |settings| settings.equalizer_levels = preset);
                        }),
                )
            })
        })
}

fn frequency(hertz: u32) -> SharedString {
    if hertz < 1000 {
        format!("{hertz} Hz").into()
    } else {
        format!("{} kHz", f64::from(hertz) / 1000.).into()
    }
}

fn decibels(level: i8) -> SharedString {
    match level {
        0 => "0 dB".into(),
        // As wide as a plus, unlike a hyphen.
        ..0 => format!("−{} dB", -level).into(),
        _ => format!("+{level} dB").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_different_and_can_be_shown() {
        for (ix, (name, levels)) in PRESETS.iter().enumerate() {
            assert!(levels.iter().all(|level| level.abs() <= MOST), "{name}");
            let mut others = PRESETS[ix + 1..].iter();
            assert!(others.all(|(_, other)| other != levels), "{name}");
        }
    }

    #[test]
    fn the_curve_goes_through_every_level() {
        let places = std::array::from_fn(|band| {
            let y = if band % 2 == 0 { 0. } else { 100. };
            point(px(band as f32 * 10.), px(y))
        });
        let height = |x: f32| f32::from(height_at(&places, px(x)));
        for (x, y) in [
            (-5., 0.),
            (0., 0.),
            (5., 50.),
            (10., 100.),
            (20., 0.),
            (60., 100.),
        ] {
            assert!((height(x) - y).abs() < 0.1, "{x}: {}", height(x));
        }
        assert!(height(2.) < height(4.));
    }

    #[test]
    fn bands_are_written_the_usual_way() {
        assert_eq!(frequency(60), "60 Hz");
        assert_eq!(frequency(2400), "2.4 kHz");
        assert_eq!(frequency(15000), "15 kHz");
        assert_eq!([-3, 0, 4].map(decibels), ["−3 dB", "0 dB", "+4 dB"]);
    }
}
