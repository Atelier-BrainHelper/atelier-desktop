//! The preferences of this device (ADR 0016): how the app looks here,
//! whichever workspace is open.
//!
//! Unlike the workspace's settings (ADR 0014), they are not part of the
//! user's data: they live in a small text file of the app's data folder,
//! unencrypted, one `name = value` per line. Losing this file only brings
//! the default look back, so a missing or damaged file is never an error.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::startup::app_data_folder;
use crate::theme::PaperColor;

const PREFERENCES_FILE_NAME: &str = "preferences.txt";
const PAPER_COLOR_NAME: &str = "paper_color";

/// What the user chose for this device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DevicePreferences {
    /// The color tinting the app's paper.
    pub paper_color: PaperColor,
}

impl DevicePreferences {
    /// Reads the file's text. Lines it doesn't understand are skipped, and
    /// what they should have set keeps its default.
    fn from_text(text: &str) -> Self {
        let mut preferences = Self::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            if name.trim() == PAPER_COLOR_NAME
                && let Some(paper_color) = PaperColor::from_storage_key(value.trim())
            {
                preferences.paper_color = paper_color;
            }
        }
        preferences
    }

    fn to_text(self) -> String {
        format!("{PAPER_COLOR_NAME} = {}\n", self.paper_color.storage_key())
    }
}

/// The file holding this device's preferences.
#[derive(Clone, Debug)]
pub struct PreferencesFile {
    path: PathBuf,
}

impl PreferencesFile {
    /// The file at `path`, which may not exist yet.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The file in the app's data folder.
    ///
    /// Fails when the OS gives no home folder.
    pub fn in_app_data_folder() -> Result<Self, String> {
        Ok(Self::at(app_data_folder()?.join(PREFERENCES_FILE_NAME)))
    }

    /// The saved preferences, or the defaults when the file can't be read.
    pub fn load(&self) -> DevicePreferences {
        fs::read_to_string(&self.path)
            .map(|text| DevicePreferences::from_text(&text))
            .unwrap_or_default()
    }

    /// Saves the preferences. The new content replaces the old one in a
    /// single step, so a crash can't leave a half-written file.
    pub fn save(&self, preferences: DevicePreferences) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let unfinished_path: &Path = &self.path.with_extension("txt.tmp");
        fs::write(unfinished_path, preferences.to_text())?;
        fs::rename(unfinished_path, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sage() -> DevicePreferences {
        DevicePreferences {
            paper_color: PaperColor::Sage,
        }
    }

    #[test]
    fn saved_preferences_come_back() {
        let folder = tempfile::tempdir().unwrap();
        let file = PreferencesFile::at(folder.path().join("nested/preferences.txt"));
        file.save(sage()).unwrap();
        assert_eq!(file.load(), sage());
    }

    #[test]
    fn every_paper_color_survives_a_save() {
        for paper_color in PaperColor::ALL {
            let preferences = DevicePreferences { paper_color };
            assert_eq!(
                DevicePreferences::from_text(&preferences.to_text()),
                preferences
            );
        }
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let folder = tempfile::tempdir().unwrap();
        let file = PreferencesFile::at(folder.path().join("preferences.txt"));
        assert_eq!(file.load(), DevicePreferences::default());
    }

    #[test]
    fn a_damaged_file_gives_the_defaults() {
        for damaged_text in ["", "nonsense", "paper_color = plaid", "= sage"] {
            assert_eq!(
                DevicePreferences::from_text(damaged_text),
                DevicePreferences::default()
            );
        }
    }

    #[test]
    fn unknown_lines_do_not_hide_a_known_one() {
        let text = "future_option = 3\npaper_color = sage\n";
        assert_eq!(DevicePreferences::from_text(text), sage());
    }

    #[test]
    fn saving_leaves_no_unfinished_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = PreferencesFile::at(folder.path().join("preferences.txt"));
        file.save(sage()).unwrap();
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}
