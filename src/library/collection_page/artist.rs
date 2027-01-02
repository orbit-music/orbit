//! What an artist's page shows: their popular songs, albums and singles, one below the other.

use gpui_kit::{
    AnyElement, Context, Div, ListAlignment, ListState, Pixels, Task, Window,
    component::{Disableable, h_flex, v_flex},
    div, list,
    prelude::*,
    px,
};

use super::{CollectionPage, Songs};
use crate::{
    library::{
        Open,
        card::{CARD_PADDING, card, card_height, card_skeleton, columns},
        library_page::{message, try_again},
        like_button::{follow_label, heart, with_effect},
        menus::CollectionMenu,
    },
    spotify::{Collection, Kind, Releases},
    ui::{Glyph, folding_title, icon_button, pulse, text_bone, track_width},
};

/// How many songs there are to see before asking for more.
const BEST_SONGS: usize = 5;

/// The part of the page that only artists have.
pub(super) struct Artist {
    releases: Shown,
    /// The sections that were unfolded.
    unfolded: Vec<Section>,
    rows: Vec<Row>,
    pub(super) list: ListState,
    /// The width for cards, once it has been laid out.
    width: Pixels,
    /// The width that the list last knew the height of cards for.
    listed_width: Pixels,
    loading: Task<()>,
}

enum Shown {
    Loading,
    Failed,
    Ready(Releases),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Songs,
    Albums,
    Singles,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::Songs => t!("Popular songs"),
            Section::Albums => t!("Albums"),
            Section::Singles => t!("Singles and EPs"),
        }
    }

    fn collections(self, releases: &Releases) -> &[Collection] {
        match self {
            Section::Songs => &[],
            Section::Albums => &releases.albums,
            Section::Singles => &releases.singles,
        }
    }
}

/// Only the rows in view are drawn, since some artists have hundreds of singles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// Whether it is unfolded, or nothing if all of it fits anyway.
    Title(Section, Option<bool>),
    Song(usize),
    /// As many covers as fit next to each other. Counted from the top of the section.
    Cards(Section, usize),
    Loading,
    Failed,
}

impl Artist {
    pub(super) fn new() -> Self {
        Self {
            releases: Shown::Loading,
            unfolded: Vec::new(),
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            width: px(0.),
            listed_width: px(0.),
            loading: Task::ready(()),
        }
    }

    fn arrange(&self, songs: usize) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut add = |section, count: usize, folded: usize, row: fn(Section, usize) -> Row| {
            if count == 0 {
                return;
            }
            let unfolded = self.unfolded.contains(&section);
            rows.push(Row::Title(section, (count > folded).then_some(unfolded)));
            let count = if unfolded { count } else { count.min(folded) };
            rows.extend((0..count).map(|ix| row(section, ix)));
        };
        add(Section::Songs, songs, BEST_SONGS, |_, ix| Row::Song(ix));
        if let Shown::Ready(releases) = &self.releases {
            for section in [Section::Albums, Section::Singles] {
                let cards = section.collections(releases).len();
                let lines = cards.div_ceil(columns(self.width));
                add(section, lines, 1, Row::Cards);
            }
        }
        match self.releases {
            Shown::Loading => rows.push(Row::Loading),
            Shown::Failed => rows.push(Row::Failed),
            Shown::Ready(_) => {}
        }
        rows
    }

    /// Shows other rows, and stays where it was scrolled to.
    fn show(&mut self, rows: Vec<Row>) {
        let same = self.rows.iter().zip(&rows).take_while(|(a, b)| a == b);
        let same = same.count();
        let changed = same < self.rows.len() || same < rows.len();
        if changed {
            self.list.splice(same..self.rows.len(), rows.len() - same);
            self.rows = rows;
        }
        if changed || self.listed_width != self.width {
            self.listed_width = self.width;
            // The list measures rows when they come into view, and until then would take them for
            // empty, so scrolling far would stop short. Most of them are cards.
            let height = card_height(self.width / columns(self.width) as f32);
            let _ = self.list.clone().with_uniform_item_height(height);
        }
    }
}

impl CollectionPage {
    pub(super) fn load_releases(&mut self, cx: &mut Context<Self>) {
        if self.collection.kind != Kind::Artist {
            return;
        }
        self.artist.releases = Shown::Loading;
        cx.notify();
        let uri = self.collection.uri.clone();
        let releases = self
            .library
            .update(cx, |library, cx| library.releases(uri, cx));
        self.artist.loading = cx.spawn(async move |this, cx| {
            let releases = releases.await;
            let _ = this.update(cx, |this, cx| {
                this.artist.releases = match releases {
                    Ok(releases) => Shown::Ready(releases),
                    Err(error) => {
                        log::error!("Could not load an artist's albums: {error}");
                        Shown::Failed
                    }
                };
                cx.notify();
            });
        });
    }

    fn fold(&mut self, section: Section, cx: &mut Context<Self>) {
        let unfolded = &mut self.artist.unfolded;
        match unfolded.iter().position(|one| *one == section) {
            Some(ix) => drop(unfolded.remove(ix)),
            None => unfolded.push(section),
        }
        cx.notify();
    }

    /// A heart like that of a song. It puts the artist in the library, or takes them out.
    pub(super) fn render_follow(&self, cx: &Context<Self>) -> Option<Div> {
        if self.collection.kind != Kind::Artist {
            return None;
        }
        let library = self.library.read(cx);
        let known = library.is_following(&self.collection.uri);
        let effect = library.like_effect(&self.collection.uri);
        let followed = known == Some(true);
        let button = icon_button("follow", Glyph::Heart, follow_label(followed), cx)
            .icon(heart(followed, effect))
            .disabled(known.is_none())
            .on_click(cx.listener(move |this, _, _, cx| {
                let artist = this.collection.clone();
                this.library.update(cx, |library, cx| {
                    library.set_following(&artist, !followed, cx);
                });
            }));
        Some(with_effect(button, effect))
    }

    pub(super) fn render_artist(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Songs::Ready(songs) = &self.songs else {
            return self.render_songs(cx);
        };
        let songs = songs.clone();
        self.load_details(&songs, 0..songs.len(), cx);
        let rows = self.artist.arrange(songs.len());
        if rows.is_empty() {
            return message(t!("Nothing by this artist yet"), cx).into_any_element();
        }
        self.artist.show(rows);
        let rows = list(
            self.artist.list.clone(),
            cx.processor(Self::render_artist_row),
        );
        // The covers line up with the header, and their hover reaches past it.
        div()
            .size_full()
            .px(px(32.) - CARD_PADDING)
            .child(
                track_width(div(), |this: &mut Self| &mut this.artist.width, cx)
                    .size_full()
                    .child(rows.size_full().pb_8()),
            )
            .into_any_element()
    }

    fn render_artist_row(
        &mut self,
        ix: usize,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(&row) = self.artist.rows.get(ix) else {
            return div().into_any_element();
        };
        let columns = columns(self.artist.width);
        let width = self.artist.width / columns as f32;
        let contents = match row {
            Row::Title(section, unfolded) => h_flex()
                .child(
                    folding_title(section.title(), unfolded, cx).when(unfolded.is_some(), |this| {
                        this.on_click(cx.listener(move |this, _, _, cx| this.fold(section, cx)))
                    }),
                )
                .into_any_element(),
            Row::Song(ix) => match &self.songs {
                Songs::Ready(songs) if ix < songs.len() => {
                    self.render_row(ix, &songs[ix], cx).into_any_element()
                }
                _ => div().into_any_element(),
            },
            Row::Cards(section, line) => {
                let collections = match &self.artist.releases {
                    Shown::Ready(releases) => section.collections(releases),
                    _ => &[],
                };
                let cards = collections.iter().skip(line * columns).take(columns);
                h_flex()
                    .children(cards.map(|collection| {
                        let opened = collection.clone();
                        let menu = CollectionMenu {
                            library: self.library.clone(),
                            playback: self.playback.clone(),
                            collection: collection.clone(),
                        };
                        menu.on(card(collection, width, cx).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let open = Open(opened.clone());
                                this.library.update(cx, |_, cx| cx.emit(open));
                            },
                        )))
                    }))
                    .into_any_element()
            }
            Row::Loading => {
                let cards = (0..columns).map(|_| card_skeleton(width, false, cx));
                let shapes = v_flex()
                    .child(div().px_2().py(px(8.)).child(text_bone(px(72.), cx)))
                    .child(h_flex().children(cards));
                pulse("releases-loading", shapes).into_any_element()
            }
            Row::Failed => message(t!("Couldn't load the albums"), cx)
                .h(px(120.))
                .child(try_again(
                    cx.listener(|this, _, _, cx| this.load_releases(cx)),
                ))
                .into_any_element(),
        };
        let starts_section = !matches!(row, Row::Song(_) | Row::Cards(..));
        div()
            .w_full()
            .when(ix > 0 && starts_section, |this| this.pt_6())
            .child(contents)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spotify::Credit;

    fn artist(albums: usize, singles: usize) -> Artist {
        let some = |count| {
            let credit = Credit {
                name: "Name".into(),
                uri: Some("spotify:album:1".into()),
            };
            vec![credit.collection().unwrap(); count]
        };
        let mut artist = Artist::new();
        artist.width = px(500.);
        artist.releases = Shown::Ready(Releases {
            albums: some(albums),
            singles: some(singles),
        });
        artist
    }

    #[test]
    fn a_section_unfolds_if_there_is_more_to_see() {
        // Three covers fit next to each other.
        let mut artist = artist(3, 7);
        let folded = [
            Row::Title(Section::Songs, None),
            Row::Song(0),
            Row::Title(Section::Albums, None),
            Row::Cards(Section::Albums, 0),
            Row::Title(Section::Singles, Some(false)),
            Row::Cards(Section::Singles, 0),
        ];
        assert_eq!(artist.arrange(1), folded);
        artist.unfolded.push(Section::Singles);
        assert_eq!(artist.arrange(1).len(), folded.len() + 2);
    }

    #[test]
    fn empty_sections_are_left_out() {
        assert!(artist(0, 0).arrange(0).is_empty());
        let rows = artist(0, 1).arrange(0);
        assert_eq!(rows[0], Row::Title(Section::Singles, None));
    }

    #[test]
    fn the_list_follows_the_rows() {
        let mut artist = artist(9, 9);
        for unfolded in [vec![], vec![Section::Albums], vec![]] {
            artist.unfolded = unfolded;
            artist.show(artist.arrange(10));
            assert_eq!(artist.list.item_count(), artist.rows.len());
        }
    }
}
