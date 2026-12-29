use gpui_kit::{
    App, ClickEvent, Div, ElementId, SharedString, Window,
    base::Button,
    component::{ActiveTheme, Icon, tooltip::Tooltip},
    div,
    prelude::*,
    px,
};

use super::{Page, layout};
use crate::{library::artwork, spotify::Kind, ui::Glyph};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One destination in the sidebar.
///
/// The highlight behind the selected row belongs to the list, because it glides between rows.
#[derive(IntoElement)]
pub struct Row {
    page: Page,
    selected: bool,
    title_opacity: f32,
    on_click: ClickHandler,
}

impl Row {
    pub fn new(
        page: Page,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            page,
            selected: false,
            title_opacity: 1.,
            on_click: Box::new(on_click),
        }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn title_opacity(mut self, opacity: f32) -> Self {
        self.title_opacity = opacity;
        self
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let title = self.page.title();
        // Names can be the same, addresses cannot.
        let group = match &self.page {
            Page::Collection(collection) => SharedString::from(&collection.uri),
            _ => title.clone(),
        };
        let theme = cx.theme();
        let (hover, ring) = (theme.list_hover, theme.ring);
        let bright = theme.sidebar_accent_foreground;
        let color = if self.selected {
            bright
        } else {
            theme.sidebar_foreground
        };
        let leading = match &self.page {
            Page::Collection(collection)
                if collection.kind == Kind::LikedSongs || !collection.thumbnail.is_empty() =>
            {
                let (size, radius) = (layout::COVER_SIZE, layout::COVER_SIZE * 0.2);
                artwork(collection, &collection.thumbnail, size, radius, cx).into_any_element()
            }
            page => icon(page.glyph()).into_any_element(),
        };

        Button::new(ElementId::from(group.clone()))
            .accessibility_label(title.clone())
            .on_click(self.on_click)
            // Clicking must not take focus, or Space would press the row instead of playing.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .group(group.clone())
            .aria_selected(self.selected)
            .flex_none()
            .justify_start()
            .w_full()
            .h(layout::CELL)
            .mb(layout::ROW_GAP)
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.transparent)
            .focus_visible(move |style| style.border_color(ring))
            .overflow_hidden()
            .text_color(color)
            .when(!self.selected, |this| {
                this.hover(move |style| style.bg(hover).text_color(bright))
            })
            .when(self.title_opacity == 0., |this| {
                let title = title.clone();
                this.tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
            })
            // Offsets the border, which would otherwise push the icon off center.
            .child(cell().ml(px(-1.)).child(leading))
            .child(title_column(self.title_opacity).child(title))
    }
}

pub fn icon(glyph: Glyph) -> Icon {
    Icon::new(glyph).size(layout::ICON_SIZE)
}

/// The square that holds a row's icon, and never moves.
pub fn cell() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(layout::CELL)
}

/// The text beside the icon. Its width is fixed so it does not reflow while the sidebar resizes.
pub fn title_column(opacity: f32) -> Div {
    div()
        .flex_none()
        .w(layout::TITLE_WIDTH)
        .pl_1()
        .pr_2()
        .truncate()
        .line_height(px(20.))
        .opacity(opacity)
}
