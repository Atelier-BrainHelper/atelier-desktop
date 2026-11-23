//! The files GPUI loads by path, read into the program when it is compiled:
//! for now, the interface's icons (see `assets/icons/`).

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

/// Every icon, with the path the interface asks for.
const ICONS: &[(&str, &[u8])] = &[
    ("icons/bell.svg", include_bytes!("../assets/icons/bell.svg")),
    (
        "icons/chevron-down.svg",
        include_bytes!("../assets/icons/chevron-down.svg"),
    ),
    (
        "icons/chevron-left.svg",
        include_bytes!("../assets/icons/chevron-left.svg"),
    ),
    (
        "icons/chevron-right.svg",
        include_bytes!("../assets/icons/chevron-right.svg"),
    ),
    (
        "icons/database.svg",
        include_bytes!("../assets/icons/database.svg"),
    ),
    (
        "icons/panel-left-close.svg",
        include_bytes!("../assets/icons/panel-left-close.svg"),
    ),
    (
        "icons/sliders-horizontal.svg",
        include_bytes!("../assets/icons/sliders-horizontal.svg"),
    ),
    (
        "icons/square-pen.svg",
        include_bytes!("../assets/icons/square-pen.svg"),
    ),
    (
        "icons/trash.svg",
        include_bytes!("../assets/icons/trash.svg"),
    ),
];

/// The files shipped inside the app.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(icon_path, _)| *icon_path == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(icon_path, _)| icon_path.starts_with(path))
            .map(|(icon_path, _)| SharedString::from(*icon_path))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_an_svg_found_by_its_path() {
        for (icon_path, bytes) in ICONS {
            let loaded = Assets.load(icon_path).unwrap().unwrap();
            assert_eq!(loaded.as_ref(), *bytes);
            assert!(loaded.starts_with(b"<svg"), "{icon_path}");
        }
        assert!(Assets.load("icons/missing.svg").unwrap().is_none());
    }
}
