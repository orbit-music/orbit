//! The parts of a song in a list.

use gpui_kit::{
    App, Div, ElementId, Entity, FontWeight, Pixels, SharedString, Window,
    base::Button as Pressable,
    black,
    component::{ActiveTheme, Icon, h_flex, v_flex},
    div,
    prelude::*,
    px, white,
};

use super::{Library, artist_links, credit_link};
use crate::{
    player::Playback,
    spotify::Song,
    ui::{Cover, Glyph, bone, cover, text_bone},
};

const ROW_HEIGHT: Pixels = px(56.);
pub const ROW_COVER: Pixels = px(40.);
const COVER_RADIUS: Pixels = px(6.);
/// The group of everything in a row, for what shows while the pointer is on it.
pub const SONG_ROW: &str = "song-row";

/// The empty row. Its song is missing until its title is loaded.
pub fn song_row(
    id: impl Into<ElementId>,
    song: Option<&Song>,
    can_play: bool,
    cx: &App,
) -> Pressable {
    let hover = cx.theme().list_hover;
    let label = match song {
        Some(song) => SharedString::from(format!("{}, {}", song.title, song.artist_names())),
        None => t!("Song").into(),
    };
    Pressable::new(id)
        .accessibility_label(label)
        .disabled(!can_play)
        .group(SONG_ROW)
        // Clicking must not take focus, or Space would press the row instead of playing.
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .flex()
        .w_full()
        .h(ROW_HEIGHT)
        .px_2()
        .gap_3()
        .items_center()
        .justify_start()
        .rounded(cx.theme().radius)
        .text_sm()
        .line_height(px(20.))
        .when(can_play, |this| this.hover(move |style| style.bg(hover)))
        .focus_visible(move |style| style.bg(hover))
}

/// Gives a song a head start while the pointer rests on what plays it.
pub fn head_start(
    playback: &Entity<Playback>,
    uri: &str,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let (playback, uri) = (playback.clone(), SharedString::from(uri.to_owned()));
    move |there, _, cx| playback.update(cx, |playback, cx| playback.point_at(&uri, *there, cx))
}

/// The song's cover, marked if it is the current song.
pub fn song_cover(song: Option<&Song>, is_current: bool, cx: &App) -> Div {
    let art = Cover {
        urls: song.map_or(&[], |song| song.thumbnail.as_slice()),
        glyph: Glyph::AudioLines,
        size: ROW_COVER,
        radius: COVER_RADIUS,
    };
    cover(art, cx).relative().when(is_current, |this| {
        this.child(
            h_flex()
                .absolute()
                .inset_0()
                .justify_center()
                .rounded(COVER_RADIUS)
                // Covers are what they are in every theme, and so is what lies on them.
                .bg(black().opacity(0.6))
                .child(current_mark(cx).text_color(white())),
        )
    })
}

/// Marks the current song.
pub fn current_mark(cx: &App) -> Icon {
    Icon::new(Glyph::AudioLines)
        .size(px(18.))
        .text_color(cx.theme().foreground)
}

/// The title above the artists.
pub fn song_names(song: &Song, library: &Entity<Library>, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(SharedString::from(&song.title)),
        )
        .child(
            artist_links(&song.artists, library, cx)
                .text_xs()
                .line_height(px(16.))
                .text_color(cx.theme().muted_foreground),
        )
}

/// Where a row will be.
pub fn song_skeleton(cx: &App) -> Div {
    h_flex()
        .flex_none()
        .w_full()
        .h(ROW_HEIGHT)
        .px_2()
        .gap_3()
        .child(bone(cx).size(ROW_COVER).rounded(COVER_RADIUS))
        .child(names_skeleton(cx))
}

/// Where the title and the artists will be.
pub fn names_skeleton(cx: &App) -> Div {
    v_flex()
        .gap_2()
        .child(text_bone(px(150.), cx))
        .child(text_bone(px(90.), cx))
}

/// Rows next to each other, to be read from left to right.
pub fn two_columns(rows: impl IntoIterator<Item = impl IntoElement>) -> Div {
    let mut columns = [Vec::new(), Vec::new()];
    for (ix, row) in rows.into_iter().enumerate() {
        columns[ix % 2].push(row);
    }
    h_flex()
        .items_start()
        .gap_4()
        .children(columns.map(|rows| v_flex().flex_1().min_w_0().children(rows)))
}

pub fn song_album(song: &Song, library: &Entity<Library>, cx: &App) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .text_color(cx.theme().muted_foreground)
        .child(credit_link("album", &song.album, library, cx))
}
