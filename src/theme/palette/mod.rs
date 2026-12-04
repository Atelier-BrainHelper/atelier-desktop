//! The palette (ADR 0044): every colour of the interface, computed from the
//! tint and the mode by fixed rules, so that seven tints in two modes stay
//! coherent without picking 1,300 values by hand.
//!
//! - [`Palette`] holds the tokens, the names of
//!   `design-protos/figma-tokens/atelier.tokens.json`;
//! - `light` and `dark` hold the rules of each mode;
//! - `roles` names what the interface derives from the tokens (a
//!   see-through accent for drop targets, the overlay shadow…);
//! - `options` gives the select options their colours.
//!
//! The app reads the palette in use with `theme::palette(cx)` (see the
//! `active` module).

mod dark;
mod light;
mod options;
mod roles;
#[cfg(test)]
mod tests;

use gpui::Hsla;

use super::appearance::Mode;
use super::tint::Tint;

/// How much of the hue the greys take, as chroma: barely any, so the text
/// stays nearly neutral and the strokes and the accent carry the colour.
const GREY_TINT: f32 = 0.001;

/// The hue of the red of destructive actions, errors and inline code,
/// whatever the tint.
const RED_HUE: f32 = 25.;

/// Every colour token of the interface, for one tint in one mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The tint the palette is computed from.
    pub tint: Tint,
    /// Light or dark.
    pub mode: Mode,

    // Surfaces.
    /// The sheet behind everything: under the dot grid, the grain and the
    /// pinned sidebar.
    pub app_background: Hsla,
    /// The page, and the plain windows (unlocking a workspace…).
    pub page: Hsla,
    /// The Paper material: the floating sidebar, and the menus in dark
    /// mode. Drawn see-through (see [`Palette::paper_tint`]).
    pub paper: Hsla,
    /// Surfaces that don't float: panels, cards, menus in light mode
    /// (drawn see-through there, see [`Palette::menu_tint`]).
    pub surface: Hsla,
    /// Fields: the search field, the favourite tiles.
    pub field: Hsla,

    // Text and icons.
    /// Main text, and the text cursor.
    pub text: Hsla,
    /// Secondary text: dates, shortcuts, headings of lists.
    pub text_muted: Hsla,
    /// Icons.
    pub icon: Hsla,
    /// The hint in an empty block.
    pub placeholder: Hsla,

    // Strokes: parts stand apart by a 1 px stroke, never a shadow.
    /// The page's and window's outline, separators, menu outlines.
    pub stroke: Hsla,
    /// Lines inside a part: tables, code, callouts.
    pub stroke_soft: Hsla,
    /// Checkboxes, mention underlines, dashed drop areas.
    pub stroke_strong: Hsla,
    /// The dots of the sheet's grid.
    pub dot: Hsla,

    // States.
    /// A hovered row or button.
    pub hover: Hsla,
    /// The open page's row, a pressed button.
    pub selected_row: Hsla,
    /// A field inside the Paper.
    pub paper_field: Hsla,
    /// A hovered row inside the Paper.
    pub paper_hover: Hsla,
    /// The open page's row inside the Paper.
    pub paper_selected_row: Hsla,

    // Accent and call to action.
    /// Links, focus, drop lines, the dragged card's outline.
    pub accent: Hsla,
    /// The fill of a ticked to-do, under a [`Palette::white`] tick.
    pub check: Hsla,
    /// Selected text.
    pub selection: Hsla,
    /// Buttons that act ("New", "Restore", "Update Atelier"), loading,
    /// the workspace dot.
    pub cta: Hsla,
    /// A hovered CTA.
    pub cta_hover: Hsla,
    /// The label on a CTA, a danger button or a ticked to-do.
    pub cta_text: Hsla,
    /// Secondary actions ("What's new?").
    pub cta_soft: Hsla,
    /// The label on a secondary action.
    pub cta_soft_text: Hsla,

    // Meaning: these keep their hue whatever the tint.
    /// Destructive actions and errors.
    pub danger: Hsla,
    /// The notice bar, which shows errors.
    pub notice_background: Hsla,
    /// The notice bar's text.
    pub notice_text: Hsla,
    /// The bar over a page in the Bin (a warning, not an error).
    pub bin_background: Hsla,
    /// The Bin bar's text.
    pub bin_text: Hsla,

    // Blocks.
    /// Code blocks and inline code.
    pub code_background: Hsla,
    /// Callout blocks.
    pub callout_background: Hsla,
    /// The text of inline code.
    pub inline_code: Hsla,

    // Overlays.
    /// The one shadow of the app, under what floats (see
    /// [`Palette::overlay_shadow`]).
    pub shadow: Hsla,
    /// The light falling on the top left of the Paper.
    pub sheen: Hsla,
    /// The 1 px highlight along the top of the Paper.
    pub edge: Hsla,
    /// A hover tooltip: the one inverted surface.
    pub tooltip_background: Hsla,
    /// A tooltip's text.
    pub tooltip_text: Hsla,
    /// The veil behind a confirmation window.
    pub backdrop: Hsla,
    /// White, in both modes: what sits on a strong fill whatever the mode
    /// (a to-do's tick, a hint over a darkened cover).
    pub white: Hsla,
}

/// The palette before anything is chosen: the default tint, light.
impl Default for Palette {
    fn default() -> Self {
        Self::new(Tint::default(), Mode::Light)
    }
}

impl Palette {
    /// The palette of `tint` in `mode`.
    pub fn new(tint: Tint, mode: Mode) -> Self {
        match mode {
            Mode::Light => light::palette(tint),
            Mode::Dark => dark::palette(tint),
        }
    }
}

/// The steps of the greys' chroma: how much of the tint's hue each family
/// of greys takes (`c0` for the page, the lightest, to `c3` for the dark
/// surfaces).
struct GreyChroma {
    c0: f32,
    c1: f32,
    c2: f32,
    c3: f32,
}

impl GreyChroma {
    const STEPS: Self = Self {
        c0: 0.3 * GREY_TINT,
        c1: GREY_TINT,
        c2: 1.6 * GREY_TINT,
        c3: 2.2 * GREY_TINT,
    };
}
