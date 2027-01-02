//! The part of the popup about what the app remembers and who sees it.

use gpui_kit::{
    App, ClickEvent, Entity, Global, WeakEntity, Window,
    component::{
        Disableable,
        button::{Button, ButtonVariants},
    },
    prelude::*,
};

use super::group::{Group, row};
use crate::{history::History, search::SearchPage};

/// Where the app keeps what the person did, so that it can be cleared from here.
struct Past {
    history: WeakEntity<History>,
    search: WeakEntity<SearchPage>,
}

impl Global for Past {}

pub fn keep_past(history: &Entity<History>, search: &Entity<SearchPage>, cx: &mut App) {
    cx.set_global(Past {
        history: history.downgrade(),
        search: search.downgrade(),
    });
}

/// Calls back when there is more or less to clear.
pub(super) fn observe_past<T: 'static>(cx: &mut Context<T>) {
    let Some(past) = cx.try_global::<Past>() else {
        return;
    };
    let (history, search) = (past.history.upgrade(), past.search.upgrade());
    if let Some(history) = history {
        cx.observe(&history, |_, _, cx| cx.notify()).detach();
    }
    if let Some(search) = search {
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
    }
}

/// What is kept about the person. All of it can be taken back after it is cleared.
pub(super) fn past(cx: &App) -> Group {
    let past = cx.try_global::<Past>();
    let history = past.and_then(|past| past.history.upgrade());
    let search = past.and_then(|past| past.search.upgrade());
    let plays = (history.as_ref()).map_or(0, |history| history.read(cx).plays().len());
    let searches = (search.as_ref()).map_or(0, |search| search.read(cx).recent_count());
    Group::new(t!("Only on this computer"))
        .child(row(
            t!("Listening history"),
            match plays {
                0 => t!("The songs you play show up in History and My Week").to_owned(),
                1 => t!("1 play, for History and My Week").to_owned(),
                count => t!("{count} plays, for History and My Week", count),
            },
            clear("clear-plays", t!("Clear the listening history"), plays, {
                move |_, window, cx| {
                    if let Some(history) = &history {
                        History::ask_to_clear(history, window, cx);
                    }
                }
            }),
            cx,
        ))
        .child(row(
            t!("Recent searches"),
            match searches {
                0 => t!("Your latest searches show up below the search bar").to_owned(),
                1 => t!("1 search, shown below the search bar").to_owned(),
                count => t!("{count} searches, shown below the search bar", count),
            },
            clear(
                "clear-searches",
                t!("Clear the recent searches"),
                searches,
                {
                    move |_, window, cx| {
                        if let Some(search) = &search {
                            SearchPage::ask_to_clear_recent(search, window, cx);
                        }
                    }
                },
            ),
            cx,
        ))
}

fn clear(
    id: &'static str,
    label: &'static str,
    count: usize,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id)
        .danger()
        .label(t!("Clear"))
        .accessibility_label(label)
        .disabled(count == 0)
        .on_click(on_click)
}
