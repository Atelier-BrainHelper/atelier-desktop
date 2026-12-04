//! The rules of the dark palette: light text on surfaces that take a
//! little more of the tint than the light ones, so the dark greys don't
//! look dead.

use super::{GreyChroma, Palette, RED_HUE};
use crate::theme::appearance::Mode;
use crate::theme::colour::Oklch;
use crate::theme::tint::Tint;

/// The dark palette of `tint`.
pub(super) fn palette(tint: Tint) -> Palette {
    let hue = tint.hue();
    let stroke_share = tint.stroke_share();
    let GreyChroma { c1, c2, c3, .. } = GreyChroma::STEPS;
    let grey = |lightness: f32, chroma: f32| Oklch::new(lightness, chroma, hue).to_hsla();
    let stroke = |lightness: f32, chroma: f32| grey(lightness, chroma * stroke_share);
    let red = |lightness: f32, chroma: f32| Oklch::new(lightness, chroma, RED_HUE).to_hsla();
    let text = grey(0.92, c1);
    let accents = tint.accents(Mode::Dark);

    Palette {
        tint,
        mode: Mode::Dark,

        app_background: grey(0.19, c3 + 0.004),
        page: grey(0.215, c3 + 0.002),
        paper: grey(0.26, c3 + 0.008),
        surface: grey(0.255, c3),
        field: grey(0.27, c3 + 0.004),

        text,
        text_muted: grey(0.68, c2),
        icon: grey(0.66, c2),
        placeholder: text.opacity(0.30),

        stroke: stroke(0.34, 0.018),
        stroke_soft: stroke(0.29, 0.013),
        stroke_strong: stroke(0.48, 0.034),
        dot: stroke(0.40, 0.018).opacity(0.7),

        hover: text.opacity(0.06),
        selected_row: text.opacity(0.09),
        paper_field: stroke(0.82, 0.035).opacity(0.09),
        paper_hover: stroke(0.82, 0.04).opacity(0.08),
        paper_selected_row: stroke(0.82, 0.04).opacity(0.12),

        accent: accents.accent.to_hsla(),
        check: accents.check.to_hsla(),
        selection: accents.selection.to_hsla(),
        cta: accents.cta.to_hsla(),
        cta_hover: accents.cta_hover.to_hsla(),
        cta_text: accents.cta_text.to_hsla(),
        cta_soft: accents.cta_soft.to_hsla(),
        cta_soft_text: accents.cta_soft_text.to_hsla(),

        danger: red(0.70, 0.16),
        notice_background: red(0.30, 0.06),
        notice_text: red(0.86, 0.07),
        bin_background: Oklch::new(0.30, 0.05, 85.).to_hsla(),
        bin_text: Oklch::new(0.88, 0.07, 85.).to_hsla(),

        code_background: grey(0.245, c3 + 0.006),
        callout_background: grey(0.25, c3 + 0.004),
        inline_code: red(0.74, 0.12),

        // Black needs more strength on a dark sheet, or it doesn't show.
        shadow: Oklch::new(0., 0., 0.).with_alpha(0.45).to_hsla(),
        sheen: Oklch::new(1., 0., 0.).with_alpha(0.05).to_hsla(),
        // Any stronger, the highlight reads as a thicker stroke.
        edge: Oklch::new(1., 0., 0.).with_alpha(0.03).to_hsla(),
        tooltip_background: grey(0.92, c1).opacity(0.97),
        tooltip_text: grey(0.22, c2),
        backdrop: Oklch::new(0., 0., 0.).with_alpha(0.50).to_hsla(),
        white: Oklch::new(1., 0., 0.).to_hsla(),
    }
}
