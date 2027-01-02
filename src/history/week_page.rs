use std::{collections::HashMap, sync::Arc};

use chrono::{Days, Local, NaiveDate};
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FontWeight, Pixels, SharedString, Task, Window,
    base::Button as Pressable,
    component::{ActiveTheme, h_flex, scroll::ScrollableElement, tooltip::Tooltip, v_flex},
    div,
    prelude::*,
    px, relative, retain_all, white,
};

use super::{
    History,
    week::{DAYS, Week, first_day, spoken},
};
use crate::{
    language,
    library::{
        CARD_PADDING, CollectionMenu, Library, Open, SongMenu, artwork, head_start, message,
        row_end, sign_in_first, song_cover, song_like, song_names, song_row, song_skeleton,
        try_again,
    },
    player::{Playback, observe_song},
    spotify::{Collection, Song},
    ui::{bone, fade_in, folding_title, heading, pulse, track_width},
};

/// As many songs as fit beside the triangle.
const SONGS: usize = 6;
/// How many artists make the triangle.
const TOP: usize = 3;
const TRIANGLE_WIDTH: Pixels = px(400.);
/// The same as that of the songs.
const TRIANGLE_HEIGHT: Pixels = px(336.);
/// From this width on, there is room for the songs beside the artists.
const WIDE: Pixels = px(720.);
const BAR_HEIGHT: Pixels = px(64.);
/// The mark with an artist's place, with the edge around it.
const RANK_SIZE: Pixels = px(32.);
/// Room for the number of a song.
const NUMBER_WIDTH: Pixels = px(16.);
/// What is left of the bar on a day without music.
const STUB: Pixels = px(4.);

/// How large an artist's picture is.
fn picture_size(place: usize) -> Pixels {
    if place == 0 { px(176.) } else { px(120.) }
}

/// Where an artist is in the triangle. The second and third move up beside the name of the first.
fn corner(place: usize) -> Div {
    let size = picture_size(place);
    let room = div().absolute().w(size);
    match place {
        0 => room.top_0().left((TRIANGLE_WIDTH - size) / 2.),
        1 => room.bottom_0().left_0(),
        _ => room.bottom_0().right_0(),
    }
}

/// How long and to what the person listened in the last seven days.
pub struct WeekPage {
    history: Entity<History>,
    library: Entity<Library>,
    playback: Entity<Playback>,
    today: NaiveDate,
    week: Week,
    /// Something played since. It is only looked at when the page is in view.
    is_stale: bool,
    /// The most played ones, once all titles are known.
    artists: Option<Vec<Collection>>,
    /// Artists with their pictures, by URI.
    pictured: HashMap<Arc<str>, Collection>,
    looking_up: HashMap<Arc<str>, Task<()>>,
    /// The width for cards, once it has been laid out.
    width: Pixels,
}

impl WeekPage {
    pub fn new(
        history: Entity<History>,
        library: Entity<Library>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        observe_song(&playback, cx);
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        cx.observe(&history, |this, _, cx| this.recount(cx))
            .detach();
        Self {
            history,
            library,
            playback,
            today: Local::now().date_naive(),
            week: Week::default(),
            is_stale: true,
            artists: None,
            pictured: HashMap::new(),
            looking_up: HashMap::new(),
            width: px(0.),
        }
    }

    /// Counts again, for when someone comes here.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.history.update(cx, |history, _| history.ask_again());
        self.recount(cx);
    }

    fn recount(&mut self, cx: &mut Context<Self>) {
        self.is_stale = true;
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.today = Local::now().date_naive();
        let history = self.history.read(cx);
        self.week = Week::of(history.plays(), self.today);
        let songs = history.songs();
        let is_known = self
            .week
            .songs
            .iter()
            .all(|(uri, _)| songs.contains_key(uri));
        if !is_known {
            if !history.has_failed() {
                let uris = self.week.songs.iter().map(|(uri, _)| &**uri);
                self.history
                    .update(cx, |history, cx| history.look_up(uris, cx));
            }
            return;
        }
        let artists = self.week.artists(songs).into_iter();
        let artists = artists.filter_map(|(artist, count)| {
            let mut artist = artist.collection()?;
            artist.detail = plays(count).into();
            Some(artist)
        });
        let artists: Vec<_> = artists.take(TOP).collect();
        for artist in &artists {
            self.look_up(artist, cx);
        }
        self.artists = Some(artists);
    }

    /// Gets an artist's picture.
    fn look_up(&mut self, artist: &Collection, cx: &mut Context<Self>) {
        let uri = artist.uri.clone();
        if self.looking_up.contains_key(&uri) {
            return;
        }
        let known = artist.clone();
        let found = self
            .library
            .update(cx, |library, cx| library.look_up(known, cx));
        let key = uri.clone();
        let task = cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(found) => {
                    this.pictured.insert(uri, found);
                    cx.notify();
                }
                Err(error) => {
                    log::error!("Could not look up an artist: {error}");
                    this.looking_up.remove(&uri);
                }
            });
        });
        self.looking_up.insert(key, task);
    }

    /// Plays the top songs from this one on, or pauses and resumes it if it is the current one.
    fn play_song(&mut self, ix: usize, cx: &mut Context<Self>) {
        let songs: Arc<[String]> = self.week.songs.iter().map(|(uri, _)| uri.clone()).collect();
        if ix >= songs.len() {
            return;
        }
        self.playback.update(cx, |playback, cx| {
            playback.play_or_pause(songs, ix);
            cx.notify();
        });
    }

    fn render_time(&self, cx: &App) -> Div {
        let minutes = (self.week.total() / 60.).round() as u32;
        let part = |number: u32, unit: &'static str| {
            h_flex()
                .items_baseline()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(48.))
                        .line_height(px(52.))
                        .font_weight(FontWeight::BOLD)
                        .child(number.to_string()),
                )
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(unit),
                )
        };
        let (hours, minutes) = (minutes / 60, minutes % 60);
        let listened = match self.week.comparison() {
            Some(comparison) => t!("of music, {comparison}", comparison),
            None => t!("of music").into(),
        };
        v_flex()
            .flex_none()
            .gap_1()
            .child(
                h_flex()
                    .items_baseline()
                    .gap_3()
                    .when(hours > 0, |this| this.child(part(hours, t!("h"))))
                    .when(hours == 0 || minutes > 0, |this| {
                        this.child(part(minutes, t!("min")))
                    }),
            )
            .child(
                div()
                    .text_sm()
                    .line_height(px(20.))
                    .text_color(cx.theme().muted_foreground)
                    .child(listened),
            )
    }

    /// A bar for each day. The day with the most music stands out.
    fn render_days(&self, cx: &App) -> Div {
        let theme = cx.theme();
        let most = self.week.days.iter().copied().fold(1., f32::max);
        let first = first_day(self.today);
        let days = (0..DAYS).map(|ix| {
            let seconds = self.week.days[ix];
            let day = first + Days::new(ix as u64);
            let label = SharedString::from(spoken(seconds));
            let (color, text) = if seconds == most {
                (theme.foreground, theme.foreground)
            } else if seconds > 0. {
                (theme.foreground.opacity(0.3), theme.muted_foreground)
            } else {
                (theme.secondary, theme.muted_foreground)
            };
            v_flex()
                .id(("day", ix))
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
                .child(
                    v_flex().h(BAR_HEIGHT).w_full().justify_end().child(
                        div()
                            .w_full()
                            .h((BAR_HEIGHT * (seconds / most)).max(STUB))
                            .rounded(px(6.))
                            .bg(color),
                    ),
                )
                .child(
                    div()
                        .text_xs()
                        // As tall as the line below the time, so both are level.
                        .line_height(px(20.))
                        .text_color(text)
                        .child(language::short_weekday(day)),
                )
        });
        h_flex().flex_1().min_w_0().gap_2().children(days)
    }

    /// The top three in a triangle, the first at the top.
    fn render_artists(&self, cx: &mut Context<Self>) -> Option<Div> {
        let section = v_flex()
            .flex_none()
            .child(folding_title(t!("Top artists"), None, cx));
        let room = div().relative().mx_2().w(TRIANGLE_WIDTH).h(TRIANGLE_HEIGHT);
        let Some(artists) = &self.artists else {
            let shapes = (0..TOP).map(|place| {
                corner(place).child(bone(cx).size(picture_size(place)).rounded_full())
            });
            return Some(section.child(pulse("artists-loading", room.children(shapes))));
        };
        if artists.is_empty() {
            return None;
        }
        let artists = artists.iter().enumerate();
        let artists: Vec<_> = artists
            .map(|(place, artist)| corner(place).child(self.render_artist(place, artist, cx)))
            .collect();
        Some(section.child(fade_in("top-artists", room.children(artists))))
    }

    fn render_artist(
        &self,
        place: usize,
        artist: &Collection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let size = picture_size(place);
        let theme = cx.theme();
        let mut artist = artist.clone();
        if let Some(pictured) = self.pictured.get(&artist.uri) {
            artist.cover.clone_from(&pictured.cover);
            artist.thumbnail.clone_from(&pictured.thumbnail);
        }
        let is_first = place == 0;
        let (background, foreground) = (theme.background, theme.foreground);
        let ring = theme.ring;
        let rank = h_flex()
            .absolute()
            .bottom_0()
            .left((size - RANK_SIZE) / 2.)
            .mb(-RANK_SIZE / 2.)
            .size(RANK_SIZE)
            .justify_center()
            .rounded_full()
            // Cuts it out of the picture.
            .border_4()
            .border_color(background)
            .bg(foreground)
            .text_color(background)
            .text_xs()
            .font_weight(FontWeight::BOLD)
            .child((place + 1).to_string());
        let menu = CollectionMenu {
            library: self.library.clone(),
            playback: self.playback.clone(),
            collection: artist.clone(),
        };
        let name = SharedString::from(&artist.name);
        let label = t!(
            "Number {place}, {name}, {plays}",
            place = place + 1,
            name,
            plays = artist.detail
        );
        let button = Pressable::new(("top-artist", place))
            .accessibility_label(label)
            // Clicking must not take focus, or Space would press this instead of playing.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .group(name.clone())
            .flex()
            .flex_col()
            .items_center()
            .justify_start()
            .w_full()
            .cursor_pointer()
            .focus_visible(move |style| style.text_color(ring))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(size)
                    .child(artwork(&artist, &artist.cover, size, size / 2., cx))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded_full()
                            // Pictures are what they are in every theme, and so is what lies on
                            // them.
                            .bg(white().opacity(0.16))
                            .opacity(0.)
                            .group_hover(name.clone(), |style| style.opacity(1.)),
                    )
                    .child(rank),
            )
            .child(
                div()
                    .max_w_full()
                    .pt(px(18.))
                    .truncate()
                    .text_sm()
                    .line_height(px(20.))
                    .when(is_first, |this| this.text_base())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                div()
                    .text_xs()
                    .line_height(px(16.))
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from(&artist.detail)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.library
                    .update(cx, |_, cx| cx.emit(Open(artist.clone())));
            }));
        menu.on(button).into_any_element()
    }

    fn render_songs(&self, cx: &mut Context<Self>) -> Div {
        let section = v_flex()
            .flex_none()
            .child(folding_title(t!("Top songs"), None, cx));
        if self.artists.is_none() {
            // The covers come after the numbers.
            let shapes = (0..SONGS).map(|_| song_skeleton(cx).pl(px(8.) + NUMBER_WIDTH + px(12.)));
            return section.child(pulse("top-songs-loading", v_flex().children(shapes)));
        }
        let history = self.history.read(cx);
        let songs = self.week.songs.iter().enumerate();
        let songs = songs.filter_map(|(ix, (uri, count))| {
            Some((ix, uri, *count, history.songs().get(uri)?.as_ref()?))
        });
        let rows = songs.take(SONGS).enumerate();
        let rows = rows.map(|(place, (ix, uri, count, song))| {
            self.render_song(place, ix, uri, count, song, cx)
        });
        section.child(fade_in("top-songs", v_flex().children(rows)))
    }

    fn render_song(
        &self,
        place: usize,
        ix: usize,
        uri: &str,
        count: usize,
        song: &Song,
        cx: &Context<Self>,
    ) -> AnyElement {
        let playback = self.playback.read(cx);
        let menu = SongMenu {
            library: self.library.clone(),
            playback: self.playback.clone(),
            uri: uri.to_owned(),
            song: Some(song.clone()),
            place: None,
        };
        let row = song_row(("top-song", ix), Some(song), playback.can_play(), cx)
            .on_click(cx.listener(move |this, _, _, cx| this.play_song(ix, cx)))
            .on_hover(head_start(&self.playback, uri))
            .child(
                div()
                    .flex_none()
                    .w(NUMBER_WIDTH)
                    .text_color(cx.theme().muted_foreground)
                    .child((place + 1).to_string()),
            )
            .child(song_cover(Some(song), playback.is_current(uri), cx))
            .child(song_names(song, &self.library, cx))
            .child(song_like(&self.library, uri, cx))
            .child(row_end(plays(count), px(56.), menu.clone(), cx));
        menu.on_row(("swipe-top-song", ix), row, cx)
            .into_any_element()
    }

    fn render_contents(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.library.read(cx).is_connected() {
            return sign_in_first(
                t!("Sign in with Spotify to see your week"),
                &self.library,
                cx,
            )
            .into_any_element();
        }
        if self.week.is_empty() {
            return message(t!("Play some music to see your week here"), cx).into_any_element();
        }
        if self.artists.is_none() && self.history.read(cx).has_failed() {
            return message(t!("Couldn't load your week"), cx)
                .child(try_again(cx.listener(|this, _, _, cx| this.open(cx))))
                .into_any_element();
        }
        let artists = self.render_artists(cx);
        let songs = self.render_songs(cx);
        // The songs go below the artists where there is no room for them beside.
        let is_wide = self.width >= WIDE;
        let time = self.render_time(cx);
        let tops = if is_wide {
            // The days start where the songs do.
            h_flex()
                .items_start()
                .gap_4()
                .children(artists)
                .child(songs.flex_1().min_w_0())
        } else {
            v_flex()
                .gap_6()
                .children(artists.map(|artists| artists.items_center()))
                .child(songs)
        };
        let sections = track_width(v_flex(), |this| &mut this.width, cx)
            .w_full()
            .pt_4()
            .pb_8()
            .gap_8()
            .when(self.width > px(0.), |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .px_2()
                        .gap_8()
                        .items_end()
                        .child(if is_wide {
                            time.w(TRIANGLE_WIDTH)
                        } else {
                            time.w(relative(0.45))
                        })
                        .child(self.render_days(cx)),
                )
                .child(tops)
            });
        div()
            .id("week")
            .size_full()
            .overflow_y_scrollbar()
            // The covers line up with the title, and their hover reaches past it.
            .child(div().px(px(32.) - CARD_PADDING).child(sections))
            .into_any_element()
    }
}

impl Render for WeekPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.is_stale) {
            self.refresh(cx);
        }
        v_flex()
            .size_full()
            .pt_8()
            // Lets go of the covers when the page closes.
            .image_cache(retain_all("week-covers"))
            .child(
                v_flex().px_8().child(heading(t!("My Week"))).child(
                    div()
                        .text_sm()
                        .line_height(px(20.))
                        .text_color(cx.theme().muted_foreground)
                        .child(dates(self.today)),
                ),
            )
            .child(div().flex_1().min_h_0().child(self.render_contents(cx)))
    }
}

/// The days of the week that ends `today`.
fn dates(today: NaiveDate) -> String {
    language::days(first_day(today), today)
}

fn plays(count: usize) -> SharedString {
    match count {
        1 => t!("1 play").into(),
        _ => t!("{count} plays", count).into(),
    }
}
