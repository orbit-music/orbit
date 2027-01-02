//! What can be done with a song or a whole playlist, album or artist.

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    App, Context, ElementId, Entity, SharedString, Window,
    base::Button as Pressable,
    black,
    component::{
        Icon,
        menu::{ContextMenu, ContextMenuExt, PopupMenu, PopupMenuItem},
    },
    prelude::*,
    px, rgb, white,
};

use super::{
    Library, Open,
    like_button::follow_label,
    notice::{say, say_with_undo},
    playlist_dialog::{self, Subject},
    playlist_picker,
    swipe::{Swipe, Swipeable, swipeable},
};
use crate::{
    local,
    player::Playback,
    settings::{self, SwipeAction},
    spotify::{Collection, Credit, Kind, Song, Source},
    theme,
    ui::{Glyph, Warning},
};

/// More would take librespot too long, which adds one at a time.
const MOST_QUEUED: usize = 500;
/// The same as Spotify's, in every theme.
const QUEUE_GREEN: u32 = 0x1ed760;
const PLAYLIST_BLUE: u32 = 0x427df0;

/// Songs to add somewhere.
#[derive(Clone)]
pub enum Batch {
    Songs(Vec<String>),
    /// Everything in there.
    Collection(Collection),
}

impl Batch {
    /// Hands over the songs, as soon as they are known.
    pub fn gather(
        self,
        library: &Entity<Library>,
        cx: &mut App,
        then: impl FnOnce(Vec<String>, &mut App) + 'static,
    ) {
        let collection = match self {
            Batch::Songs(songs) => return then(songs, cx),
            Batch::Collection(collection) => collection,
        };
        let songs = library.update(cx, |library, cx| library.songs_in(&collection, cx));
        let library = library.downgrade();
        cx.spawn(async move |cx| match songs.await {
            Ok(songs) => cx.update(|cx| then(songs.to_vec(), cx)),
            Err(error) => {
                log::error!("Could not load the songs of a collection: {error}");
                let _ = library.update(cx, |_, cx| {
                    say(t!("Couldn't load the songs. Try again."), cx)
                });
            }
        })
        .detach();
    }
}

/// Where a song is, if it can be removed from there.
#[derive(Clone)]
pub enum Place {
    /// The songs of a playlist, and which of them it is.
    Playlist(Collection, Arc<[String]>, usize),
    Queue(usize),
}

/// The menu of a song.
#[derive(Clone)]
pub struct SongMenu {
    pub library: Entity<Library>,
    pub playback: Entity<Playback>,
    pub uri: String,
    /// Missing if it is not known.
    pub song: Option<Song>,
    pub place: Option<Place>,
}

impl SongMenu {
    /// Opens it when the element is right-clicked.
    pub fn on<E: InteractiveElement + ParentElement + Styled>(self, element: E) -> ContextMenu<E> {
        element.context_menu(move |view, window, cx| self.fill(view, window, cx))
    }

    /// The same for a row of a list, which can also be swiped. The settings say what that does.
    pub fn on_row(self, id: impl Into<ElementId>, row: Pressable, cx: &App) -> Swipeable {
        let settings = settings::get(cx);
        let right = self.swipe(settings.swipe_right, cx);
        let left = self.swipe(settings.swipe_left, cx);
        swipeable(id, self.on(row), right, left)
    }

    fn swipe(&self, action: SwipeAction, cx: &App) -> Option<Swipe> {
        let (library, playback) = (self.library.clone(), self.playback.clone());
        let uri = self.uri.clone();
        Some(match action {
            SwipeAction::Queue | SwipeAction::PlayNext => {
                let right_after = action == SwipeAction::PlayNext;
                Swipe {
                    glyph: if right_after {
                        Glyph::ListStart
                    } else {
                        Glyph::ListEnd
                    },
                    color: rgb(QUEUE_GREEN).into(),
                    on_color: black(),
                    act: Rc::new(move |_, cx| {
                        if playback.read(cx).can_play() {
                            enqueue(vec![uri.clone()], right_after, &library, &playback, cx);
                        }
                    }),
                }
            }
            SwipeAction::Like => {
                let liked = library.read(cx).is_liked(&uri)?;
                Swipe {
                    glyph: if liked {
                        Glyph::Heart
                    } else {
                        Glyph::HeartFilled
                    },
                    color: theme::liked(),
                    on_color: white(),
                    act: Rc::new(move |_, cx| like(&uri, !liked, &library, cx)),
                }
            }
            SwipeAction::AddToPlaylist => Swipe {
                glyph: Glyph::ListPlus,
                color: rgb(PLAYLIST_BLUE).into(),
                on_color: white(),
                act: Rc::new(move |window, cx| {
                    let batch = Batch::Songs(vec![uri.clone()]);
                    playlist_picker::open(batch, library.clone(), window, cx);
                }),
            },
            SwipeAction::Nothing => return None,
        })
    }

    pub fn fill(
        &self,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let batch = Batch::Songs(vec![self.uri.clone()]);
        let menu = queue_items(menu, &batch, &self.library, &self.playback, cx).separator();
        let menu = playlist_submenu(menu, batch, &self.library, window, cx);
        let menu = self.like_item(menu, cx);
        let menu = self.remove_item(menu);
        match &self.song {
            Some(song) => self.links(menu, song, window, cx),
            None => menu,
        }
    }

    fn like_item(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        let Some(liked) = self.library.read(cx).is_liked(&self.uri) else {
            return menu;
        };
        let (label, glyph) = if liked {
            (t!("Remove from liked songs"), Glyph::HeartFilled)
        } else {
            (t!("Add to liked songs"), Glyph::Heart)
        };
        let (library, uri) = (self.library.clone(), self.uri.clone());
        menu.item(item(label, glyph).on_click(move |_, _, cx| {
            like(&uri, !liked, &library, cx);
        }))
    }

    fn remove_item(&self, menu: PopupMenu) -> PopupMenu {
        match self.place.clone() {
            Some(Place::Playlist(playlist, songs, ix)) if playlist.rights.songs => {
                let library = self.library.clone();
                let remove = item(t!("Remove from this playlist"), Glyph::Trash);
                menu.item(remove.on_click(move |_, _, cx| {
                    library.update(cx, |library, cx| {
                        library.remove_from_playlist(&playlist, &songs, ix, cx);
                    });
                }))
            }
            Some(Place::Queue(ix)) => {
                let (library, playback) = (self.library.clone(), self.playback.clone());
                let remove = item(t!("Remove from the queue"), Glyph::Close);
                menu.item(remove.on_click(move |_, _, cx| {
                    unqueue(ix, &library, &playback, cx);
                }))
            }
            _ => menu,
        }
    }

    fn links(
        &self,
        menu: PopupMenu,
        song: &Song,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let pages = |credits: &[Credit]| credits.iter().filter_map(Credit::collection).collect();
        let artists: Vec<Collection> = pages(&song.artists);
        let album: Vec<Collection> = pages(std::slice::from_ref(&song.album));
        if artists.is_empty() && album.is_empty() {
            return menu;
        }
        let library = self.library.clone();
        let menu = menu.separator();
        let menu = match &*artists {
            [] => menu,
            [artist] => menu.item(opens(
                item(t!("Go to artist"), Glyph::User),
                artist,
                &library,
            )),
            _ => menu.submenu_with_icon(
                Some(icon(Glyph::User)),
                t!("Go to artist"),
                window,
                cx,
                move |menu, _, _| {
                    artists.iter().fold(narrow(menu), |menu, artist| {
                        menu.item(opens(
                            PopupMenuItem::new(SharedString::from(&artist.name)),
                            artist,
                            &library,
                        ))
                    })
                },
            ),
        };
        album.iter().fold(menu, |menu, album| {
            menu.item(opens(
                item(t!("Go to album"), Glyph::Disc),
                album,
                &self.library,
            ))
        })
    }
}

/// The menu of a playlist, album or artist.
#[derive(Clone)]
pub struct CollectionMenu {
    pub library: Entity<Library>,
    pub playback: Entity<Playback>,
    pub collection: Collection,
}

impl CollectionMenu {
    /// Opens it when the element is right-clicked.
    pub fn on<E: InteractiveElement + ParentElement + Styled>(self, element: E) -> ContextMenu<E> {
        element.context_menu(move |view, window, cx| self.fill(view, window, cx))
    }

    pub fn fill(
        &self,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let source = Source::Collection(self.collection.uri.clone());
        let (library, collection) = (self.library.clone(), self.collection.clone());
        let batch = Batch::Collection(self.collection.clone());
        let playback = self.playback.clone();
        let play = item(t!("Play"), Glyph::Play)
            .disabled(!playback.read(cx).can_play())
            .on_click(move |_, _, cx| {
                let playback = playback.clone();
                if library.read(cx).has_other_songs(&collection, cx) {
                    let batch = Batch::Collection(collection.clone());
                    batch.gather(&library, cx, move |songs, cx| {
                        playback.update(cx, |playback, cx| {
                            playback.play_all(songs.into());
                            cx.notify();
                        });
                    });
                    return;
                }
                playback.update(cx, |playback, cx| {
                    playback.play(source.clone());
                    cx.notify();
                });
            });
        let menu = menu.item(play);
        let menu = queue_items(menu, &batch, &self.library, &self.playback, cx);
        let menu = match self.collection.kind {
            Kind::Artist => menu,
            _ => playlist_submenu(menu.separator(), batch, &self.library, window, cx),
        };
        match self.collection.kind {
            Kind::Playlist if self.collection.rights.details => self.edit_items(menu),
            Kind::Playlist => self.save_item(menu, cx),
            Kind::Artist => self.follow_item(menu, cx),
            _ => menu,
        }
    }

    /// For the person's own playlists.
    fn edit_items(&self, menu: PopupMenu) -> PopupMenu {
        let (library, playlist) = (self.library.clone(), self.collection.clone());
        let edit = item(t!("Edit…"), Glyph::Pencil).on_click(move |_, window, cx| {
            let subject = Subject::Known(playlist.clone());
            playlist_dialog::open(subject, library.clone(), window, cx);
        });
        let (library, playlist) = (self.library.clone(), self.collection.clone());
        let delete = item(t!("Delete…"), Glyph::Trash)
            .danger()
            .on_click(move |_, window, cx| {
                let (library, playlist) = (library.clone(), playlist.clone());
                let detail = if local::get(cx).is_made(&playlist.uri) {
                    t!("It is only on this computer, so it is gone for good.")
                } else if local::keeps_library(cx) {
                    t!("It disappears from Orbit, but stays on Spotify.")
                } else {
                    t!("It disappears from your library on all your devices.")
                };
                Warning {
                    title: t!("Delete “{name}”?", name = playlist.name).into(),
                    detail: detail.into(),
                    action: t!("Delete"),
                    harmful: true,
                }
                .open(window, cx, move |_, cx| {
                    library.update(cx, |library, cx| library.remove_playlist(&playlist, cx));
                });
            });
        menu.separator().item(edit).item(delete)
    }

    fn follow_item(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        let (library, artist) = (self.library.clone(), self.collection.clone());
        let Some(followed) = library.read(cx).is_following(&artist.uri) else {
            return menu;
        };
        let glyph = if followed {
            Glyph::HeartFilled
        } else {
            Glyph::Heart
        };
        menu.separator().item(
            item(follow_label(followed), glyph).on_click(move |_, _, cx| {
                library.update(cx, |library, cx| {
                    library.set_following(&artist, !followed, cx);
                });
            }),
        )
    }

    fn save_item(&self, menu: PopupMenu, cx: &App) -> PopupMenu {
        let (library, playlist) = (self.library.clone(), self.collection.clone());
        let saved = library.read(cx).has_playlist(&playlist);
        let (label, glyph) = if saved {
            (t!("Remove from your library"), Glyph::Close)
        } else {
            (t!("Save to your library"), Glyph::Plus)
        };
        menu.separator()
            .item(item(label, glyph).on_click(move |_, _, cx| {
                library.update(cx, |library, cx| {
                    if saved {
                        library.remove_playlist(&playlist, cx);
                    } else {
                        library.save_playlist(&playlist, cx);
                    }
                });
            }))
    }
}

fn icon(glyph: Glyph) -> Icon {
    Icon::new(glyph).size(px(16.))
}

fn item(label: &'static str, glyph: Glyph) -> PopupMenuItem {
    PopupMenuItem::new(label).icon(icon(glyph))
}

/// For names, which can be long.
fn narrow(menu: PopupMenu) -> PopupMenu {
    menu.max_w(px(260.))
}

fn opens(item: PopupMenuItem, collection: &Collection, library: &Entity<Library>) -> PopupMenuItem {
    let (library, collection) = (library.clone(), collection.clone());
    item.on_click(move |_, _, cx| {
        library.update(cx, |_, cx| cx.emit(Open(collection.clone())));
    })
}

fn queue_items(
    menu: PopupMenu,
    batch: &Batch,
    library: &Entity<Library>,
    playback: &Entity<Playback>,
    cx: &App,
) -> PopupMenu {
    let can_play = playback.read(cx).can_play();
    let add = |label, glyph, right_after| {
        let (batch, library) = (batch.clone(), library.clone());
        let playback = playback.clone();
        item(label, glyph)
            .disabled(!can_play)
            .on_click(move |_, _, cx| {
                let (said, playback) = (library.clone(), playback.clone());
                batch.clone().gather(&library, cx, move |songs, cx| {
                    enqueue(songs, right_after, &said, &playback, cx);
                });
            })
    };
    menu.item(add(t!("Play next"), Glyph::ListStart, true))
        .item(add(t!("Add to queue"), Glyph::ListEnd, false))
}

fn enqueue(
    mut songs: Vec<String>,
    right_after: bool,
    library: &Entity<Library>,
    playback: &Entity<Playback>,
    cx: &mut App,
) {
    songs.truncate(MOST_QUEUED);
    let count = songs.len();
    let added = songs.clone();
    let plays_now = playback.update(cx, |playback, cx| {
        let plays_now = playback.track().is_none();
        playback.enqueue(songs, right_after);
        cx.notify();
        plays_now
    });
    // A popup says what has to happen first.
    if playback.read(cx).has_wish() {
        return;
    }
    let text = match (count, right_after) {
        (0, _) => {
            return library.update(cx, |_, cx| say(t!("There are no songs in it"), cx));
        }
        // Getting it takes a moment, in which nothing else would say so.
        _ if plays_now => {
            let text = t!("Nothing was playing, so it plays now");
            return library.update(cx, |_, cx| say(text, cx));
        }
        (1, true) => t!("Plays next").to_owned(),
        (1, false) => t!("Added to the queue").to_owned(),
        (_, true) => t!("{count} songs play next", count),
        (_, false) => t!("Added {count} songs to the queue", count),
    };
    let playback = playback.clone();
    library.update(cx, |_, cx| {
        say_with_undo(text, cx, move |cx| {
            playback.update(cx, |playback, cx| {
                playback.take_back(&added, right_after);
                cx.notify();
            });
        });
    });
}

/// Takes a song out of the queue.
pub fn unqueue(ix: usize, library: &Entity<Library>, playback: &Entity<Playback>, cx: &mut App) {
    let song = playback.update(cx, |playback, cx| {
        cx.notify();
        playback.unqueue(ix)
    });
    let song = song.into_iter().collect();
    offer_to_requeue(
        t!("Removed from the queue"),
        song,
        ix,
        library,
        playback,
        cx,
    );
}

/// Takes every song out of the queue, but asks first.
pub fn ask_to_clear_queue(
    library: &Entity<Library>,
    playback: &Entity<Playback>,
    window: &mut Window,
    cx: &mut App,
) {
    let (library, playback) = (library.clone(), playback.clone());
    Warning {
        title: t!("Clear the queue?").into(),
        detail: t!("The songs you added are taken out. The current song keeps playing.").into(),
        action: t!("Clear"),
        harmful: true,
    }
    .open(window, cx, move |_, cx| {
        clear_queue(&library, &playback, cx)
    });
}

fn clear_queue(library: &Entity<Library>, playback: &Entity<Playback>, cx: &mut App) {
    let songs = playback.update(cx, |playback, cx| {
        cx.notify();
        playback.clear_queue()
    });
    offer_to_requeue(t!("Cleared the queue"), songs, 0, library, playback, cx);
}

fn offer_to_requeue(
    text: &'static str,
    songs: Vec<String>,
    ix: usize,
    library: &Entity<Library>,
    playback: &Entity<Playback>,
    cx: &mut App,
) {
    if songs.is_empty() {
        return;
    }
    let playback = playback.clone();
    library.update(cx, |_, cx| {
        say_with_undo(text, cx, move |cx| {
            playback.update(cx, |playback, cx| {
                playback.requeue(songs, ix);
                cx.notify();
            });
        });
    });
}

/// Likes a song or takes that back, where no heart shows that it worked.
fn like(uri: &str, liked: bool, library: &Entity<Library>, cx: &mut App) {
    library.update(cx, |library, cx| {
        library.set_liked(uri, liked, cx);
        // Taking it back always says so.
        if liked && library.is_liked(uri) == Some(true) {
            let (this, uri) = (cx.entity(), uri.to_owned());
            say_with_undo(t!("Added to your liked songs"), cx, move |cx| {
                this.update(cx, |library, cx| library.unlike_quietly(&uri, cx));
            });
        }
    });
}

fn playlist_submenu(
    menu: PopupMenu,
    batch: Batch,
    library: &Entity<Library>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let library = library.clone();
    menu.submenu_with_icon(
        Some(icon(Glyph::ListPlus)),
        t!("Add to playlist"),
        window,
        cx,
        move |menu, _, cx| playlist_items(menu, &batch, &library, cx),
    )
}

/// The playlists that songs can be added to, after a new one.
pub fn playlist_items(
    menu: PopupMenu,
    batch: &Batch,
    library: &Entity<Library>,
    cx: &App,
) -> PopupMenu {
    let itself = match batch {
        Batch::Songs(_) => None,
        Batch::Collection(collection) => Some(collection),
    };
    let playlists = library.read(cx).open_playlists();
    let playlists: Vec<_> = playlists
        .filter(|playlist| Some(*playlist) != itself)
        .cloned()
        .collect();
    let new = {
        let (batch, library) = (batch.clone(), library.clone());
        item(t!("New playlist…"), Glyph::Plus).on_click(move |_, window, cx| {
            playlist_dialog::open(Subject::New(batch.clone()), library.clone(), window, cx);
        })
    };
    let menu = narrow(menu).max_h(px(360.)).scrollable(true).item(new);
    if playlists.is_empty() {
        return menu;
    }
    playlists
        .into_iter()
        .fold(menu.separator(), |menu, playlist| {
            let (batch, library) = (batch.clone(), library.clone());
            menu.item(
                PopupMenuItem::new(SharedString::from(&playlist.name))
                    .icon(icon(Glyph::ListMusic))
                    .on_click(move |_, _, cx| {
                        add_to_playlist(&batch, &playlist, &library, cx);
                    }),
            )
        })
}

pub fn add_to_playlist(
    batch: &Batch,
    playlist: &Collection,
    library: &Entity<Library>,
    cx: &mut App,
) {
    let (target, playlist) = (library.clone(), playlist.clone());
    batch.clone().gather(library, cx, move |songs, cx| {
        target.update(cx, |library, cx| {
            library.add_to_playlist(&playlist, songs, cx);
        });
    });
}
