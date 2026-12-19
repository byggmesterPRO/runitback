//! Embedded assets: our main-menu icons (`menu/…`), then gpui-kit's.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

const MENU: &[(&str, &[u8])] = &[
    ("menu/bars.svg", include_bytes!("../assets/menu/bars.svg")),
    ("menu/camera-off.svg", include_bytes!("../assets/menu/camera-off.svg")),
    ("menu/close.svg", include_bytes!("../assets/menu/close.svg")),
    ("menu/gallery.svg", include_bytes!("../assets/menu/gallery.svg")),
    ("menu/gear.svg", include_bytes!("../assets/menu/gear.svg")),
    ("menu/mic.svg", include_bytes!("../assets/menu/mic.svg")),
    ("menu/mic-off.svg", include_bytes!("../assets/menu/mic-off.svg")),
    ("menu/replay.svg", include_bytes!("../assets/menu/replay.svg")),
    ("menu/record.svg", include_bytes!("../assets/menu/record.svg")),
    ("menu/stream.svg", include_bytes!("../assets/menu/stream.svg")),
    ("menu/screenshot.svg", include_bytes!("../assets/menu/screenshot.svg")),
    ("menu/window.svg", include_bytes!("../assets/menu/window.svg")),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = MENU.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}
