use std::sync::Arc;

use chrono::Timelike;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, FontWeight, Pixels,
    SharedString, Task, Window,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        scroll::ScrollableElement,
        v_flex,
    },
    div,
    prelude::*,
    px, retain_all,
};

use super::art::Art;
use crate::{
    account::{Account, Status},
    library::{
        CARD_PADDING, Library, Tab, card, card_skeleton, columns, song_cover, song_length,
        song_names, song_row, song_skeleton, two_columns,
    },
    player::Playback,
    spotify::{Collection, Kind, Song},
    ui::{Glyph, bone, fade_in, pulse, section_title, text_bone, track_width},
};

const HERO_HEIGHT: Pixels = px(300.);
/// How many of the latest liked songs to show, in two columns.
const LATEST: usize = 8;

/// Someone wants to see something else.
pub enum Go {
    Library(Tab),
    Collection(Collection),
}

pub struct HomePage {
    account: Entity<Account>,
    library: Entity<Library>,
    playback: Entity<Playback>,
    art: Entity<Art>,
    /// The liked songs that `latest` was loaded for.
    liked_songs: Option<Arc<[String]>>,
    /// By position in the liked songs. Absent until loaded.
    latest: Option<Vec<(usize, Song)>>,
    loading: Task<()>,
    /// The width for cards, once it has been laid out.
    width: Pixels,
}

impl EventEmitter<Go> for HomePage {}

/// What this page shows of playback.
#[derive(PartialEq)]
struct Shown {
    track: Option<SharedString>,
    playing: bool,
    starting: bool,
    connected: bool,
    needs_premium: bool,
}

impl Shown {
    fn of(playback: &Playback) -> Self {
        Self {
            track: playback.track().map(|track| track.uri().clone()),
            playing: playback.is_playing(),
            starting: playback.is_starting(),
            connected: playback.is_connected(),
            needs_premium: playback.needs_premium(),
        }
    }
}

impl HomePage {
    pub fn new(
        account: Entity<Account>,
        library: Entity<Library>,
        playback: Entity<Playback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&account, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |this, _, cx| this.load_latest(cx))
            .detach();
        // Playback changes several times a second. Only what is shown here matters.
        let mut shown = Shown::of(playback.read(cx));
        cx.observe(&playback, move |_, playback, cx| {
            let now = Shown::of(playback.read(cx));
            if shown != now {
                shown = now;
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            art: cx.new(|cx| Art::new(playback.clone(), window, cx)),
            account,
            library,
            playback,
            liked_songs: None,
            latest: None,
            loading: Task::ready(()),
            width: px(0.),
        };
        this.load_latest(cx);
        this
    }

    /// Fetches the titles of the latest liked songs, if those are others than before.
    fn load_latest(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let liked = self.library.read(cx).liked_songs().cloned();
        if liked == self.liked_songs {
            return;
        }
        self.liked_songs = liked.clone();
        let Some(liked) = liked else {
            self.latest = None;
            return;
        };
        let uris = liked.iter().take(LATEST).cloned().collect();
        let songs = self
            .library
            .update(cx, |library, cx| library.songs(uris, cx));
        self.loading = cx.spawn(async move |this, cx| {
            let songs = songs.await;
            let _ = this.update(cx, |this, cx| {
                match songs {
                    Ok(songs) => {
                        let songs = songs.into_iter().enumerate();
                        let songs = songs.filter_map(|(ix, song)| Some((ix, song?)));
                        this.latest = Some(songs.collect());
                    }
                    Err(error) => {
                        log::error!("Could not load the latest liked songs: {error}");
                        // Tries again when the library is loaded again.
                        this.liked_songs = None;
                        this.latest.get_or_insert_default();
                    }
                }
                cx.notify();
            });
        });
    }

    fn play_or_pause(&mut self, cx: &mut Context<Self>) {
        self.playback.update(cx, |playback, cx| {
            playback.toggle_play();
            cx.notify();
        });
    }

    /// Plays the liked songs from this one on, or pauses and resumes it if it is the current one.
    fn play_song(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(songs) = self.liked_songs.clone() else {
            return;
        };
        self.playback.update(cx, |playback, cx| {
            playback.play_or_pause(songs, ix);
            cx.notify();
        });
    }

    fn render_hero(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let status = self.account.read(cx).status();
        let name = match status {
            Status::SignedIn(user) => Some(&user.name),
            _ => None,
        };
        let words = if matches!(status, Status::Loading | Status::Connecting) {
            // The name is about to join the greeting.
            let shapes = v_flex()
                .child(bone(cx).my(px(6.)).h(px(30.)).w(px(330.)).rounded(px(8.)))
                .child(text_bone(px(220.), cx).mt(px(14.)).mb(px(6.)));
            pulse("greeting-loading", shapes).into_any_element()
        } else {
            let title = greeting(chrono::Local::now().hour(), name);
            fade_in("greeting", self.render_words(title, cx)).into_any_element()
        };
        let button = if matches!(status, Status::SignedOut { .. }) {
            Button::new("home-sign-in")
                .primary()
                .icon(Icon::new(Glyph::Spotify).with_size(px(18.)))
                .label("Sign in with Spotify")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.account.update(cx, Account::sign_in);
                }))
        } else {
            let playback = self.playback.read(cx);
            let (glyph, label) = match playback.track() {
                Some(_) if playback.is_playing() => (Glyph::Pause, "Pause"),
                Some(_) => (Glyph::Play, "Resume"),
                None => (Glyph::Play, "Play liked songs"),
            };
            Button::new("home-play")
                .primary()
                .icon(Icon::new(glyph).with_size(px(14.)))
                .label(label)
                .disabled(!playback.is_connected())
                .when(playback.needs_premium(), |this| {
                    this.tooltip("Playing music needs Spotify Premium")
                })
                .on_click(cx.listener(|this, _, _, cx| this.play_or_pause(cx)))
        };
        div()
            .relative()
            .flex_none()
            .h(HERO_HEIGHT)
            .child(div().absolute().inset_0().child(self.art.clone()))
            .child(
                v_flex()
                    .size_full()
                    .px_8()
                    .justify_center()
                    .items_start()
                    .child(words)
                    .child(div().pt_6().child(button.h(px(40.)).px_5().rounded_full())),
            )
    }

    fn render_words(&self, title: SharedString, cx: &App) -> Div {
        v_flex()
            .child(
                div()
                    .max_w(px(420.))
                    .text_size(px(36.))
                    .line_height(px(42.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(
                div()
                    .max_w(px(340.))
                    .pt_2()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.subtitle(cx)),
            )
    }

    fn subtitle(&self, cx: &App) -> SharedString {
        let playback = self.playback.read(cx);
        if let Some(track) = playback.track() {
            let verb = if playback.is_playing() {
                "Playing"
            } else {
                "Paused on"
            };
            return format!("{verb} {} by {}", track.title, track.artist).into();
        }
        if playback.is_starting() {
            return "Getting your music…".into();
        }
        match (&self.liked_songs, self.library.read(cx).is_connected()) {
            (_, false) => "Your music shows up here once you're signed in.".into(),
            (Some(songs), _) if songs.len() > 1 => {
                format!("{} liked songs, ready when you are.", songs.len()).into()
            }
            _ => "Your music, ready when you are.".into(),
        }
    }

    /// One row of cards, as many as fit.
    fn render_shelf(
        &self,
        title: &'static str,
        tab: Tab,
        collections: Vec<Collection>,
        loading: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if (collections.is_empty() && !loading) || self.width == px(0.) {
            return None;
        }
        let columns = columns(self.width);
        let width = self.width / columns as f32;
        let shapes = loading.then(|| {
            let shapes = (0..columns).map(|_| card_skeleton(width, false, cx));
            pulse(
                SharedString::from(format!("{title} loading")),
                h_flex().children(shapes),
            )
        });
        let cards: Vec<AnyElement> = collections
            .into_iter()
            .take(columns)
            .map(|collection| {
                card(&collection, width, cx)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(Go::Collection(collection.clone()));
                    }))
                    .into_any_element()
            })
            .collect();
        let see_all = cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(Go::Library(tab)));
        Some(
            v_flex()
                .flex_none()
                .child(section_title(title, cx).on_click(see_all))
                .children(shapes)
                .when(!loading, |this| {
                    let id = SharedString::from(format!("{title} loaded"));
                    this.child(fade_in(id, h_flex().children(cards)))
                }),
        )
    }

    fn render_latest(&self, cx: &mut Context<Self>) -> Option<Div> {
        let Some(latest) = &self.latest else {
            let library = self.library.read(cx);
            // Liked songs arrive with the albums, and their titles after that.
            let loading = self.liked_songs.is_some() || library.is_loading(library.albums());
            let shapes = two_columns((0..LATEST).map(|_| song_skeleton(cx)));
            return loading.then(|| {
                v_flex()
                    .flex_none()
                    .child(section_title("Recently liked", cx))
                    .child(pulse("latest-loading", shapes))
            });
        };
        if latest.is_empty() {
            return None;
        }
        let playback = self.playback.read(cx);
        let can_play = playback.is_connected();
        let current = |ix: usize| {
            let uri = self.liked_songs.as_ref().and_then(|songs| songs.get(ix));
            uri.is_some_and(|uri| playback.is_current(uri))
        };
        let rows = latest.iter().map(|(ix, song)| {
            let ix = *ix;
            song_row(("latest", ix), Some(song), can_play, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.play_song(ix, cx)))
                .child(song_cover(Some(song), current(ix), cx))
                .child(song_names(song, cx))
                .child(song_length(song, cx))
        });
        let rows = two_columns(rows);
        let see_all = cx.listener(|this, _: &ClickEvent, _, cx| {
            let playlists = this.library.read(cx).playlists().collections();
            let liked = playlists.iter().find(|one| one.kind == Kind::LikedSongs);
            if let Some(liked) = liked.cloned() {
                cx.emit(Go::Collection(liked));
            }
        });
        Some(
            v_flex()
                .flex_none()
                .child(section_title("Recently liked", cx).on_click(see_all))
                .child(fade_in("latest", rows)),
        )
    }
}

impl Render for HomePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library.read(cx);
        // The liked songs have their own place below.
        let playlists = library.playlists().collections().iter();
        let playlists = playlists
            .filter(|playlist| playlist.kind == Kind::Playlist)
            .cloned()
            .collect();
        let albums = library.albums().collections().to_vec();
        let playlists_loading = library.is_loading(library.playlists());
        let albums_loading = library.is_loading(library.albums());

        let sections = track_width(v_flex(), |this| &mut this.width, cx)
            .w_full()
            .gap_6()
            .children(self.render_shelf(
                "Your playlists",
                Tab::Playlists,
                playlists,
                playlists_loading,
                cx,
            ))
            .children(self.render_latest(cx))
            .children(self.render_shelf("Saved albums", Tab::Albums, albums, albums_loading, cx));
        div()
            // Lets go of the covers when the page closes.
            .image_cache(retain_all("home-covers"))
            .id("home")
            .size_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .w_full()
                    .pb_8()
                    .child(self.render_hero(cx))
                    // The covers line up with the greeting, and their hover reaches past it.
                    .child(div().px(px(32.) - CARD_PADDING).child(sections)),
            )
    }
}

fn greeting(hour: u32, name: Option<&SharedString>) -> SharedString {
    let greeting = match hour {
        5..12 => "Good morning",
        12..18 => "Good afternoon",
        _ => "Good evening",
    };
    match name {
        Some(name) => format!("{greeting}, {name}").into(),
        None => greeting.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_greeting_follows_the_clock() {
        assert_eq!(greeting(8, None), "Good morning");
        assert_eq!(greeting(12, None), "Good afternoon");
        assert_eq!(
            greeting(2, Some(&"Someone".into())),
            "Good evening, Someone"
        );
    }
}
