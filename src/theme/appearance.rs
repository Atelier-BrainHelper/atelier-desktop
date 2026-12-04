//! Light and dark mode (ADR 0044): the "Appearance" the user picks in the
//! Settings panel, and the mode it gives once the system's own appearance
//! is known.

use gpui::WindowAppearance;

/// Whether the app is drawn light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Dark text on light surfaces.
    #[default]
    Light,
    /// Light text on dark surfaces.
    Dark,
}

impl Mode {
    /// Both modes, for tests that check every palette.
    #[cfg(test)]
    pub const ALL: [Self; 2] = [Self::Light, Self::Dark];

    /// The mode of an appearance the system reports.
    pub fn of_system(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}

/// The "Appearance" setting: light, dark, or whatever the system shows.
/// A preference of the device, saved in `preferences.txt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    /// Follows the system's light or dark appearance, live.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl Appearance {
    /// Every choice, in the order of the Settings panel.
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// The name shown in the Settings panel.
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// The word saved in the preferences file. Never change one: a saved
    /// choice would be forgotten.
    pub fn storage_key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// The choice saved as `key`, `None` for a word it doesn't know.
    pub fn from_storage_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|appearance| appearance.storage_key() == key)
    }

    /// The mode the app is drawn in, when the system shows `system_mode`.
    pub fn mode(self, system_mode: Mode) -> Mode {
        match self {
            Self::System => system_mode,
            Self::Light => Mode::Light,
            Self::Dark => Mode::Dark,
        }
    }

    /// The appearance the app forces on its windows' frames, `None` when
    /// they follow the system.
    pub fn forced_window_appearance(self) -> Option<WindowAppearance> {
        match self {
            Self::System => None,
            Self::Light => Some(WindowAppearance::Light),
            Self::Dark => Some(WindowAppearance::Dark),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_follows_the_system_and_the_others_do_not() {
        for system_mode in Mode::ALL {
            assert_eq!(Appearance::System.mode(system_mode), system_mode);
            assert_eq!(Appearance::Light.mode(system_mode), Mode::Light);
            assert_eq!(Appearance::Dark.mode(system_mode), Mode::Dark);
        }
    }

    #[test]
    fn vibrant_appearances_count_as_their_mode() {
        assert_eq!(Mode::of_system(WindowAppearance::VibrantDark), Mode::Dark);
        assert_eq!(Mode::of_system(WindowAppearance::VibrantLight), Mode::Light);
    }

    #[test]
    fn every_appearance_comes_back_from_its_storage_key() {
        for appearance in Appearance::ALL {
            assert_eq!(
                Appearance::from_storage_key(appearance.storage_key()),
                Some(appearance)
            );
        }
        assert_eq!(Appearance::from_storage_key("sepia"), None);
    }
}
