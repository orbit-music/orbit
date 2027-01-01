use gpui_kit::{
    App, ClickEvent, Div, ElementId, SharedString, Window,
    base::Button,
    component::{ActiveTheme, Icon, tooltip::Tooltip},
    div,
    prelude::*,
    px,
};

use super::{Page, layout};
use crate::library::artwork;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One destination in the sidebar.
///
/// The highlight behind the selected row belongs to the list, because it glides between rows.
#[derive(IntoElement)]
pub struct Row {
    page: Page,
    selected: bool,
    expansion: f32,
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
            expansion: 1.,
            on_click: Box::new(on_click),
        }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// How far the sidebar is expanded, from 0 to 1.
    pub fn expansion(mut self, expansion: f32) -> Self {
        self.expansion = expansion;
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
        let selected = self.selected;
        let title_opacity = layout::title_opacity(self.expansion);
        let height = match &self.page {
            Page::Collection(_) => layout::PLAYLIST_HEIGHT,
            _ => layout::PAGE_HEIGHT,
        };
        let side = layout::side(height, self.expansion);
        let leading = match &self.page {
            Page::Collection(collection) => {
                let (size, radius) = (layout::COVER_SIZE, layout::COVER_RADIUS);
                let art = artwork(collection, &collection.thumbnail, size, radius, cx);
                art.into_any_element()
            }
            page => Icon::new(page.glyph())
                .size(layout::ICON_SIZE)
                .into_any_element(),
        };

        let row = Button::new(ElementId::from(group.clone()))
            .accessibility_label(title.clone())
            .on_click(self.on_click)
            // Clicking must not take focus, or Space would press the row instead of playing.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .group(group.clone())
            .aria_selected(self.selected)
            .flex_none()
            .justify_start()
            .w_full()
            .h(height)
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.transparent)
            .focus_visible(move |style| style.border_color(ring))
            .overflow_hidden()
            .text_color(color)
            // The selected row needs this too, although it looks the same. Without it, the row would
            // not notice the pointer leave, and stay bright once another one is selected.
            .hover(move |style| {
                let style = style.text_color(bright);
                if selected { style } else { style.bg(hover) }
            })
            .when(title_opacity == 0., |this| {
                let title = title.clone();
                this.tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
            })
            // Offsets the border and the space beside the row, or they would push the icon out of line.
            .child(cell().ml(-side - px(1.)).child(leading))
            .child(
                title_column(title_opacity)
                    .text_size(layout::TITLE_TEXT)
                    .child(title),
            );
        div().flex_none().px(side).mb(layout::ROW_GAP).child(row)
    }
}

/// The part of a row in the column of icons. It never moves.
pub fn cell() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(layout::CELL)
        .h_full()
}

/// Holds the button at the end of a row.
pub fn end(expansion: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .right(layout::button_inset(expansion))
        .flex()
        .items_center()
        .h_full()
}

/// The text beside the column. Its width is fixed so it does not reflow while the sidebar resizes.
pub fn title_column(opacity: f32) -> Div {
    div()
        .flex_none()
        .ml(layout::TITLE_GAP)
        .w(layout::TITLE_WIDTH)
        .truncate()
        .line_height(px(20.))
        .opacity(opacity)
}
