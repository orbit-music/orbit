//! Finding a song in a playlist, and putting its songs in another order.

use std::{cmp::Ordering, collections::HashMap, sync::Arc};

use gpui_kit::{
    AnyElement, Context, Entity, Focusable, Pixels, ScrollStrategy, SharedString, Subscription,
    Task, Window,
    base::{Transition, transition},
    component::{
        ActiveTheme, Icon, Side, Sizable,
        input::{Escape, Input, InputEvent, InputState},
        menu::{DropdownMenu, PopupMenuItem},
    },
    div,
    prelude::*,
    px,
};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::{CollectionPage, RETRY_AFTER, Songs};
use crate::{
    language::Language,
    spotify::{Collection, Kind, Song},
    ui::{Glyph, icon_button, icon_toggle, loading_ring},
};

const FIELD_WIDTH: Pixels = px(200.);
const BUTTON_WIDTH: Pixels = px(32.);
/// How many titles to ask for at a time when all of them are needed.
const STEP: usize = 250;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    /// The order the playlist is in, or the latest first for the liked songs.
    #[default]
    Own,
    Title,
    Artist,
    Album,
    /// The latest first.
    Added,
    Length,
}

impl By {
    fn label(self, kind: Kind) -> &'static str {
        match self {
            By::Own if kind == Kind::LikedSongs => t!("Date added"),
            By::Own => t!("Playlist order"),
            By::Title => t!("Title"),
            By::Artist => t!("Artist"),
            By::Album => t!("Album"),
            By::Added => t!("Date added"),
            By::Length => t!("Length"),
        }
    }

    /// The liked songs already are in the order they were added.
    fn all(kind: Kind) -> &'static [By] {
        const ALL: [By; 6] = [
            By::Own,
            By::Added,
            By::Title,
            By::Artist,
            By::Album,
            By::Length,
        ];
        const LIKED: [By; 5] = [By::Own, By::Title, By::Artist, By::Album, By::Length];
        if kind == Kind::LikedSongs {
            &LIKED
        } else {
            &ALL
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sort {
    by: By,
    reversed: bool,
}

impl Sort {
    /// Choosing the same again turns it around.
    fn choose(self, by: By) -> Self {
        Self {
            by,
            reversed: self.by == by && !self.reversed,
        }
    }
}

pub struct Finder {
    field: Entity<InputState>,
    /// Whether the field shows instead of its button.
    is_open: bool,
    /// What to look for, ready to compare.
    words: Vec<String>,
    /// What was chosen, which shows once everything it needs is known.
    sort: Sort,
    /// When each song was added, once that was needed.
    dates: Option<HashMap<String, i64>>,
    /// Which songs show, by position. Missing if all do, as they are.
    order: Option<Arc<[usize]>>,
    /// Learning what is missing. Replacing it stops that.
    gathering: Option<Task<()>>,
    _typing: Subscription,
}

impl Finder {
    pub fn new(
        collection: &Collection,
        sort: Sort,
        window: &mut Window,
        cx: &mut Context<CollectionPage>,
    ) -> Self {
        let hint = match collection.kind {
            Kind::LikedSongs => t!("Search liked songs"),
            _ => t!("Search in playlist"),
        };
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let typing = cx.subscribe(&field, |this, field, event, cx| match event {
            InputEvent::Change => {
                let words = words(&field.read(cx).value());
                if this.finder.words != words {
                    this.finder.words = words;
                    this.arrange_anew(cx);
                }
            }
            InputEvent::Blur if field.read(cx).value().is_empty() => {
                this.finder.is_open = false;
                cx.notify();
            }
            _ => {}
        });
        // It is drawn as a part of the page, which is only drawn again if it changes.
        cx.observe(&field, |_, _, cx| cx.notify()).detach();
        Self {
            field,
            is_open: false,
            words: Vec::new(),
            sort,
            dates: None,
            order: None,
            gathering: None,
            _typing: typing,
        }
    }

    /// Which songs show, unless all of them do, as they are.
    pub fn order(&self) -> Option<&Arc<[usize]>> {
        self.order.as_ref()
    }

    pub fn is_searching(&self) -> bool {
        !self.words.is_empty()
    }

    pub fn is_gathering(&self) -> bool {
        self.gathering.is_some()
    }

    pub fn is_sorted(&self) -> bool {
        self.sort != Sort::default()
    }

    fn is_active(&self) -> bool {
        self.is_searching() || self.is_sorted()
    }
}

impl CollectionPage {
    /// Whether its songs can be searched and sorted. Albums and artists are short.
    fn has_finder(&self) -> bool {
        matches!(self.collection.kind, Kind::Playlist | Kind::LikedSongs)
    }

    fn sort_by(&mut self, by: By, cx: &mut Context<Self>) {
        let sort = self.finder.sort.choose(by);
        self.finder.sort = sort;
        let uri = self.collection.uri.clone();
        self.library
            .update(cx, |library, _| library.sorts.insert(uri, sort));
        self.arrange_anew(cx);
    }

    /// Shows the songs in another order, from the top.
    fn arrange_anew(&mut self, cx: &mut Context<Self>) {
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange(cx);
    }

    /// Puts the songs in order as far as they are known, and learns about the others.
    pub(super) fn arrange(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Songs::Ready(songs) = &self.songs else {
            return;
        };
        if !self.has_finder() || !self.finder.is_active() {
            self.finder.order = None;
            self.finder.gathering = None;
            return;
        }
        let Sort { by, .. } = self.finder.sort;
        let needs_dates = by == By::Added && self.finder.dates.is_none();
        let has_titles = (0..songs.len()).all(|ix| self.details.contains_key(&ix));
        // Songs that find their place later would move the others around. In these orders they
        // only come in at the end of what a search found, or are there from the start.
        let is_steady = match by {
            By::Own => !self.finder.is_searching() || !self.finder.sort.reversed,
            By::Added => !needs_dates && !self.finder.is_searching(),
            _ => false,
        };
        if is_steady || (has_titles && !needs_dates) {
            self.finder.order = Some(self.arranged(songs, &self.finder.words).into());
        }
        if has_titles && !needs_dates {
            self.finder.gathering = None;
        } else if self.finder.gathering.is_none() {
            self.gather(needs_dates, cx);
        }
    }

    fn arranged(&self, songs: &[String], words: &[String]) -> Vec<usize> {
        let nothing = HashMap::new();
        let dates = self.finder.dates.as_ref().unwrap_or(&nothing);
        arranged(songs, &self.details, dates, self.finder.sort, words)
    }

    /// Learns when the songs were added, or the next few titles, and goes on from there.
    fn gather(&mut self, dates: bool, cx: &mut Context<Self>) {
        let Songs::Ready(songs) = &self.songs else {
            return;
        };
        let songs = songs.clone();
        if dates {
            let dates = self
                .library
                .update(cx, |library, cx| library.dates_in(&self.collection, cx));
            self.finder.gathering = Some(cx.spawn(async move |this, cx| {
                let dates = dates.await;
                if let Err(error) = &dates {
                    log::error!("Could not load when songs were added: {error}");
                    cx.background_executor().timer(RETRY_AFTER).await;
                }
                let _ = this.update(cx, |this, cx| {
                    this.finder.dates = dates.ok();
                    this.go_on(cx);
                });
            }));
            return;
        }
        let missing = (0..songs.len()).filter(|ix| !self.details.contains_key(ix));
        let missing: Vec<usize> = missing.take(STEP).collect();
        let uris = missing.iter().map(|&ix| songs[ix].clone()).collect();
        let details = self
            .library
            .update(cx, |library, cx| library.songs(uris, cx));
        self.finder.gathering = Some(cx.spawn(async move |this, cx| {
            let details = details.await;
            if let Err(error) = &details {
                log::error!("Could not load the titles of songs: {error}");
                cx.background_executor().timer(RETRY_AFTER).await;
            }
            let _ = this.update(cx, |this, cx| {
                // They may have moved in the meantime.
                let is_same = matches!(&this.songs, Songs::Ready(now) if Arc::ptr_eq(now, &songs));
                if let (Ok(details), true) = (details, is_same) {
                    this.details.extend(missing.into_iter().zip(details));
                }
                this.go_on(cx);
            });
        }));
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        self.finder.gathering = None;
        self.arrange(cx);
    }

    /// All songs in the order they are sorted in, if they are, and where this one is. Those that a
    /// search hides are there too, so the music goes on after the song that was found.
    pub(super) fn sorted_songs(&self, ix: usize) -> Option<(Arc<[String]>, usize)> {
        let Songs::Ready(songs) = &self.songs else {
            return None;
        };
        if !self.finder.is_sorted() || self.finder.order.is_none() {
            return None;
        }
        let order = self.arranged(songs, &[]);
        let place = order.iter().position(|&other| other == ix)?;
        let songs = order.into_iter().map(|ix| songs[ix].clone());
        Some((songs.collect(), place))
    }

    fn open_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finder.is_open = true;
        let field = self.finder.field.read(cx).focus_handle(cx);
        field.focus(window, cx);
        cx.notify();
    }

    /// Shows all songs again.
    fn close_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finder.is_open = false;
        self.finder
            .field
            .update(cx, |field, cx| field.set_value("", window, cx));
        if self.finder.is_searching() {
            self.finder.words.clear();
            self.arrange_anew(cx);
        }
        // Space is for the music again.
        window.blur(cx);
        cx.notify();
    }

    /// The button for searching, which the field slides out of.
    fn render_field(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let motion = &cx.theme().motion;
        let slide = Transition::new(motion.duration_normal).easing(motion.easing_move.clone());
        let open = if self.finder.is_open { 1. } else { 0. };
        let open = transition("finder-open", open, slide, window, cx);
        // The field has to be there from the first moment to get the cursor.
        if open == 0. && !self.finder.is_open {
            return icon_button("find", Glyph::Search, t!("Search"), cx)
                .on_click(cx.listener(|this, _, window, cx| this.open_field(window, cx)))
                .into_any_element();
        }
        let theme = cx.theme();
        let finder = &self.finder;
        let icon = Icon::new(Glyph::Search)
            .size(px(16.))
            .text_color(theme.muted_foreground);
        let field = Input::new(&finder.field)
            .aria_label(t!("Search in this playlist"))
            // The icon stays where the button had it.
            .px(px(8.))
            .bg(theme.secondary)
            .bordered(false)
            .focus_bordered(false)
            .prefix(icon)
            .when(finder.is_gathering() && finder.is_searching(), |this| {
                this.suffix(loading_ring("finding", theme.muted_foreground, cx).small())
            })
            .cleanable(true);
        div()
            .w(BUTTON_WIDTH + (FIELD_WIDTH - BUTTON_WIDTH) * open)
            .min_w_0()
            .overflow_hidden()
            .rounded(theme.radius)
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                this.close_field(window, cx);
                cx.stop_propagation();
            }))
            .child(field)
            .into_any_element()
    }

    /// The buttons at the end of the header.
    pub(super) fn render_finder(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_finder() {
            return None;
        }
        let field = self.render_field(window, cx);
        let theme = cx.theme();
        let finder = &self.finder;
        let (kind, sort) = (self.collection.kind, finder.sort);
        let label: SharedString = match (Language::current(), sort.by.label(kind)) {
            (Language::English, label) => format!("Sorted by {}", label.to_lowercase()).into(),
            (_, label) => t!("Sorted by {order}", order = label).into(),
        };
        let page = cx.weak_entity();
        let button = icon_toggle("sort", Glyph::ArrowUpDown, label, finder.is_sorted(), cx)
            .when(finder.is_gathering() && !finder.is_searching(), |this| {
                this.icon(loading_ring("sorting", theme.muted_foreground, cx))
            })
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, _| {
                let menu = menu.check_side(Side::Right);
                By::all(kind).iter().fold(menu, |menu, &by| {
                    let page = page.clone();
                    let is_chosen = by == sort.by;
                    let label = by.label(kind);
                    menu.item(
                        PopupMenuItem::new(if is_chosen && sort.reversed {
                            t!("{order}, reversed", order = label)
                        } else {
                            label.to_owned()
                        })
                        .checked(is_chosen)
                        .on_click(move |_, _, cx| {
                            let _ = page.update(cx, |page, cx| page.sort_by(by, cx));
                        }),
                    )
                })
            });
        Some(
            gpui_kit::component::h_flex()
                .flex_1()
                .min_w_0()
                .justify_end()
                .gap_2()
                .child(field)
                .child(button)
                .into_any_element(),
        )
    }
}

/// The positions of the songs that have all these words in them, in order. Songs that Spotify no
/// longer has come last.
fn arranged(
    songs: &[String],
    details: &HashMap<usize, Option<Song>>,
    dates: &HashMap<String, i64>,
    sort: Sort,
    words: &[String],
) -> Vec<usize> {
    let song = |ix: usize| details.get(&ix).and_then(Option::as_ref);
    let mut order: Vec<usize> = (0..songs.len())
        .filter(|&ix| words.is_empty() || song(ix).is_some_and(|song| has_words(song, words)))
        .collect();
    let turned = |order: Ordering| {
        if sort.reversed {
            order.reverse()
        } else {
            order
        }
    };
    let mut by_name = |name: fn(&Song) -> String| {
        let names: HashMap<usize, String> = (order.iter())
            .filter_map(|&ix| Some((ix, plain(&name(song(ix)?)))))
            .collect();
        order.sort_by(|a, b| match (names.get(a), names.get(b)) {
            (Some(a), Some(b)) => turned(a.cmp(b)),
            (a, b) => b.is_some().cmp(&a.is_some()),
        });
    };
    match sort.by {
        By::Own if sort.reversed => order.reverse(),
        By::Own => {}
        By::Title => by_name(|song| song.title.to_string()),
        By::Artist => by_name(Song::artist_names),
        By::Album => by_name(|song| song.album.name.to_string()),
        By::Added => {
            // Those that are only here came last.
            let added = |ix: usize| (dates.get(&songs[ix]).copied().unwrap_or(i64::MAX), ix);
            order.sort_by(|&a, &b| turned(added(b).cmp(&added(a))));
        }
        By::Length => order.sort_by(|&a, &b| match (song(a), song(b)) {
            (Some(a), Some(b)) => turned(a.duration.total_cmp(&b.duration)),
            (a, b) => b.is_some().cmp(&a.is_some()),
        }),
    }
    order
}

fn has_words(song: &Song, words: &[String]) -> bool {
    let text = plain(&format!(
        "{} {} {}",
        song.title,
        song.artist_names(),
        song.album.name
    ));
    words.iter().all(|word| text.contains(word))
}

fn words(text: &str) -> Vec<String> {
    plain(text).split_whitespace().map(str::to_owned).collect()
}

/// In small letters without accents, as most people type.
fn plain(text: &str) -> String {
    let letters = text.nfd().filter(|letter| !is_combining_mark(*letter));
    letters.flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spotify::Credit;

    fn credit(name: &str) -> Credit {
        Credit {
            name: name.into(),
            uri: None,
        }
    }

    /// Three songs, and one that is gone.
    fn find(by: By, reversed: bool, text: &str) -> Vec<usize> {
        let song = |title: &str, artist, duration| {
            Some(Song {
                title: title.into(),
                artists: vec![credit(artist)],
                album: credit("Album"),
                duration,
                thumbnail: None,
                cover: None,
            })
        };
        let details = HashMap::from([
            (0, song("Halo", "Beyoncé", 3.)),
            (1, None),
            (2, song("Élan", "Nightwish", 1.)),
            (3, song("attention", "Zed", 2.)),
        ]);
        let songs = ["a", "b", "c", "d"].map(str::to_owned);
        let dates = HashMap::from([("a".into(), 5), ("b".into(), 1), ("c".into(), 9)]);
        let sort = Sort { by, reversed };
        arranged(&songs, &details, &dates, sort, &words(text))
    }

    #[test]
    fn finds_words_without_minding_accents_or_their_order() {
        assert_eq!(find(By::Own, false, "beyonce HALO"), [0]);
        assert_eq!(find(By::Own, false, "album"), [0, 2, 3]);
        assert!(find(By::Own, false, "halo zed").is_empty());
    }

    #[test]
    fn sorts_by_name_with_missing_songs_last() {
        assert_eq!(find(By::Title, false, ""), [3, 2, 0, 1]);
        assert_eq!(find(By::Title, true, ""), [0, 2, 3, 1]);
        assert_eq!(find(By::Artist, false, ""), [0, 2, 3, 1]);
        assert_eq!(find(By::Length, true, ""), [0, 3, 2, 1]);
    }

    #[test]
    fn the_latest_come_first_and_those_only_here_before_them() {
        assert_eq!(find(By::Added, false, ""), [3, 2, 0, 1]);
        assert_eq!(find(By::Added, true, ""), [1, 0, 2, 3]);
        assert_eq!(find(By::Own, true, ""), [3, 2, 1, 0]);
    }

    #[test]
    fn choosing_the_same_again_turns_it_around() {
        let sort = Sort::default().choose(By::Title);
        assert!(!sort.reversed);
        assert!(sort.choose(By::Title).reversed);
        assert_eq!(sort.choose(By::Title).choose(By::Title), sort);
        assert!(!sort.choose(By::Title).choose(By::Artist).reversed);
    }
}
