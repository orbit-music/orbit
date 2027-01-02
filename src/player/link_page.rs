//! The page of the "Play on" list for playing on several speakers at once with Orbit Link.

use std::{collections::BTreeMap, sync::Arc};

use gpui_kit::{
    AnyElement, App, Context, Div, Entity, EntityId, EventEmitter, Pixels, SharedString, Task,
    Window,
    base::Button as Pressable,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        slider::{Slider, SliderEvent, SliderState},
        v_flex,
    },
    div,
    prelude::*,
    px,
};
use tokio::sync::mpsc;

use super::{
    Playback,
    output_button::{MOST_HEIGHT, Output, SIDE, about, line, pressable_row, title},
};
use crate::{
    settings::{self, Settings},
    spotify::{
        CalibrationProblem, Group, Heard, Member, Side, Speaker, calibrate, linked, set_linked,
        set_linked_off, set_own_volume,
    },
    ui::{Glyph, icon_button, icon_toggle, loading_ring},
};

const ROW: Pixels = px(40.);
/// The space inside of the buttons for the sides.
const SIDE_PADDING: Pixels = px(6.);
/// Volumes that are not further apart than this are shown as the same. Speakers only have some steps.
const SAME: f32 = 4.;
/// How far the timing can be moved, in milliseconds.
const MOST_TIMING: f32 = 150.;

/// The person wants to go back to the list.
pub struct Back;

pub struct LinkPage {
    playback: Entity<Playback>,
    connected: Vec<Output>,
    calibration: Option<Calibration>,
    /// How it went for each speaker the last time.
    heard: Vec<(String, Heard)>,
    problem: Option<&'static str>,
    /// Shown instead of the sides.
    sliders: Option<(Slides, Sliders)>,
    /// The volume of all linked speakers.
    all: Option<Entity<SliderState>>,
    /// Whether the person is moving a volume right now.
    is_turning: bool,
    /// The volumes that the speakers do not have yet, by name.
    wanted: BTreeMap<String, f32>,
    /// Whether they are being changed, which can take a moment.
    is_applying: bool,
}

/// One for each linked speaker, by name.
type Sliders = Vec<(String, Entity<SliderState>)>;

/// What the sliders change.
#[derive(Clone, Copy, PartialEq)]
enum Slides {
    Volume,
    Timing,
}

/// Runs for as long as this is kept.
struct Calibration {
    speakers: Vec<String>,
    /// Whose turn it is. Missing while they are being opened.
    turn: Option<usize>,
    heard: Vec<bool>,
    /// Whether music played before, which goes on after that.
    played: bool,
    _task: Task<()>,
}

impl EventEmitter<Back> for LinkPage {}

impl Slides {
    fn label(self) -> &'static str {
        match self {
            Self::Volume => t!("Volume"),
            Self::Timing => t!("Timing"),
        }
    }
}

/// Changes the volume of this speaker, or of all of them.
fn volume_slider(
    volume: f32,
    name: Option<String>,
    cx: &mut Context<LinkPage>,
) -> Entity<SliderState> {
    let slider = cx.new(|_| SliderState::new().max(100.).step(1.).default_value(volume));
    cx.subscribe(&slider, move |this, slider, event, cx| {
        let (value, is_done) = match event {
            SliderEvent::Change(value) => (value.end(), false),
            SliderEvent::Release(value) => (value.end(), true),
        };
        this.set_volume(name.as_deref(), value, is_done, cx);
        this.follow_volumes(Some(slider.entity_id()), 0.5, cx);
    })
    .detach();
    slider
}

fn timing_slider(name: String, cx: &mut Context<LinkPage>) -> Entity<SliderState> {
    let sooner = speaker(settings::get(cx), &name).map_or(0., |speaker| speaker.sooner);
    // To the right is later.
    let slider = cx.new(|_| {
        SliderState::new()
            .min(-MOST_TIMING)
            .max(MOST_TIMING)
            .step(1.)
            .default_value(-sooner)
    });
    cx.subscribe(&slider, move |_, _, event, cx| {
        let set = |later: f32| {
            let name = name.clone();
            move |settings: &mut Settings| {
                // Without the 0, it would be saved as -0.
                edit(settings, &name, |speaker| speaker.sooner = 0. - later);
            }
        };
        match event {
            SliderEvent::Change(value) => settings::preview(cx, set(value.end())),
            SliderEvent::Release(value) => settings::change(cx, set(value.end())),
        }
    })
    .detach();
    slider
}

impl LinkPage {
    pub fn new(playback: Entity<Playback>, cx: &mut Context<Self>) -> Self {
        settings::observe_in_view(cx, |_, cx| cx.notify());
        Self {
            playback,
            connected: Vec::new(),
            calibration: None,
            heard: Vec::new(),
            problem: None,
            sliders: None,
            all: None,
            is_turning: false,
            wanted: BTreeMap::new(),
            is_applying: false,
        }
    }

    pub fn set_connected(&mut self, connected: Vec<Output>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.connected, connected);
        if self.is_turning || self.is_applying {
            // What was just looked up is older than what the person chose.
            for output in &mut self.connected {
                if let Some(before) = before.iter().find(|it| it.name == output.name) {
                    output.volume = before.volume;
                }
            }
        } else {
            self.follow_volumes(None, SAME, cx);
        }
        cx.notify();
    }

    /// Whether speakers are linked or about to be.
    pub fn is_on(&self) -> bool {
        self.calibration.is_some() || linked().is_some()
    }

    /// What it does right now, in a few words.
    pub fn state(&self) -> SharedString {
        if self.calibration.is_some() {
            return t!("Calibrating").into();
        }
        match linked().map(|group| connected_members(&group)) {
            Some(1) => t!("On 1 speaker").into(),
            Some(count) => t!("On {count} speakers", count).into(),
            None => t!("Play on several at once").into(),
        }
    }

    /// The speakers that the person checked and that are connected.
    fn chosen(&self, cx: &App) -> Vec<Speaker> {
        let speakers = settings::get(cx).orbit_link.iter();
        speakers
            .filter(|speaker| {
                let mut connected = self.connected.iter();
                connected.any(|output| *output.name == *speaker.name)
            })
            .cloned()
            .collect()
    }

    /// Measures the timing of the linked speakers, or links those that are checked first.
    fn calibrate(&mut self, cx: &mut Context<Self>) {
        let group = linked();
        let chosen = self.chosen(cx);
        let speakers = match &group {
            Some(group) => group.members().into_iter().map(|it| it.name).collect(),
            None => chosen.iter().map(|it| it.name.clone()).collect(),
        };
        self.problem = None;
        self.sliders = None;
        let played = self.playback.update(cx, |playback, cx| {
            cx.notify();
            playback.pause()
        });
        let (steps, mut taken) = mpsc::unbounded_channel();
        // It ends early once nobody takes the steps any more.
        let measured = cx.background_spawn(async move {
            let group = match group {
                Some(group) => group,
                None => Arc::new(Group::open(&chosen).map_err(|error| error.to_string())?),
            };
            let heard = if steps.is_closed() {
                Err(CalibrationProblem::Stopped)
            } else {
                calibrate(&group, |turn, heard| {
                    steps.send((turn, heard.to_vec())).is_ok()
                })
            };
            Ok::<_, String>((group, heard))
        });
        let task = cx.spawn(async move |this, cx| {
            while let Some((turn, heard)) = taken.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(calibration) = &mut this.calibration {
                        calibration.turn = Some(turn);
                        calibration.heard = heard;
                    }
                    cx.notify();
                });
            }
            let measured = measured.await;
            let _ = this.update(cx, |this, cx| {
                match measured {
                    Ok((group, heard)) => {
                        this.link(group, heard);
                        this.follow_volumes(None, SAME, cx);
                    }
                    Err(error) => {
                        log::warn!("Could not link the speakers: {error}");
                        this.problem = Some(t!("Could not connect to the speakers."));
                    }
                }
                this.stop(cx);
            });
        });
        self.calibration = Some(Calibration {
            speakers,
            turn: None,
            heard: Vec::new(),
            played,
            _task: task,
        });
        cx.notify();
    }

    /// Those that were not heard go by what they say about themselves, so they play either way.
    fn link(&mut self, group: Arc<Group>, heard: Result<Vec<Heard>, CalibrationProblem>) {
        let names = group.members().into_iter().map(|it| it.name);
        self.heard = match heard {
            Ok(heard) => names.zip(heard).collect(),
            Err(problem) => {
                self.problem = match problem {
                    CalibrationProblem::NoMicrophone => {
                        Some(t!("No microphone found. You can set the timing yourself."))
                    }
                    CalibrationProblem::NotAllowed => Some(t!(
                        "Orbit may not use the microphone. Allow it in the system settings, or set \
                         the timing yourself."
                    )),
                    CalibrationProblem::Stopped => None,
                };
                Vec::new()
            }
        };
        set_linked(Some(group));
    }

    /// Ends the calibration, and has the music go on if it played before.
    fn stop(&mut self, cx: &mut Context<Self>) {
        if self.calibration.take().is_some_and(|it| it.played) {
            self.playback.update(cx, |playback, cx| {
                playback.resume();
                cx.notify();
            });
        }
        cx.notify();
    }

    /// Plays on one device again.
    pub fn turn_off(&mut self, cx: &mut Context<Self>) {
        let group = linked();
        set_linked_off();
        if let Some(group) = group {
            group.say_goodbye();
        }
        self.all = None;
        self.is_turning = false;
        self.heard.clear();
        self.problem = None;
        self.sliders = None;
        self.stop(cx);
    }

    /// Shows these sliders, or the sides again.
    fn toggle(&mut self, slides: Slides, cx: &mut Context<Self>) {
        let is_shown = self.shows(slides);
        self.sliders = linked().filter(|_| !is_shown).map(|group| {
            let members = group.members().into_iter();
            let sliders = members.map(|it| {
                let slider = match slides {
                    Slides::Volume => {
                        let volume = self.volume_of(&it.name, cx);
                        volume_slider(volume, Some(it.name.clone()), cx)
                    }
                    Slides::Timing => timing_slider(it.name.clone(), cx),
                };
                (it.name, slider)
            });
            (slides, sliders.collect())
        });
        cx.notify();
    }

    /// How loud this speaker is, from 0 to 100.
    fn volume_of(&self, name: &str, cx: &App) -> f32 {
        let output = self.connected.iter().find(|output| *output.name == *name);
        match output.and_then(|output| output.volume) {
            Some(volume) => (volume * 100.).round(),
            None => speaker(settings::get(cx), name).map_or(100., |it| f32::from(it.volume)),
        }
    }

    /// How loud the linked speakers are, and whether all are about the same.
    fn volume_of_all(&self, cx: &App) -> Option<(f32, bool)> {
        let members = linked()?.members().into_iter();
        let volumes: Vec<_> = members
            .filter(|member| member.is_connected)
            .map(|member| self.volume_of(&member.name, cx))
            .collect();
        average(&volumes)
    }

    /// Makes one speaker this loud, or all of them. It is only saved once the person is done.
    fn set_volume(
        &mut self,
        name: Option<&str>,
        volume: f32,
        is_done: bool,
        cx: &mut Context<Self>,
    ) {
        self.is_turning = !is_done;
        let members = linked().map(|group| group.members()).unwrap_or_default();
        let names = members.into_iter().map(|member| member.name);
        let mut others = Vec::new();
        for name in names.filter(|it| name.is_none_or(|name| name == it)) {
            let mut connected = self.connected.iter_mut();
            match connected.find(|output| *output.name == *name) {
                Some(output) if output.volume.is_some() => {
                    output.volume = Some(volume / 100.);
                    self.wanted.insert(name, volume / 100.);
                }
                _ => others.push(name),
            }
        }
        if !others.is_empty() {
            let set = |settings: &mut Settings| {
                for name in &others {
                    edit(settings, name, |speaker| speaker.volume = volume as u8);
                }
            };
            if is_done {
                settings::change(cx, set);
            } else {
                settings::preview(cx, set);
            }
        }
        self.apply_volumes(cx);
        cx.notify();
    }

    /// Changes the speakers one time after another, and leaves out what is not wanted any more by
    /// then.
    fn apply_volumes(&mut self, cx: &mut Context<Self>) {
        if self.is_applying || self.wanted.is_empty() {
            return;
        }
        self.is_applying = true;
        let wanted = std::mem::take(&mut self.wanted);
        cx.spawn(async move |this, cx| {
            let applied = cx.background_spawn(async move {
                for (name, volume) in wanted {
                    set_own_volume(&name, volume);
                }
            });
            applied.await;
            let _ = this.update(cx, |this, cx| {
                this.is_applying = false;
                this.apply_volumes(cx);
            });
        })
        .detach();
    }

    /// Moves the volume sliders that are further off than this, except for the one in use.
    fn follow_volumes(&mut self, used: Option<EntityId>, most: f32, cx: &mut Context<Self>) {
        let is_off = |slider: &Entity<SliderState>, volume: f32, cx: &App| {
            Some(slider.entity_id()) != used
                && (slider.read(cx).value().end() - volume).abs() > most
        };
        if let Some((volume, _)) = self.volume_of_all(cx)
            && self.all.as_ref().is_none_or(|it| is_off(it, volume, cx))
        {
            self.all = Some(volume_slider(volume, None, cx));
        }
        let Some((Slides::Volume, mut sliders)) =
            self.sliders.take_if(|(it, _)| *it == Slides::Volume)
        else {
            return;
        };
        for (name, slider) in &mut sliders {
            let volume = self.volume_of(name, cx);
            if is_off(slider, volume, cx) {
                *slider = volume_slider(volume, Some(name.clone()), cx);
            }
        }
        self.sliders = Some((Slides::Volume, sliders));
    }

    fn shows(&self, slides: Slides) -> bool {
        self.sliders.as_ref().is_some_and(|(it, _)| *it == slides)
    }

    fn row(&self, output: &Output, member: Option<&Member>, cx: &mut Context<Self>) -> AnyElement {
        let name = &output.name;
        if let Some(calibration) = &self.calibration {
            let seat = calibration.speakers.iter().position(|it| **it == **name);
            let mark = seat.map(|seat| {
                let was_heard = calibration.heard.get(seat).copied().unwrap_or_default();
                if calibration.turn == Some(seat) && !was_heard {
                    let color = cx.theme().foreground;
                    let id = SharedString::from(format!("calibrating-{name}"));
                    loading_ring(id, color, cx).size(px(16.)).into_any_element()
                } else if was_heard {
                    Icon::new(Glyph::Check).size(px(16.)).into_any_element()
                } else {
                    div().into_any_element()
                }
            });
            return row_place()
                .child(about(output, None, seat.is_some(), cx))
                .children(mark.map(|mark| div().flex_none().child(mark)))
                .into_any_element();
        }
        if linked().is_none() {
            let settings = settings::get(cx);
            let is_chosen = speaker(settings, name).is_some();
            return pressable_row(format!("link-{name}"), ROW, cx)
                .accessibility_label(if is_chosen {
                    t!("{name}, chosen", name).into()
                } else {
                    name.clone()
                })
                .on_click({
                    let name = name.to_string();
                    move |_, _, cx| settings::change(cx, |settings| toggle(settings, &name))
                })
                .child(about(output, None, is_chosen, cx))
                .child(
                    Checkbox::new(SharedString::from(format!("link-check-{name}")))
                        .tab_stop(false)
                        .checked(is_chosen),
                )
                .into_any_element();
        }
        let Some(member) = member else {
            return row_place()
                .child(about(output, None, false, cx))
                .into_any_element();
        };
        let slider = self.sliders.as_ref().and_then(|(slides, sliders)| {
            let (_, slider) = sliders.iter().find(|(it, _)| **it == **name)?;
            Some((*slides, slider))
        });
        let detail = match slider {
            Some((Slides::Volume, _)) if member.is_connected => {
                Some(format!("{}%", self.volume_of(name, cx)).into())
            }
            Some((Slides::Timing, _)) if member.is_connected => {
                let speaker = speaker(settings::get(cx), name);
                Some(timing(-speaker.map_or(0., |speaker| speaker.sooner)))
            }
            _ => self.note(member).map(Into::into),
        };
        let end = match slider {
            _ if !member.is_connected => None,
            Some((slides, slider)) => Some(
                wide(slider, t!("{what} of {name}", what = slides.label(), name))
                    .into_any_element(),
            ),
            None => Some(sides(name, cx).into_any_element()),
        };
        row_place()
            .child(about(output, detail, member.is_connected, cx))
            .children(end)
            .into_any_element()
    }

    /// The volume of all linked speakers.
    fn all_row(&self, cx: &App) -> Option<Div> {
        let slider = self.all.as_ref()?;
        let (volume, is_same) = self.volume_of_all(cx)?;
        let detail = if is_same {
            format!("{volume}%").into()
        } else {
            t!("Mixed").into()
        };
        let label = t!("All speakers").into();
        Some(
            row_place()
                .child(line(
                    Glyph::VolumeHigh,
                    label,
                    Some(detail),
                    true,
                    false,
                    cx,
                ))
                .child(wide(slider, t!("Volume of all speakers"))),
        )
    }

    /// What the person should know about a linked speaker.
    fn note(&self, member: &Member) -> Option<&'static str> {
        if !member.is_connected {
            return Some(t!("Not connected"));
        }
        if member.came_back {
            return Some(t!("Calibrate again"));
        }
        let (_, heard) = self.heard.iter().find(|(name, _)| *name == member.name)?;
        match heard {
            Heard::After(_) => None,
            Heard::Muted => Some(t!("Was muted")),
            Heard::Not => Some(t!("Not heard")),
        }
    }
}

impl Render for LinkPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let group = linked();
        let is_calibrating = self.calibration.is_some();
        let is_playing = group.is_some() && !is_calibrating;
        let members = group.map(|group| group.members()).unwrap_or_default();
        // Those that were unplugged stay, as they join again by themselves.
        let missing = members.iter().filter(|member| {
            let mut connected = self.connected.iter();
            !connected.any(|output| *output.name == *member.name)
        });
        let outputs: Vec<_> = (self.connected.iter().cloned())
            .chain(missing.map(|member| Output {
                name: member.name.clone().into(),
                is_built_in: false,
                volume: None,
            }))
            .collect();
        let rows: Vec<_> = (outputs.iter())
            .map(|output| {
                let member = members.iter().find(|member| *member.name == *output.name);
                self.row(output, member, cx)
            })
            .collect();
        let button = if is_calibrating {
            Button::new("link-cancel")
                .secondary()
                .label(t!("Cancel"))
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
        } else if is_playing {
            Button::new("link-off")
                .secondary()
                .label(t!("Turn off"))
                .on_click(cx.listener(|this, _, _, cx| this.turn_off(cx)))
        } else {
            Button::new("link-start")
                .primary()
                .label(t!("Start"))
                .disabled(self.chosen(cx).len() < 2)
                .on_click(cx.listener(|this, _, _, cx| this.calibrate(cx)))
        };
        let head = h_flex()
            .px_1()
            .pb_1()
            .gap_1()
            .child(
                icon_button("link-back", Glyph::ArrowLeft, t!("Back"), cx)
                    .small()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Back))),
            )
            .child(title("Orbit Link").flex_1())
            .when(is_playing, |this| {
                let button = |id, glyph, slides: Slides| {
                    icon_toggle(id, glyph, slides.label(), self.shows(slides), cx)
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle(slides, cx)))
                };
                this.child(button("link-volume", Glyph::VolumeHigh, Slides::Volume))
                    .child(button("link-timing", Glyph::Sliders, Slides::Timing))
                    .child(
                        icon_button("link-again", Glyph::Refresh, t!("Calibrate again"), cx)
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.calibrate(cx))),
                    )
            });
        v_flex()
            .w_full()
            .child(head)
            .children(self.all_row(cx).filter(|_| is_playing))
            .child(
                v_flex()
                    .id("link-speakers")
                    .max_h(MOST_HEIGHT)
                    .overflow_y_scroll()
                    .children(rows),
            )
            .children(self.problem.map(|problem| {
                div()
                    .px(SIDE)
                    .pt_2()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(problem)
            }))
            .child(div().px(SIDE).pt_3().pb_1().child(button.w_full()))
    }
}

fn row_place() -> Div {
    h_flex()
        .w_full()
        .flex_none()
        .h(ROW)
        .px(SIDE)
        .gap_3()
        .text_sm()
}

fn wide(slider: &Entity<SliderState>, label: impl Into<SharedString>) -> Div {
    let slider = Slider::new(slider).accessibility_label(label);
    div().flex_none().w(px(112.)).child(slider)
}

/// The volume of all of these together, and whether they are about the same.
fn average(volumes: &[f32]) -> Option<(f32, bool)> {
    let least = volumes.iter().copied().reduce(f32::min)?;
    let most = volumes.iter().copied().reduce(f32::max)?;
    let average = volumes.iter().sum::<f32>() / volumes.len() as f32;
    Some((average.round(), most - least <= SAME))
}

fn connected_members(group: &Group) -> usize {
    let members = group.members();
    members.iter().filter(|member| member.is_connected).count()
}

fn speaker<'a>(settings: &'a Settings, name: &str) -> Option<&'a Speaker> {
    (settings.orbit_link.iter()).find(|speaker| speaker.name == name)
}

fn edit(settings: &mut Settings, name: &str, edit: impl FnOnce(&mut Speaker)) {
    let mut speakers = settings.orbit_link.iter_mut();
    if let Some(speaker) = speakers.find(|speaker| speaker.name == name) {
        edit(speaker);
    }
}

fn toggle(settings: &mut Settings, name: &str) {
    let speakers = &mut settings.orbit_link;
    match speakers.iter().position(|speaker| speaker.name == name) {
        Some(ix) => {
            speakers.remove(ix);
        }
        None => speakers.push(Speaker {
            name: name.to_owned(),
            ..Default::default()
        }),
    }
}

/// How the timing of a speaker was changed.
fn timing(later: f32) -> SharedString {
    let much = later.abs().round();
    match later {
        _ if much == 0. => "0 ms".into(),
        later if later > 0. => t!("{count} ms later", count = much).into(),
        _ => t!("{count} ms sooner", count = much).into(),
    }
}

/// The buttons for what a speaker plays.
fn sides(name: &SharedString, cx: &App) -> Div {
    let theme = cx.theme();
    let chosen = speaker(settings::get(cx), name).map_or(Side::Both, |speaker| speaker.side);
    let all = [
        (Side::Left, t!("L"), t!("Left")),
        (Side::Both, t!("Both"), t!("Both sides")),
        (Side::Right, t!("R"), t!("Right")),
    ];
    h_flex()
        .flex_none()
        .gap(px(2.))
        // The letters end where the button below does.
        .mr(-SIDE_PADDING)
        .children(all.map(|(side, short, label)| {
            let is_chosen = side == chosen;
            let (raised, bright) = (theme.secondary, theme.foreground);
            let name = name.to_string();
            Pressable::new(SharedString::from(format!("{label}-{name}")))
                .accessibility_label(if is_chosen {
                    t!("{name}, chosen", name = format!("{name}: {label}"))
                } else {
                    format!("{name}: {label}")
                })
                .flex()
                .items_center()
                .justify_center()
                .h_6()
                .min_w_6()
                .px(SIDE_PADDING)
                .rounded(theme.radius)
                .text_xs()
                .text_color(theme.muted_foreground)
                .hover(move |style| style.text_color(bright))
                .focus_visible(move |style| style.bg(raised))
                .when(is_chosen, |this| {
                    this.bg(bright.opacity(0.14)).text_color(bright)
                })
                .on_click(move |_, _, cx| {
                    settings::change(cx, |settings| {
                        edit(settings, &name, |speaker| speaker.side = side);
                    });
                })
                .child(short)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speaker_can_be_checked_and_unchecked() {
        let mut settings = Settings::default();
        toggle(&mut settings, "Kitchen");
        toggle(&mut settings, "Desk");
        edit(&mut settings, "Desk", |speaker| speaker.side = Side::Left);
        assert_eq!(speaker(&settings, "Desk").unwrap().side, Side::Left);
        assert_eq!(speaker(&settings, "Kitchen").unwrap().side, Side::Both);
        toggle(&mut settings, "Kitchen");
        assert!(speaker(&settings, "Kitchen").is_none());
        assert_eq!(settings.orbit_link.len(), 1);
    }

    #[test]
    fn speakers_with_other_steps_are_as_loud() {
        assert_eq!(average(&[]), None);
        assert_eq!(average(&[50., 53., 50.]), Some((51., true)));
        assert_eq!(average(&[20., 60.]), Some((40., false)));
    }

    #[test]
    fn the_timing_is_told_in_words() {
        assert_eq!(timing(0.), "0 ms");
        assert_eq!(timing(-0.), "0 ms");
        assert_eq!(timing(20.), "20 ms later");
        assert_eq!(timing(-5.), "5 ms sooner");
    }
}
