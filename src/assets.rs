//! The files GPUI loads by path, read into the program when it is compiled:
//! the interface's icons (`assets/icons/`) and the symbols a page can use
//! as its icon (`assets/page-icons/`, see `page_icons`).

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

use crate::page_icons::PAGE_SYMBOLS;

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

/// Every file shipped inside the app, with its path.
fn all_assets() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    ICONS.iter().copied().chain(
        PAGE_SYMBOLS
            .iter()
            .map(|symbol| (symbol.path, symbol.bytes)),
    )
}

/// The files shipped inside the app.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(all_assets()
            .find(|(asset_path, _)| *asset_path == path)
            .map(|(_, bytes)| Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(all_assets()
            .filter(|(asset_path, _)| asset_path.starts_with(path))
            .map(|(asset_path, _)| SharedString::from(asset_path))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_an_svg_found_by_its_path() {
        for (icon_path, bytes) in all_assets() {
            let loaded = Assets.load(icon_path).unwrap().unwrap();
            assert_eq!(loaded.as_ref(), bytes);
            assert!(loaded.starts_with(b"<svg"), "{icon_path}");
        }
        assert!(Assets.load("icons/missing.svg").unwrap().is_none());
    }
}
