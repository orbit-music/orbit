//! Lets people save the log, to attach it to a report about a problem.

use std::{env, path::PathBuf};

use gpui_kit::{
    ClickEvent, Context, Pixels, Task, Window,
    component::{
        Icon,
        button::{Button, ButtonVariants},
    },
    prelude::*,
    px,
};

use super::group::row;
use crate::{logging, ui::Glyph};

/// Opens anywhere, and can be attached anywhere.
const FILE: &str = "Orbit log.txt";
/// The empty space around the lines of an icon. Without it, both sides of the button look alike.
const ICON_MARGIN: Pixels = px(1.5);

pub struct SaveLog {
    /// What came of saving it, if that was tried.
    saved: Option<bool>,
    saving: Task<()>,
}

impl SaveLog {
    pub fn new() -> Self {
        Self {
            saved: None,
            saving: Task::ready(()),
        }
    }

    /// Asks where to, and saves it there.
    fn save(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_new_path(&folder(), Some(FILE));
        self.saving = cx.spawn(async move |this, cx| {
            let saved = match chosen.await {
                Ok(Ok(Some(path))) => {
                    let saving = cx.background_spawn(async move { logging::save_to(&path) });
                    saving.await.map_err(|error| error.to_string())
                }
                Ok(Err(error)) => Err(error.to_string()),
                // The person changed their mind.
                Ok(Ok(None)) | Err(_) => return,
            };
            if let Err(error) = &saved {
                log::error!("Could not save the log: {error}");
            }
            let _ = this.update(cx, |this, cx| {
                this.saved = Some(saved.is_ok());
                cx.notify();
            });
        });
    }
}

impl Render for SaveLog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Only the icon and the line change, so that the button stays as it is.
        let (glyph, detail) = match self.saved {
            None => (
                Glyph::Download,
                t!("Recent errors and song IDs, to add to a report"),
            ),
            Some(true) => (Glyph::Check, t!("Saved. Now you can add it to a report")),
            Some(false) => (
                Glyph::Download,
                t!("Could not be saved there. Try another folder"),
            ),
        };
        let button = Button::new("save-log")
            .secondary()
            .icon(Icon::new(glyph).size(px(16.)).ml(-ICON_MARGIN))
            .label(t!("Save log"))
            .on_click(cx.listener(Self::save));
        row(t!("Log file"), detail, button, cx)
    }
}

/// Where the dialog starts: with the downloads, where people look for files to attach.
fn folder() -> PathBuf {
    let home = env::home_dir().unwrap_or_default();
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}
