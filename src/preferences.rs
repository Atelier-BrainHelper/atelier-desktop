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
use crate::updates::feed::Channel;
use crate::window_frame::WindowButtonsSide;

const PREFERENCES_FILE_NAME: &str = "preferences.txt";
const PAPER_COLOR_NAME: &str = "paper_color";
const WINDOW_BUTTONS_SIDE_NAME: &str = "window_buttons_side";
const AUTOMATIC_UPDATES_NAME: &str = "automatic_updates";
const UPDATE_CHANNEL_NAME: &str = "update_channel";

/// What the user chose for this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DevicePreferences {
    /// The color tinting the app's paper.
    pub paper_color: PaperColor,
    /// Where the window buttons go (only used on Linux).
    pub window_buttons_side: WindowButtonsSide,
    /// Whether the app checks for, downloads and installs updates by
    /// itself ("Update automatically", on by default, ADR 0038). Off, it
    /// sends no request unless asked ("Check now").
    pub automatic_updates: bool,
    /// Which releases the updater follows.
    pub update_channel: Channel,
}

impl Default for DevicePreferences {
    fn default() -> Self {
        Self {
            paper_color: PaperColor::default(),
            window_buttons_side: WindowButtonsSide::default(),
            automatic_updates: true,
            update_channel: Channel::default(),
        }
    }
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
            match name.trim() {
                PAPER_COLOR_NAME => {
                    if let Some(paper_color) = PaperColor::from_storage_key(value.trim()) {
                        preferences.paper_color = paper_color;
                    }
                }
                WINDOW_BUTTONS_SIDE_NAME => {
                    if let Some(side) = WindowButtonsSide::from_storage_key(value.trim()) {
                        preferences.window_buttons_side = side;
                    }
                }
                AUTOMATIC_UPDATES_NAME => match value.trim() {
                    "on" => preferences.automatic_updates = true,
                    "off" => preferences.automatic_updates = false,
                    _ => {}
                },
                UPDATE_CHANNEL_NAME => {
                    if let Some(channel) = Channel::from_preference_name(value.trim()) {
                        preferences.update_channel = channel;
                    }
                }
                _ => {}
            }
        }
        preferences
    }

    fn to_text(self) -> String {
        format!(
            "{PAPER_COLOR_NAME} = {}\n{WINDOW_BUTTONS_SIDE_NAME} = {}\n\
             {AUTOMATIC_UPDATES_NAME} = {}\n{UPDATE_CHANNEL_NAME} = {}\n",
            self.paper_color.storage_key(),
            self.window_buttons_side.storage_key(),
            if self.automatic_updates { "on" } else { "off" },
            self.update_channel.preference_name(),
        )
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
            ..DevicePreferences::default()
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
            let preferences = DevicePreferences {
                paper_color,
                ..DevicePreferences::default()
            };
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
        for damaged_text in [
            "",
            "nonsense",
            "paper_color = plaid",
            "= sage",
            "window_buttons_side = middle",
        ] {
            assert_eq!(
                DevicePreferences::from_text(damaged_text),
                DevicePreferences::default()
            );
        }
    }

    #[test]
    fn every_window_buttons_side_survives_a_save() {
        for window_buttons_side in WindowButtonsSide::ALL {
            let preferences = DevicePreferences {
                paper_color: PaperColor::Lilac,
                window_buttons_side,
                ..DevicePreferences::default()
            };
            assert_eq!(
                DevicePreferences::from_text(&preferences.to_text()),
                preferences
            );
        }
    }

    #[test]
    fn the_update_choices_survive_a_save() {
        let preferences = DevicePreferences {
            automatic_updates: false,
            update_channel: Channel::ReleaseCandidates,
            ..DevicePreferences::default()
        };
        assert_eq!(
            DevicePreferences::from_text(&preferences.to_text()),
            preferences
        );
    }

    #[test]
    fn updates_are_automatic_and_stable_by_default() {
        let preferences = DevicePreferences::from_text("paper_color = sage\n");
        assert!(preferences.automatic_updates);
        assert_eq!(preferences.update_channel, Channel::Stable);
        assert!(DevicePreferences::from_text("automatic_updates = maybe").automatic_updates);
    }

    #[test]
    fn window_buttons_go_left_by_default() {
        assert_eq!(
            DevicePreferences::default().window_buttons_side,
            WindowButtonsSide::Left
        );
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
