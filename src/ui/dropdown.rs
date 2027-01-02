use std::f32::consts::PI;

use gpui_kit::{
    App, Interactivity, StyleRefinement, Transformation, Window,
    component::{Icon, Selectable, button::Button, menu::DropdownMenu},
    prelude::*,
    px, radians,
};

use super::Glyph;

/// A button that opens a menu. Its chevron points down, and up while the menu is open.
#[derive(IntoElement)]
pub struct Dropdown {
    button: Button,
    is_open: bool,
}

impl Dropdown {
    pub fn new(button: Button) -> Self {
        Self {
            button,
            is_open: false,
        }
    }
}

impl RenderOnce for Dropdown {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.button.child(chevron(self.is_open).opacity(0.75))
    }
}

impl DropdownMenu for Dropdown {}

impl Selectable for Dropdown {
    fn selected(mut self, selected: bool) -> Self {
        self.button = self.button.selected(selected);
        self
    }

    fn is_selected(&self) -> bool {
        self.button.is_selected()
    }

    /// The menu says here whether it is open.
    fn open(mut self, open: bool) -> Self {
        self.button = self.button.open(open);
        self.is_open = open;
        self
    }

    fn is_open(&self) -> bool {
        self.is_open
    }
}

impl Styled for Dropdown {
    fn style(&mut self) -> &mut StyleRefinement {
        self.button.style()
    }
}

impl InteractiveElement for Dropdown {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.button.interactivity()
    }
}

pub fn chevron(is_open: bool) -> Icon {
    let turn = if is_open { PI } else { 0. };
    Icon::new(Glyph::ChevronDown)
        .size(px(16.))
        .transform(Transformation::rotate(radians(turn)))
}
