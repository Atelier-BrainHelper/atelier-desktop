//! Design tokens: every color and size used by the interface.
//!
//! No other file hardcodes a color. This gives the app a consistent look, and
//! dark mode will only be a second set of values for these same functions.
//! The palette is deliberately close to Notion's: warm dark grey text on
//! white, and one blue accent.

use atelier_core::BlockKind;
use gpui::{FontWeight, Hsla, Pixels, px, rgb, rgba};

/// Window background.
pub fn bg() -> Hsla {
    rgb(0xffffff).into()
}

/// Main text color.
pub fn text() -> Hsla {
    rgb(0x37352f).into()
}

/// Secondary text: top bar, menu hints, ticked to-dos.
pub fn text_muted() -> Hsla {
    rgb(0x91918e).into()
}

/// Grey hint text in empty blocks.
pub fn placeholder() -> Hsla {
    rgba(0x37352f47).into()
}

/// Background of selected text (semi-transparent blue).
pub fn selection() -> Hsla {
    rgba(0x2383e238).into()
}

/// Text cursor color.
pub fn caret() -> Hsla {
    rgb(0x37352f).into()
}

/// Accent color: ticked checkboxes, future links and focus rings.
pub fn accent() -> Hsla {
    rgb(0x2383e2).into()
}

/// Thin separators and menu outlines.
pub fn border() -> Hsla {
    rgba(0x37352f1f).into()
}

/// Background of hovered or highlighted items.
pub fn hover() -> Hsla {
    rgba(0x37352f0f).into()
}

/// Background of floating surfaces such as menus.
pub fn surface() -> Hsla {
    rgb(0xffffff).into()
}

/// Width of the text column in pixels (Notion's default page width).
pub const PAGE_WIDTH: f32 = 708.;
/// Width of the left gutter holding bullets, numbers and checkboxes.
pub const MARKER_WIDTH: f32 = 26.;

/// Typography of one block type.
pub struct BlockMetrics {
    /// Text size.
    pub font_size: Pixels,
    /// Height of one line of text, including spacing between lines.
    pub line_height: Pixels,
    /// Boldness of the font.
    pub weight: FontWeight,
    /// Space above the block: headings get more room than body text, which
    /// makes the structure of a page readable at a glance.
    pub space_above: Pixels,
}

/// Typography for each block type: (size, line height, weight, space above).
pub fn metrics(kind: BlockKind) -> BlockMetrics {
    let (size, line, weight, above) = match kind {
        BlockKind::Title => (40., 48., FontWeight::BOLD, 0.),
        BlockKind::Heading1 => (30., 39., FontWeight::SEMIBOLD, 28.),
        BlockKind::Heading2 => (24., 31., FontWeight::SEMIBOLD, 20.),
        BlockKind::Heading3 => (20., 26., FontWeight::SEMIBOLD, 14.),
        _ => (16., 24., FontWeight::NORMAL, 3.),
    };
    BlockMetrics {
        font_size: px(size),
        line_height: px(line),
        weight,
        space_above: px(above),
    }
}
