use gpui_kit::{
    App, Div, ElementId, Entity, SharedString,
    base::Button as Pressable,
    component::{ActiveTheme, h_flex},
    div,
    prelude::*,
};

use super::{Library, Open};
use crate::spotify::{Collection, Credit};

/// The artists, each of which opens their page. If there is no room for all, the last ones give
/// way first.
pub fn artist_links(artists: &[Credit], library: &Entity<Library>, cx: &App) -> Div {
    let names = artists.iter().enumerate().map(|(ix, artist)| {
        let mut name = h_flex()
            .min_w_0()
            .overflow_hidden()
            .when(ix > 0, |this| {
                this.child(div().flex_none().child(",\u{a0}"))
            })
            .child(credit_link(("artist", ix), artist, library, cx));
        name.style().flex_shrink = Some(1000_f32.powi(ix.min(4) as i32));
        name
    });
    h_flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .children(names)
}

/// A name that opens the page of what it stands for, if Spotify has one.
pub fn credit_link(
    id: impl Into<ElementId>,
    credit: &Credit,
    library: &Entity<Library>,
    cx: &App,
) -> Div {
    let name = SharedString::from(&credit.name);
    let text = div().min_w_0().truncate();
    match credit.collection() {
        Some(collection) => {
            let bright = cx.theme().foreground;
            let link = opens(id, collection, library)
                .max_w_full()
                .hover(move |style| style.underline().text_decoration_wavy().text_color(bright))
                .child(div().min_w_0().truncate().child(name));
            h_flex().min_w_0().child(link)
        }
        None => text.child(name),
    }
}

/// Opens the page of a collection when it is pressed, whatever it looks like.
fn opens(id: impl Into<ElementId>, collection: Collection, library: &Entity<Library>) -> Pressable {
    let library = library.clone();
    Pressable::new(id)
        .accessibility_label(SharedString::from(&collection.name))
        // There can be several in each row of a long list, which Tab would take forever to pass.
        .tab_stop(false)
        // Clicking must not take focus, or Space would press this instead of playing.
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .on_click(move |_, _, cx| {
            // What this is in may do something else when it is clicked, like play the song.
            cx.stop_propagation();
            library.update(cx, |_, cx| cx.emit(Open(collection.clone())));
        })
        .min_w_0()
        .line_height(gpui_kit::relative(1.4))
        .cursor_pointer()
}
