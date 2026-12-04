//! The app's tints (ADR 0044): the colour family the user picks for this
//! device, in the Settings panel. A tint sets the hue the whole palette
//! leans toward and, for some, an accent of their own.

use super::appearance::Mode;
use super::colour::Oklch;

/// One of the app's tints. Blue is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tint {
    /// A cobalt, deeper than a system blue, with a denim call to action.
    #[default]
    Blue,
    /// A blue leaning toward indigo.
    Ink,
    /// A soft green.
    Sage,
    /// A soft violet.
    Lilac,
    /// A soft pink.
    Blush,
    /// A warm beige.
    Sand,
    /// The "black" tint: a pencil's graphite, matte, with almost no hue.
    Carbon,
}

impl Tint {
    /// Every tint, in the order of the Settings panel.
    pub const ALL: [Self; 7] = [
        Self::Blue,
        Self::Ink,
        Self::Sage,
        Self::Lilac,
        Self::Blush,
        Self::Sand,
        Self::Carbon,
    ];

    /// The name shown to the user.
    pub fn name(self) -> &'static str {
        match self {
            Self::Blue => "Blue",
            Self::Ink => "Ink",
            Self::Sage => "Sage",
            Self::Lilac => "Lilac",
            Self::Blush => "Blush",
            Self::Sand => "Sand",
            Self::Carbon => "Carbon",
        }
    }

    /// The tint's word in the preferences file. Unlike [`Self::name`], it
    /// never gets translated or reworded: a saved choice would be lost.
    pub fn storage_key(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Ink => "ink",
            Self::Sage => "sage",
            Self::Lilac => "lilac",
            Self::Blush => "blush",
            Self::Sand => "sand",
            Self::Carbon => "carbon",
        }
    }

    /// The tint saved as `key`, `None` for a word it doesn't know (such as
    /// a paper colour of the earlier versions).
    pub fn from_storage_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tint| tint.storage_key() == key)
    }

    /// The hue, in degrees, that the greys, strokes and accent lean toward.
    pub fn hue(self) -> f32 {
        match self {
            Self::Blue => 252.,
            Self::Ink => 264.,
            Self::Sage => 155.,
            Self::Lilac => 295.,
            Self::Blush => 15.,
            Self::Sand => 70.,
            Self::Carbon => 265.,
        }
    }

    /// How much of the hue the strokes and the dots take: Carbon's are
    /// nearly grey, a quarter of the others'.
    pub fn stroke_share(self) -> f32 {
        match self {
            Self::Carbon => 0.25,
            _ => 1.,
        }
    }

    /// The tint's accent and call-to-action colours in `mode`. Blue, Ink
    /// and Carbon have their own; the others follow one rule over their
    /// hue, until they are tuned in the app.
    pub fn accents(self, mode: Mode) -> Accents {
        match (self, mode) {
            (Self::Blue, Mode::Light) => Accents {
                accent: Oklch::new(0.56, 0.165, 258.),
                check: Oklch::new(0.56, 0.165, 258.),
                selection: Oklch::new(0.56, 0.165, 258.).with_alpha(0.2),
                cta: Oklch::new(0.54, 0.13, 256.),
                cta_hover: Oklch::new(0.48, 0.13, 256.),
                cta_text: Oklch::new(0.99, 0., 0.),
                cta_soft: Oklch::new(0.935, 0.035, 252.),
                cta_soft_text: Oklch::new(0.45, 0.13, 256.),
            },
            (Self::Blue, Mode::Dark) => Accents {
                accent: Oklch::new(0.72, 0.13, 255.),
                check: Oklch::new(0.56, 0.15, 258.),
                selection: Oklch::new(0.72, 0.13, 255.).with_alpha(0.28),
                cta: Oklch::new(0.70, 0.12, 255.),
                cta_hover: Oklch::new(0.76, 0.11, 255.),
                cta_text: Oklch::new(0.18, 0.03, 258.),
                cta_soft: Oklch::new(0.31, 0.05, 255.),
                cta_soft_text: Oklch::new(0.85, 0.07, 255.),
            },
            (Self::Ink, Mode::Light) => Accents {
                accent: Oklch::new(0.50, 0.14, 264.),
                check: Oklch::new(0.50, 0.14, 264.),
                selection: Oklch::new(0.50, 0.14, 264.).with_alpha(0.18),
                cta: Oklch::new(0.47, 0.10, 264.),
                cta_hover: Oklch::new(0.41, 0.10, 264.),
                cta_text: Oklch::new(0.99, 0., 0.),
                cta_soft: Oklch::new(0.94, 0.022, 264.),
                cta_soft_text: Oklch::new(0.40, 0.10, 264.),
            },
            (Self::Ink, Mode::Dark) => Accents {
                accent: Oklch::new(0.75, 0.10, 264.),
                check: Oklch::new(0.52, 0.13, 264.),
                selection: Oklch::new(0.75, 0.10, 264.).with_alpha(0.26),
                cta: Oklch::new(0.73, 0.08, 264.),
                cta_hover: Oklch::new(0.78, 0.08, 264.),
                cta_text: Oklch::new(0.19, 0.03, 264.),
                cta_soft: Oklch::new(0.31, 0.045, 264.),
                cta_soft_text: Oklch::new(0.86, 0.06, 264.),
            },
            (Self::Carbon, Mode::Light) => Accents {
                accent: Oklch::new(0.44, 0.008, 265.),
                check: Oklch::new(0.40, 0.008, 265.),
                selection: Oklch::new(0.44, 0.008, 265.).with_alpha(0.15),
                cta: Oklch::new(0.40, 0.008, 265.),
                cta_hover: Oklch::new(0.33, 0.008, 265.),
                cta_text: Oklch::new(0.99, 0., 0.),
                cta_soft: Oklch::new(0.935, 0.003, 265.),
                cta_soft_text: Oklch::new(0.38, 0.008, 265.),
            },
            (Self::Carbon, Mode::Dark) => Accents {
                accent: Oklch::new(0.82, 0.006, 265.),
                check: Oklch::new(0.52, 0.008, 265.),
                selection: Oklch::new(0.82, 0.006, 265.).with_alpha(0.20),
                cta: Oklch::new(0.80, 0.006, 265.),
                cta_hover: Oklch::new(0.86, 0.006, 265.),
                cta_text: Oklch::new(0.20, 0.006, 265.),
                cta_soft: Oklch::new(0.30, 0.006, 265.),
                cta_soft_text: Oklch::new(0.84, 0.006, 265.),
            },
            (_, Mode::Light) => Accents::general_light(self.hue()),
            (_, Mode::Dark) => Accents::general_dark(self.hue()),
        }
    }
}

/// The colours a tint gives to what stands out: links and focus (the
/// accent) and the buttons that act (the call to action, "CTA").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Accents {
    /// Links, focus, selected text's base.
    pub accent: Oklch,
    /// The fill of a ticked to-do, under a white tick: deeper than the
    /// accent in dark mode, so the tick stays legible.
    pub check: Oklch,
    /// Selected text, see-through.
    pub selection: Oklch,
    /// Buttons that act ("Update Atelier", "New", "Restore"), loading,
    /// the workspace dot.
    pub cta: Oklch,
    /// A hovered CTA: darker in light mode, lighter in dark mode.
    pub cta_hover: Oklch,
    /// The label on a CTA: white in light mode, dark in dark mode.
    pub cta_text: Oklch,
    /// Secondary actions ("What's new?").
    pub cta_soft: Oklch,
    /// The label on a secondary action.
    pub cta_soft_text: Oklch,
}

impl Accents {
    /// The light accents of a tint with none of its own.
    fn general_light(hue: f32) -> Self {
        Self {
            accent: Oklch::new(0.60, 0.15, hue),
            check: Oklch::new(0.60, 0.15, hue),
            selection: Oklch::new(0.60, 0.15, hue).with_alpha(0.22),
            cta: Oklch::new(0.62, 0.085, hue),
            cta_hover: Oklch::new(0.57, 0.095, hue),
            cta_text: Oklch::new(0.995, 0., 0.),
            cta_soft: Oklch::new(0.93, 0.03, hue),
            cta_soft_text: Oklch::new(0.42, 0.09, hue),
        }
    }

    /// The dark accents of a tint with none of its own.
    fn general_dark(hue: f32) -> Self {
        Self {
            accent: Oklch::new(0.72, 0.12, hue),
            check: Oklch::new(0.56, 0.13, hue),
            selection: Oklch::new(0.72, 0.12, hue).with_alpha(0.30),
            cta: Oklch::new(0.70, 0.085, hue),
            cta_hover: Oklch::new(0.75, 0.085, hue),
            cta_text: Oklch::new(0.18, 0.02, hue),
            cta_soft: Oklch::new(0.31, 0.045, hue),
            cta_soft_text: Oklch::new(0.86, 0.06, hue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_tint_is_blue() {
        assert_eq!(Tint::default(), Tint::Blue);
    }

    #[test]
    fn every_tint_comes_back_from_its_storage_key() {
        for tint in Tint::ALL {
            assert_eq!(Tint::from_storage_key(tint.storage_key()), Some(tint));
        }
    }

    #[test]
    fn the_paper_colours_of_earlier_versions_are_not_tints() {
        for old_key in ["natural", "ice", "mist", "slate"] {
            assert_eq!(Tint::from_storage_key(old_key), None);
        }
    }

    #[test]
    fn every_tint_has_its_own_hue_or_stroke_share() {
        for (index, tint) in Tint::ALL.iter().enumerate() {
            for other in &Tint::ALL[index + 1..] {
                assert!(
                    tint.hue() != other.hue() || tint.stroke_share() != other.stroke_share(),
                    "{tint:?} and {other:?}"
                );
            }
        }
    }
}
