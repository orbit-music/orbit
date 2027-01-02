//! The fonts the person can choose from.

use gpui_kit::{App, AppContext, Global, SharedString, font, px};

/// Stands for the font the system itself uses.
pub const SYSTEM: &str = text!("System default");

/// What GPUI calls that font.
const SYSTEM_FAMILY: &str = ".SystemUIFont";

/// Fonts of little pictures that have them in the place of letters.
const PICTURES: [&str; 2] = ["dings", "Ornaments"];

struct Fonts(Vec<SharedString>);

impl Global for Fonts {}

/// Finds the fonts on this computer in the background, as looking into each takes a moment.
pub fn init(cx: &mut App) {
    let text_system = cx.text_system().clone();
    let found = cx.background_spawn(async move {
        let has_letters = |name: &String| {
            // Hidden ones belong to the system.
            if name.starts_with(['.', '@']) || PICTURES.iter().any(|part| name.contains(part)) {
                return false;
            }
            let id = text_system.resolve_font(&font(name.clone()));
            // Fonts that cannot be used get replaced by another.
            let is_itself =
                (text_system.get_font_for_id(id)).is_some_and(|font| font.family == *name);
            is_itself
                && ['a', 'Z', '0']
                    .iter()
                    .all(|&letter| text_system.advance(id, px(16.), letter).is_ok())
        };
        let mut names = text_system.all_font_names();
        names.retain(has_letters);
        names.sort_by_key(|name| name.to_lowercase());
        names
    });
    cx.spawn(async move |cx| {
        let names = found.await;
        cx.update(|cx| cx.set_global(Fonts(names.into_iter().map(Into::into).collect())));
    })
    .detach();
}

/// The fonts on this computer that have letters, by name. None until they are found.
pub fn all(cx: &App) -> &[SharedString] {
    cx.try_global::<Fonts>().map_or(&[], |fonts| &fonts.0)
}

/// Calls back once the fonts are found.
pub fn observe(cx: &mut App, on_found: impl FnMut(&mut App) + 'static) {
    cx.observe_global::<Fonts>(on_found).detach();
}

/// Whether text can be written in the font with this name.
pub fn is_installed(name: &str, cx: &App) -> bool {
    name == SYSTEM
        || cx
            .text_system()
            .all_font_names()
            .iter()
            .any(|font| font == name)
}

/// What to call the font for GPUI. The system's takes the place of one that is not there.
pub(super) fn family(name: &str, cx: &App) -> SharedString {
    if name != SYSTEM && is_installed(name, cx) {
        name.to_owned().into()
    } else {
        SYSTEM_FAMILY.into()
    }
}
