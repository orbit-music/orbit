//! The part of the popup about swiping and the keyboard.

use gpui_kit::{
    Action, Anchor, App, SharedString, Window,
    component::{
        ActiveTheme, Side,
        button::{Button, ButtonVariants},
        h_flex,
        kbd::Kbd,
        menu::{DropdownMenu, PopupMenuItem},
        v_flex,
    },
    div,
    prelude::*,
    px,
};

use super::{
    OpenSettings, Settings, change,
    group::{Group, row},
    store::{SwipeAction, get},
};
use crate::{
    app::{Quit, WORKSPACE},
    library::NewPlaylist,
    lyrics::{CloseLyrics, ToggleLyrics},
    player::{NextTrack, PreviousTrack, ToggleMute, TogglePlay, ToggleQueue},
    search::OpenSearch,
    sidebar::ToggleSidebar,
};

pub fn controls(window: &Window, cx: &App) -> impl IntoElement {
    let settings = get(cx);
    let swiping = Group::new(t!("Swiping"))
        .child(row(
            t!("Swipe right"),
            t!("What two fingers on a song do"),
            swipe(
                t!("Swipe right"),
                settings.swipe_right,
                |settings, action| {
                    settings.swipe_right = action;
                },
            ),
            cx,
        ))
        .child(row(
            t!("Swipe left"),
            t!("The same in the other direction"),
            swipe(t!("Swipe left"), settings.swipe_left, |settings, action| {
                settings.swipe_left = action;
            }),
            cx,
        ));
    v_flex()
        .gap(px(28.))
        .child(swiping)
        .child(Group::new(t!("Keyboard")).child(shortcuts(window, cx)))
}

fn swipe(
    label: &'static str,
    chosen: SwipeAction,
    set: fn(&mut Settings, SwipeAction),
) -> impl IntoElement {
    Button::new(label)
        .secondary()
        .label(chosen.label())
        .accessibility_label(format!("{label}: {}", chosen.label()))
        .dropdown_caret(true)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let menu = menu.check_side(Side::Right);
            SwipeAction::ALL.into_iter().fold(menu, |menu, action| {
                menu.item(
                    PopupMenuItem::new(action.label())
                        .checked(action == chosen)
                        .on_click(move |_, _, cx| change(cx, |settings| set(settings, action))),
                )
            })
        })
}

fn shortcuts(window: &Window, cx: &App) -> impl IntoElement {
    let all: [(&'static str, Box<dyn Action>); 12] = [
        (t!("Play or pause"), Box::new(TogglePlay)),
        (t!("Next song"), Box::new(NextTrack)),
        (t!("Previous song"), Box::new(PreviousTrack)),
        (t!("Mute"), Box::new(ToggleMute)),
        (t!("Search"), Box::new(OpenSearch)),
        (t!("Lyrics"), Box::new(ToggleLyrics)),
        (t!("Close the lyrics"), Box::new(CloseLyrics)),
        (t!("Queue"), Box::new(ToggleQueue)),
        (t!("New playlist"), Box::new(NewPlaylist)),
        (t!("Fold the sidebar"), Box::new(ToggleSidebar)),
        (t!("Settings"), Box::new(OpenSettings)),
        (t!("Quit"), Box::new(Quit)),
    ];
    let muted = cx.theme().muted_foreground;
    let rows = all.into_iter().filter_map(|(label, action)| {
        let keys = if action.partial_eq(&CloseLyrics) {
            // Its symbol is one that few people know.
            Kbd::label("Esc")
        } else if action.partial_eq(&TogglePlay) {
            // The only key with a name to translate.
            Kbd::label(t!("Space"))
        } else {
            Kbd::binding_for_action(&*action, Some(WORKSPACE), window)?
        };
        Some(
            h_flex()
                .h(px(28.))
                .justify_between()
                .child(div().text_color(muted).child(SharedString::from(label)))
                .child(keys),
        )
    });
    v_flex().gap_1().text_sm().children(rows)
}
