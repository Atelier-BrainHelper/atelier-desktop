//! Colour arithmetic for the palette (ADR 0044): writing a colour in OKLCH,
//! turning it into the `Hsla` that GPUI draws, mixing two colours, and
//! measuring the contrast between a text and its background.
//!
//! The palette's rules are written in OKLCH (lightness, chroma, hue)
//! because a step of lightness looks the same in every hue there, so one
//! rule holds for every tint. The conversion is the one of
//! `design-protos/figma-tokens/make_tokens.py`, which wrote the reference
//! values: both must give the same colours.

use gpui::{Hsla, Rgba};

/// A colour written as OKLCH, the way the palette's rules are written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    /// How light the colour looks, from 0 (black) to 1 (white).
    pub lightness: f32,
    /// How colourful it is: 0 is a grey; the palette's vivid accents stay
    /// under 0.2.
    pub chroma: f32,
    /// Which colour it is, as an angle in degrees (252 is the default
    /// blue, 25 the red of destructive actions).
    pub hue: f32,
    /// How opaque it is, from 0 (invisible) to 1.
    pub alpha: f32,
}

impl Oklch {
    /// An opaque colour.
    pub const fn new(lightness: f32, chroma: f32, hue: f32) -> Self {
        Self {
            lightness,
            chroma,
            hue,
            alpha: 1.,
        }
    }

    /// The same colour, at `alpha` opacity.
    pub const fn with_alpha(self, alpha: f32) -> Self {
        Self { alpha, ..self }
    }

    /// The colour in gamma-encoded sRGB, each channel from 0 to 1. A
    /// colour outside what a screen shows is clipped to the nearest one.
    pub fn to_rgba(self) -> Rgba {
        let hue_radians = self.hue.to_radians();
        let a = self.chroma * hue_radians.cos();
        let b = self.chroma * hue_radians.sin();
        // OKLab to linear sRGB (Björn Ottosson's published matrices).
        let long = (self.lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let medium = (self.lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let short = (self.lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        let red = 4.076_741_7 * long - 3.307_711_6 * medium + 0.230_969_94 * short;
        let green = -1.268_438 * long + 2.609_757_4 * medium - 0.341_319_38 * short;
        let blue = -0.004_196_086_3 * long - 0.703_418_6 * medium + 1.707_614_7 * short;
        Rgba {
            r: encode_gamma(red),
            g: encode_gamma(green),
            b: encode_gamma(blue),
            a: self.alpha,
        }
    }

    /// The colour as GPUI draws it.
    pub fn to_hsla(self) -> Hsla {
        self.to_rgba().into()
    }
}

/// A linear sRGB channel, clipped to 0..1, in the screen's gamma.
fn encode_gamma(linear: f32) -> f32 {
    let linear = linear.clamp(0., 1.);
    if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1. / 2.4) - 0.055
    }
}

/// `from` moved toward `to` by `share` (0 keeps `from`, 1 gives `to`),
/// each of red, green, blue and opacity on its own. Used where the app
/// shows one colour turning into another, such as the sidebar's fades as
/// it goes from pinned to floating.
pub fn mix(from: Hsla, to: Hsla, share: f32) -> Hsla {
    let share = share.clamp(0., 1.);
    let from = from.to_rgb();
    let to = to.to_rgb();
    let between = |start: f32, end: f32| start + (end - start) * share;
    Rgba {
        r: between(from.r, to.r),
        g: between(from.g, to.g),
        b: between(from.b, to.b),
        a: between(from.a, to.a),
    }
    .into()
}

/// How well `foreground` reads over `background`, from 1 (the same colour)
/// to 21 (black on white), following the Web Content Accessibility
/// Guidelines (WCAG 2): body text needs 4.5, large text and icons 3. A
/// see-through foreground is first laid over the background, as it is
/// drawn.
#[cfg(test)]
pub fn contrast_ratio(foreground: Hsla, background: Hsla) -> f32 {
    let drawn = background.blend(foreground);
    let foreground_luminance = relative_luminance(drawn);
    let background_luminance = relative_luminance(background);
    let lighter = foreground_luminance.max(background_luminance);
    let darker = foreground_luminance.min(background_luminance);
    (lighter + 0.05) / (darker + 0.05)
}

/// How much light a colour gives to the eye, from 0 (black) to 1 (white).
#[cfg(test)]
fn relative_luminance(colour: Hsla) -> f32 {
    let rgba = colour.to_rgb();
    let linear = |channel: f32| {
        if channel <= 0.040_45 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgba.r) + 0.7152 * linear(rgba.g) + 0.0722 * linear(rgba.b)
}

/// The colour in `#rrggbb`, as the reference tokens and Figma write it.
#[cfg(test)]
pub fn hex(colour: Hsla) -> String {
    let rgba = colour.to_rgb();
    let channel = |value: f32| (value * 255.).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(rgba.r),
        channel(rgba.g),
        channel(rgba.b)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_lightness_is_white_and_none_is_black() {
        assert_eq!(hex(Oklch::new(1., 0., 0.).to_hsla()), "#ffffff");
        assert_eq!(hex(Oklch::new(0., 0., 0.).to_hsla()), "#000000");
    }

    #[test]
    fn the_conversion_gives_the_reference_tokens() {
        // Values written by make_tokens.py into atelier.tokens.json.
        let reference = [
            (Oklch::new(0.32, 0.0016, 252.), "#323334"), // Blue, light, text
            (Oklch::new(0.975, 0.001, 252.), "#f6f7f7"), // Blue, light, sheet
            (Oklch::new(0.86, 0.013, 252.), "#cbd2d9"),  // Blue, light, stroke
            (Oklch::new(0.56, 0.165, 258.), "#2d72d3"),  // Blue, light, accent
            (Oklch::new(0.6, 0.15, 155.), "#009956"),    // Sage, light, accent
            (Oklch::new(0.72, 0.13, 255.), "#6aa7f4"),   // Blue, dark, accent
        ];
        for (colour, expected) in reference {
            assert_eq!(hex(colour.to_hsla()), expected, "{colour:?}");
        }
    }

    #[test]
    fn every_colour_lands_on_the_screen() {
        // Out-of-gamut colours are clipped, never NaN or out of range.
        for lightness_step in 0..=20 {
            for chroma_step in 0..=8 {
                for hue_step in 0..36 {
                    let colour = Oklch::new(
                        lightness_step as f32 / 20.,
                        chroma_step as f32 * 0.05,
                        hue_step as f32 * 10.,
                    )
                    .to_rgba();
                    for channel in [colour.r, colour.g, colour.b] {
                        assert!((0. ..=1.).contains(&channel), "{colour:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn black_on_white_has_a_contrast_of_21() {
        let black = Oklch::new(0., 0., 0.).to_hsla();
        let white = Oklch::new(1., 0., 0.).to_hsla();
        assert!((contrast_ratio(black, white) - 21.).abs() < 0.01);
        assert!((contrast_ratio(white, black) - 21.).abs() < 0.01);
        assert!((contrast_ratio(white, white) - 1.).abs() < 0.01);
    }

    #[test]
    fn a_see_through_text_reads_as_drawn_over_its_background() {
        let black = Oklch::new(0., 0., 0.).to_hsla();
        let white = Oklch::new(1., 0., 0.).to_hsla();
        assert!(contrast_ratio(black.opacity(0.3), white) < contrast_ratio(black, white) / 2.);
    }

    #[test]
    fn mixing_moves_toward_the_other_colour() {
        let black = Oklch::new(0., 0., 0.).to_hsla();
        let white = Oklch::new(1., 0., 0.).to_hsla();
        assert_eq!(hex(mix(black, white, 0.)), "#000000");
        assert_eq!(hex(mix(black, white, 1.)), "#ffffff");
        let halfway = mix(black, white, 0.5).to_rgb();
        assert!((halfway.r - 0.5).abs() < 0.01, "{halfway:?}");
    }
}
