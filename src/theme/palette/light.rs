//! The rules of the light palette: dark text on near-white surfaces.

use super::{GreyChroma, Palette, RED_HUE};
use crate::theme::appearance::Mode;
use crate::theme::colour::Oklch;
use crate::theme::tint::Tint;

/// The light palette of `tint`.
pub(super) fn palette(tint: Tint) -> Palette {
    let hue = tint.hue();
    let stroke_share = tint.stroke_share();
    let GreyChroma { c0, c1, c2, .. } = GreyChroma::STEPS;
    let grey = |lightness: f32, chroma: f32| Oklch::new(lightness, chroma, hue).to_hsla();
    let stroke = |lightness: f32, chroma: f32| grey(lightness, chroma * stroke_share);
    let red = |lightness: f32, chroma: f32| Oklch::new(lightness, chroma, RED_HUE).to_hsla();
    let text = grey(0.32, c2);
    let accents = tint.accents(Mode::Light);

    Palette {
        tint,
        mode: Mode::Light,

        app_background: grey(0.975, c1),
        page: grey(0.998, c0),
        paper: grey(0.962, c2 + 0.006),
        surface: grey(0.995, c0),
        field: grey(0.935, c2),

        text,
        text_muted: grey(0.55, c2),
        icon: grey(0.55, c2),
        placeholder: text.opacity(0.30),

        stroke: stroke(0.86, 0.013),
        stroke_soft: stroke(0.91, 0.009),
        stroke_strong: stroke(0.72, 0.028),
        dot: stroke(0.80, 0.011).opacity(0.7),

        hover: text.opacity(0.06),
        selected_row: text.opacity(0.08),
        paper_field: stroke(0.52, 0.04).opacity(0.085),
        paper_hover: stroke(0.52, 0.045).opacity(0.08),
        paper_selected_row: stroke(0.52, 0.045).opacity(0.12),

        accent: accents.accent.to_hsla(),
        check: accents.check.to_hsla(),
        selection: accents.selection.to_hsla(),
        cta: accents.cta.to_hsla(),
        cta_hover: accents.cta_hover.to_hsla(),
        cta_text: accents.cta_text.to_hsla(),
        cta_soft: accents.cta_soft.to_hsla(),
        cta_soft_text: accents.cta_soft_text.to_hsla(),

        danger: red(0.60, 0.18),
        notice_background: red(0.955, 0.025),
        notice_text: red(0.45, 0.13),
        bin_background: Oklch::new(0.96, 0.04, 90.).to_hsla(),
        bin_text: Oklch::new(0.46, 0.08, 80.).to_hsla(),

        code_background: grey(0.968, c2 + 0.004),
        callout_background: grey(0.97, c2),
        inline_code: red(0.58, 0.14),

        shadow: Oklch::new(0., 0., 0.).with_alpha(0.10).to_hsla(),
        sheen: Oklch::new(1., 0., 0.).with_alpha(0.38).to_hsla(),
        edge: Oklch::new(1., 0., 0.).with_alpha(0.75).to_hsla(),
        tooltip_background: grey(0.28, c2).opacity(0.96),
        tooltip_text: Oklch::new(0.98, 0., 0.).to_hsla(),
        backdrop: Oklch::new(0., 0., 0.).with_alpha(0.30).to_hsla(),
        white: Oklch::new(1., 0., 0.).to_hsla(),
    }
}
