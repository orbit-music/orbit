use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

use crate::ui::icon;

/// Serves the app's own icons, then the ones GPUI Kit's components draw.
/// Both are compiled into the executable.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match icon::load(path) {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(
            icon::paths()
                .filter(|name| name.starts_with(path))
                .map(Into::into),
        );
        Ok(paths)
    }
}
