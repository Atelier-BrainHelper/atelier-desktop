//! The tabs open when the app was last used (ADR 0056), kept on this device
//! to be found again at the next start.
//!
//! Like the preferences (see `preferences`), it is a small text file of the
//! app's data folder, outside the workspace: it only holds document ids, and
//! losing it only brings a single tab back, so a missing or damaged file is
//! never an error.

use std::{fs, io, path::PathBuf};

use atelier_core::DocumentId;

use crate::startup::app_data_folder;

const TABS_FILE_NAME: &str = "tabs.txt";
const ACTIVE_NAME: &str = "active";
const TAB_NAME: &str = "tab";
const NEW_TAB: &str = "new";

/// The tabs as they are saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedTabs {
    /// The position of the tab that was on screen.
    pub active: usize,
    /// From left to right, each tab's document; `None` for the "New tab"
    /// page.
    pub tabs: Vec<Option<DocumentId>>,
}

impl SavedTabs {
    /// Reads the file's text. Lines it doesn't understand are skipped.
    fn from_text(text: &str) -> Self {
        let mut saved = Self::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match name.trim() {
                ACTIVE_NAME => saved.active = value.parse().unwrap_or(0),
                TAB_NAME if value == NEW_TAB => saved.tabs.push(None),
                TAB_NAME => {
                    if let Ok(document) = value.parse() {
                        saved.tabs.push(Some(document));
                    }
                }
                _ => {}
            }
        }
        saved
    }

    fn to_text(&self) -> String {
        let mut text = format!("{ACTIVE_NAME} = {}\n", self.active);
        for tab in &self.tabs {
            let written =
                tab.map_or_else(|| NEW_TAB.to_string(), |document| document.0.to_string());
            text.push_str(&format!("{TAB_NAME} = {written}\n"));
        }
        text
    }
}

/// The file holding this device's tabs.
#[derive(Clone, Debug)]
pub struct TabsFile {
    path: PathBuf,
}

impl TabsFile {
    /// The file at `path`, which may not exist yet.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The file in the app's data folder.
    ///
    /// Fails when the OS gives no home folder.
    pub fn in_app_data_folder() -> Result<Self, String> {
        Ok(Self::at(app_data_folder()?.join(TABS_FILE_NAME)))
    }

    /// The saved tabs, none when the file can't be read.
    pub fn load(&self) -> SavedTabs {
        fs::read_to_string(&self.path)
            .map(|text| SavedTabs::from_text(&text))
            .unwrap_or_default()
    }

    /// Saves the tabs, replacing the file in a single step.
    pub fn save(&self, saved: &SavedTabs) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let unfinished_path = self.path.with_extension("txt.tmp");
        fs::write(&unfinished_path, saved.to_text())?;
        fs::rename(unfinished_path, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_tabs_come_back_and_a_damaged_file_gives_none() {
        let folder = tempfile::tempdir().unwrap();
        let file = TabsFile::at(folder.path().join("nested/tabs.txt"));
        assert_eq!(file.load(), SavedTabs::default());
        let saved = SavedTabs {
            active: 1,
            tabs: vec![Some(DocumentId::new()), None],
        };
        file.save(&saved).unwrap();
        assert_eq!(file.load(), saved);
        assert_eq!(
            SavedTabs::from_text("tab = ???\nactive = x\nnonsense"),
            SavedTabs::default()
        );
    }
}
