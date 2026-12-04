//! The "Tint" setting (ADR 0046): one of the app's tints, or "System", the
//! tint nearest to the accent colour the user picked for the whole system
//! (macOS, GNOME).

use gpui::Rgba;

use super::colour::Oklch;
use super::tint::Tint;

/// Under this chroma, the system's accent counts as a grey (macOS's
/// Graphite, GNOME's Slate), and the app takes Carbon.
const GREY_ACCENT_CHROMA: f32 = 0.05;

/// The tints a system accent can turn into, and the hue each one catches.
/// Ink is left out: it is too close to Blue to tell apart from an accent.
/// Blush catches at 5° rather than its own 15°, so a red goes to Blush and
/// an orange to Sand.
const ACCENT_HUES: [(Tint, f32); 5] = [
    (Tint::Blue, 252.),
    (Tint::Sage, 155.),
    (Tint::Lilac, 295.),
    (Tint::Blush, 5.),
    (Tint::Sand, 70.),
];

/// The "Tint" setting: a chosen tint, or the system's accent colour.
/// A preference of the device, saved in `preferences.txt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TintChoice {
    /// The tint nearest to the system's accent colour, followed live;
    /// Blue where the system has none.
    #[default]
    System,
    /// Always this tint.
    Chosen(Tint),
}

impl TintChoice {
    /// The word saved in the preferences file: `system`, or the tint's
    /// own word.
    pub fn storage_key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Chosen(tint) => tint.storage_key(),
        }
    }

    /// The choice saved as `key`, `None` for a word it doesn't know.
    pub fn from_storage_key(key: &str) -> Option<Self> {
        if key == "system" {
            return Some(Self::System);
        }
        Tint::from_storage_key(key).map(Self::Chosen)
    }

    /// The tint the app is drawn in, when the system's accent colour is
    /// `system_accent` (`None` where the system has none).
    pub fn tint(self, system_accent: Option<Rgba>) -> Tint {
        match self {
            Self::System => system_accent.map_or(Tint::Blue, nearest_tint),
            Self::Chosen(tint) => tint,
        }
    }
}

/// The app's tint nearest to `accent`, a system accent colour: Carbon for
/// a grey, otherwise the tint whose hue is the closest around the colour
/// wheel.
pub fn nearest_tint(accent: Rgba) -> Tint {
    let accent = Oklch::from_rgba(accent);
    if accent.chroma < GREY_ACCENT_CHROMA {
        return Tint::Carbon;
    }
    let distance = |hue: f32| {
        let gap = (accent.hue - hue).rem_euclid(360.);
        gap.min(360. - gap)
    };
    ACCENT_HUES
        .into_iter()
        .min_by(|(_, first), (_, second)| distance(*first).total_cmp(&distance(*second)))
        .map_or(Tint::Blue, |(tint, _)| tint)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An opaque colour from its `#rrggbb` channels.
    fn screen_colour(red: u8, green: u8, blue: u8) -> Rgba {
        Rgba {
            r: f32::from(red) / 255.,
            g: f32::from(green) / 255.,
            b: f32::from(blue) / 255.,
            a: 1.,
        }
    }

    #[test]
    fn every_macos_accent_gets_its_tint() {
        for (accent_name, accent, expected) in [
            ("blue", screen_colour(0x00, 0x7a, 0xff), Tint::Blue),
            ("purple", screen_colour(0x95, 0x3d, 0x96), Tint::Lilac),
            ("pink", screen_colour(0xf7, 0x4f, 0x9e), Tint::Blush),
            ("red", screen_colour(0xe0, 0x38, 0x3e), Tint::Blush),
            ("orange", screen_colour(0xf7, 0x82, 0x1b), Tint::Sand),
            ("yellow", screen_colour(0xff, 0xc7, 0x26), Tint::Sand),
            ("green", screen_colour(0x62, 0xba, 0x46), Tint::Sage),
            ("graphite", screen_colour(0x8c, 0x8c, 0x8c), Tint::Carbon),
        ] {
            assert_eq!(nearest_tint(accent), expected, "{accent_name}");
        }
    }

    #[test]
    fn every_gnome_accent_gets_its_tint() {
        for (accent_name, accent, expected) in [
            ("blue", screen_colour(0x35, 0x84, 0xe4), Tint::Blue),
            ("teal", screen_colour(0x21, 0x90, 0xa4), Tint::Blue),
            ("green", screen_colour(0x3a, 0x94, 0x4a), Tint::Sage),
            ("yellow", screen_colour(0xc8, 0x88, 0x00), Tint::Sand),
            ("orange", screen_colour(0xed, 0x5b, 0x00), Tint::Sand),
            ("red", screen_colour(0xe6, 0x2d, 0x42), Tint::Blush),
            ("pink", screen_colour(0xd5, 0x61, 0x99), Tint::Blush),
            ("purple", screen_colour(0x91, 0x41, 0xac), Tint::Lilac),
            ("slate", screen_colour(0x6f, 0x83, 0x96), Tint::Carbon),
        ] {
            assert_eq!(nearest_tint(accent), expected, "{accent_name}");
        }
    }

    #[test]
    fn system_without_an_accent_is_blue() {
        assert_eq!(TintChoice::System.tint(None), Tint::Blue);
    }

    #[test]
    fn a_chosen_tint_ignores_the_system() {
        let green = screen_colour(0x62, 0xba, 0x46);
        assert_eq!(TintChoice::Chosen(Tint::Ink).tint(Some(green)), Tint::Ink);
        assert_eq!(TintChoice::System.tint(Some(green)), Tint::Sage);
    }

    #[test]
    fn every_choice_comes_back_from_its_storage_key() {
        let choices = std::iter::once(TintChoice::System).chain(Tint::ALL.map(TintChoice::Chosen));
        for choice in choices {
            assert_eq!(
                TintChoice::from_storage_key(choice.storage_key()),
                Some(choice)
            );
        }
        assert_eq!(TintChoice::from_storage_key("natural"), None);
    }
}
