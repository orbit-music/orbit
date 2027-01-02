//! Short messages about what just happened, which can offer to take it back.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{App, Context, EventEmitter, SharedString};

use super::Library;
use crate::spotify::Error;

/// Something the person should hear about, wherever they are in the app.
pub struct Notice {
    pub text: SharedString,
    pub undo: Option<Undo>,
    /// How to do something, which takes longer to read.
    pub is_tip: bool,
}

impl EventEmitter<Notice> for Library {}

/// Takes back what a message is about, which works once.
#[derive(Clone)]
pub struct Undo(Rc<RefCell<Option<TakeBack>>>);

type TakeBack = Box<dyn FnOnce(&mut App)>;

impl Undo {
    fn new(take_back: impl FnOnce(&mut App) + 'static) -> Self {
        Self(Rc::new(RefCell::new(Some(Box::new(take_back)))))
    }

    pub fn run(&self, cx: &mut App) {
        let take_back = self.0.borrow_mut().take();
        if let Some(take_back) = take_back {
            take_back(cx);
        }
    }
}

pub fn say(text: impl Into<SharedString>, cx: &mut Context<Library>) {
    cx.emit(Notice {
        text: text.into(),
        undo: None,
        is_tip: false,
    });
}

pub fn say_tip(text: impl Into<SharedString>, cx: &mut Context<Library>) {
    cx.emit(Notice {
        text: text.into(),
        undo: None,
        is_tip: true,
    });
}

/// Says something with a button next to it that takes it back.
pub fn say_with_undo(
    text: impl Into<SharedString>,
    cx: &mut Context<Library>,
    take_back: impl FnOnce(&mut App) + 'static,
) {
    cx.emit(Notice {
        text: text.into(),
        undo: Some(Undo::new(take_back)),
        is_tip: false,
    });
}

pub fn refuse(text: &'static str, error: &Error, cx: &mut Context<Library>) {
    log::error!("{text}: {error}");
    say(t!("{problem}. Try again.", problem = text), cx);
}
