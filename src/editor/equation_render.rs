//! Drawing inline equations as formulas (ADR 0019).
//!
//! The core keeps each equation's LaTeX source (`TextStyle::Equation`).
//! Here, latex-rust lays the source out and draws it as an SVG, once per
//! source (cached), at a size of one point: its width, height and baseline
//! are then in em, valid for every font size.
//!
//! In a block's text, an equation takes the room of its width: no-break
//! spaces (see [`room`]), in the block's font, so the line never breaks
//! inside it and the cursor, clicks and the selection work on it as on any
//! text. The block's canvas then paints the SVG over that room, on the
//! text's baseline, in the text's color (`Window::paint_svg`, which draws it
//! sharp at the screen's resolution). A source latex-rust can't read is
//! drawn as its LaTeX, as before.
//!
//! This is the only module that knows latex-rust: another engine would
//! replace this file alone.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::SharedString;
use latex_rust::{Dim, MathFont, MathStyle, SvgOptions, layout, parse, render_svg_with_metrics};

/// The wide character of an equation's room: a no-break space.
pub(super) const WIDE_SPACE: char = '\u{00A0}';
/// The narrow character of an equation's room: a narrow no-break space.
pub(super) const NARROW_SPACE: char = '\u{202F}';

/// An equation laid out and drawn.
pub(super) struct RenderedEquation {
    /// The SVG, drawn in one color (the text's, given when painting).
    pub(super) svg: Arc<[u8]>,
    /// Names the drawing in GPUI's cache of rasterized SVGs: the same
    /// source always gives the same key.
    pub(super) key: SharedString,
    /// Its width, in em.
    pub(super) width_em: f32,
    /// Its height, in em.
    pub(super) height_em: f32,
    /// From its top to its baseline, in em.
    pub(super) baseline_em: f32,
}

/// The widths of the two characters of a room, in em of a font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RoomSpaces {
    /// The width of [`WIDE_SPACE`].
    pub(super) wide_em: f32,
    /// The width of [`NARROW_SPACE`].
    pub(super) narrow_em: f32,
}

impl Default for RoomSpaces {
    /// Inter's widths, used until the block's font is measured.
    fn default() -> Self {
        Self {
            wide_em: 0.28,
            narrow_em: 0.2,
        }
    }
}

/// The room of an equation `width_em` wide: no-break spaces, wide ones then
/// narrow ones, at least that wide (and less than a narrow space wider).
pub(super) fn room(width_em: f32, spaces: RoomSpaces) -> String {
    let wide_count = (width_em / spaces.wide_em).floor().max(0.) as usize;
    let rest = width_em - wide_count as f32 * spaces.wide_em;
    let narrow_count = (rest / spaces.narrow_em).ceil().max(0.) as usize;
    let mut room = String::new();
    room.extend(std::iter::repeat_n(WIDE_SPACE, wide_count));
    room.extend(std::iter::repeat_n(NARROW_SPACE, narrow_count.max(1)));
    room
}

/// A dimension of latex-rust as a number.
fn to_f32(dimension: &Dim) -> Option<f32> {
    let (numerator, denominator) = dimension.as_ratio()?;
    (denominator != 0).then(|| numerator as f32 / denominator as f32)
}

/// Lays out and draws equations, keeping each source's result.
pub(super) struct EquationRenderer {
    /// The math font; `None` if it couldn't be loaded (equations then stay
    /// drawn as their source).
    font: Option<MathFont>,
    /// Each source drawn so far, `None` when it couldn't be.
    drawn: RefCell<HashMap<String, Option<Rc<RenderedEquation>>>>,
}

impl EquationRenderer {
    /// A renderer with latex-rust's embedded math font (STIX Two Math).
    pub(super) fn new() -> Self {
        Self {
            font: MathFont::stix_two_math().ok(),
            drawn: RefCell::new(HashMap::new()),
        }
    }

    /// The drawing of a LaTeX source, `None` when it can't be read.
    pub(super) fn render(&self, latex: &str) -> Option<Rc<RenderedEquation>> {
        if let Some(drawn) = self.drawn.borrow().get(latex) {
            return drawn.clone();
        }
        let drawn = self.draw(latex).map(Rc::new);
        self.drawn
            .borrow_mut()
            .insert(latex.to_string(), drawn.clone());
        drawn
    }

    fn draw(&self, latex: &str) -> Option<RenderedEquation> {
        let font = self.font.as_ref()?;
        let tree = layout(&parse(latex).ok()?, font, MathStyle::Text).ok()?;
        let options = SvgOptions {
            font_size_pt: Dim::from_i64(1),
            ..SvgOptions::default()
        };
        let image = render_svg_with_metrics(&tree, font, &options).ok()?;
        let width_em = to_f32(&image.width_pt)?;
        let height_em = to_f32(&image.height_pt)?;
        if width_em <= 0. || height_em <= 0. {
            return None;
        }
        Some(RenderedEquation {
            key: format!("equation:{latex}").into(),
            svg: Arc::from(image.svg.into_bytes()),
            width_em,
            height_em,
            baseline_em: to_f32(&image.baseline_pt)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fraction_is_drawn_and_its_size_is_in_em() {
        let renderer = EquationRenderer::new();
        let fraction = renderer.render(r"\frac{a}{b}").expect("drawn");
        assert!(fraction.width_em > 0.3 && fraction.width_em < 2.);
        assert!(fraction.height_em > 1.);
        assert!(fraction.baseline_em > 0. && fraction.baseline_em < fraction.height_em);
        assert!(std::str::from_utf8(&fraction.svg).unwrap().contains("<svg"));
        // The second time comes from the cache.
        assert!(Rc::ptr_eq(
            &fraction,
            &renderer.render(r"\frac{a}{b}").unwrap()
        ));
    }

    #[test]
    fn a_source_that_isnt_latex_is_not_drawn() {
        let renderer = EquationRenderer::new();
        assert!(renderer.render(r"\frac{a}{").is_none());
        assert!(renderer.render(r"\notacommand").is_none());
    }

    #[test]
    fn a_room_is_at_least_as_wide_as_the_equation_and_never_breaks() {
        let spaces = RoomSpaces {
            wide_em: 0.25,
            narrow_em: 0.2,
        };
        for width_em in [0.1, 0.5, 1.33, 4.07] {
            let room = room(width_em, spaces);
            let wide = room.chars().filter(|&c| c == WIDE_SPACE).count() as f32;
            let narrow = room.chars().filter(|&c| c == NARROW_SPACE).count() as f32;
            let room_width = wide * spaces.wide_em + narrow * spaces.narrow_em;
            assert!(room_width >= width_em - 1e-4, "{width_em}: {room_width}");
            assert!(
                room_width < width_em + spaces.narrow_em + 1e-4,
                "{width_em}"
            );
            assert!(room.chars().all(|c| c == WIDE_SPACE || c == NARROW_SPACE));
        }
    }
}
