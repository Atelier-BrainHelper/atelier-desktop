//! Design tokens: every color and size used by the interface.
//!
//! No other file hardcodes a color. This gives the app a consistent look, and
//! dark mode will only be a second set of values for these same functions.
//! The palette is deliberately close to Notion's: warm dark grey text on
//! white, and one blue accent.

use atelier_core::{BlockFont, BlockKind, OptionColor};
use gpui::{FontWeight, Hsla, Pixels, px, rgb, rgba};

/// The font of the whole interface and of page text: San Francisco on macOS
/// (the system's font, as in Notion), Inter elsewhere, shipped with the app
/// (see the `fonts` module).
pub const UI_FONT_FAMILY: &str = if cfg!(target_os = "macos") {
    ".SystemUIFont"
} else {
    "Inter"
};

/// The medium weight of the interface font. San Francisco's is 530: asking
/// it for 500 would give its regular weight.
pub const UI_MEDIUM_WEIGHT: FontWeight = if cfg!(target_os = "macos") {
    FontWeight(530.)
} else {
    FontWeight::MEDIUM
};

/// The medium weight of a font family.
pub fn medium_weight(family: &str) -> FontWeight {
    if family == UI_FONT_FAMILY {
        UI_MEDIUM_WEIGHT
    } else {
        FontWeight::MEDIUM
    }
}

/// Serif font a block can be drawn in (the block menu's "Font"), shipped
/// with the app (see `fonts`).
pub const SERIF_FONT_FAMILY: &str = "Lora";

/// The font family of a block's text: fixed-width for code, whatever the
/// block's font, otherwise the block's own.
pub fn block_font_family(kind: BlockKind, font: BlockFont) -> &'static str {
    match (kind, font) {
        (BlockKind::Code, _) => CODE_FONT_FAMILY,
        (_, BlockFont::Serif) => SERIF_FONT_FAMILY,
        (_, BlockFont::Sans) => UI_FONT_FAMILY,
    }
}

/// Fixed-width font of code, shipped with the app (see the `fonts` module).
pub const CODE_FONT_FAMILY: &str = "Lilex Nerd Font Mono";

/// Window background.
pub fn background() -> Hsla {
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

/// Unavailable controls, such as the back arrow with no page to go back to.
pub fn text_disabled() -> Hsla {
    rgba(0x37352f33).into()
}

/// Grey hint text in empty blocks.
pub fn placeholder() -> Hsla {
    rgba(0x37352f47).into()
}

/// Background of selected text (semi-transparent blue).
pub fn selection() -> Hsla {
    rgba(0x2383e238).into()
}

/// Background of selected blocks (Escape, Shift+arrows, a drag across
/// blocks): lighter than a text selection, as in Notion.
pub fn block_selection() -> Hsla {
    rgba(0x2383e224).into()
}

/// Background of the notice bar, which shows errors (a light red).
pub fn notice_background() -> Hsla {
    rgb(0xfdebec).into()
}

/// Text of the notice bar (a dark red, readable on its background).
pub fn notice_text() -> Hsla {
    rgb(0x9f2f2d).into()
}

/// Background of the bar shown on a page that is in the trash (a light
/// yellow: a warning, not an error).
pub fn trash_bar_background() -> Hsla {
    rgb(0xfbf3db).into()
}

/// Text of the trash bar.
pub fn trash_bar_text() -> Hsla {
    rgb(0x7a5a14).into()
}

/// The veil behind a confirmation window.
pub fn backdrop() -> Hsla {
    rgba(0x0000004d).into()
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

/// Destructive actions, such as "Delete" in a menu.
pub fn danger() -> Hsla {
    rgb(0xeb5757).into()
}

/// Background of the sidebar: a light warm grey that sets it apart from the
/// page.
pub fn sidebar_background() -> Hsla {
    rgb(0xf8f8f7).into()
}

/// Background of the open page's row in the sidebar.
pub fn sidebar_selected() -> Hsla {
    rgba(0x37352f14).into()
}

/// Text of web links (Cmd+K): the accent color, underlined when drawn.
pub fn link() -> Hsla {
    accent()
}

/// Text of page mentions (`@Page`): the plain text color, a little bolder
/// when drawn, so a mention reads as a name rather than a web link.
pub fn mention() -> Hsla {
    text()
}

/// Text of inline equations (Cmd+Shift+E), drawn as their LaTeX source in
/// the fixed-width font until they are rendered.
pub fn equation_text() -> Hsla {
    accent()
}

/// Background of inline equations: the inline code background, until the
/// visual rework gives them their own.
pub fn equation_background() -> Hsla {
    inline_code_background()
}

/// Text of dates in the text (`@Tomorrow`): muted, so a date reads as a
/// note beside the words, as in Notion.
pub fn date_text() -> Hsla {
    text_muted()
}

/// Background of inline code (Cmd+E), as in Notion: a faint grey.
pub fn inline_code_background() -> Hsla {
    rgba(0x8783781f).into()
}

/// Text of inline code: a soft red, as in Notion.
pub fn inline_code_text() -> Hsla {
    rgb(0xeb5757).into()
}

/// Background of code blocks: a light grey, a little cooler than callouts.
pub fn code_background() -> Hsla {
    rgb(0xf3f3f1).into()
}

/// Background of callout blocks: a light warm grey, as in Notion.
pub fn callout_background() -> Hsla {
    rgb(0xf1f1ef).into()
}

/// The thin line around the window, when the app draws its frame (Linux,
/// see the `window_frame` module).
pub fn window_border() -> Hsla {
    rgba(0x0000001f).into()
}

/// The shadow around the window, when the app draws its frame.
pub fn window_shadow() -> Hsla {
    rgba(0x00000040).into()
}

/// Background of the minimize, maximize and close buttons, when the app
/// draws them (Linux): a light grey disc, as in GNOME.
pub fn window_button() -> Hsla {
    rgba(0x37352f14).into()
}

/// Background of a hovered window button.
pub fn window_button_hover() -> Hsla {
    rgba(0x37352f29).into()
}

/// Background and text colors of a select, multi-select or status option,
/// Notion's light palette.
pub fn option_colors(color: OptionColor) -> (Hsla, Hsla) {
    let (background, text) = match color {
        OptionColor::Default => (rgba(0xe3e2e080), rgb(0x32302c)),
        OptionColor::Gray => (rgba(0xe3e2e0ff), rgb(0x32302c)),
        OptionColor::Brown => (rgba(0xeee0daff), rgb(0x442a1e)),
        OptionColor::Orange => (rgba(0xfadec9ff), rgb(0x49290e)),
        OptionColor::Yellow => (rgba(0xfdecc8ff), rgb(0x402c1b)),
        OptionColor::Green => (rgba(0xdbeddbff), rgb(0x1c3829)),
        OptionColor::Blue => (rgba(0xd3e5efff), rgb(0x183347)),
        OptionColor::Purple => (rgba(0xe8deeeff), rgb(0x412454)),
        OptionColor::Pink => (rgba(0xf5e0e9ff), rgb(0x4c2337)),
        OptionColor::Red => (rgba(0xffe2ddff), rgb(0x5d1715)),
    };
    (background.into(), text.into())
}

/// Space left and right of a database's table, which is wider than a page.
pub const DATABASE_SIDE_PADDING: f32 = 96.;

/// Width of the text column in pixels (Notion's default page width).
pub const PAGE_WIDTH: f32 = 708.;
/// Width of the sidebar in pixels.
pub const SIDEBAR_WIDTH: f32 = 248.;
/// Height of the top bar (back and forward, breadcrumb), and of the empty
/// band at the top of the sidebar that leaves room for the macOS window
/// buttons.
pub const TOP_BAR_HEIGHT: f32 = 40.;
/// Width of the shadow around the window, when the app draws its frame
/// (Linux). The mouse resizes the window from this margin.
pub const WINDOW_SHADOW_SIZE: f32 = 12.;
/// Rounding of the window's corners, when the app draws its frame.
pub const WINDOW_CORNER_RADIUS: f32 = 10.;
/// Diameter of the minimize, maximize and close buttons (Linux).
pub const WINDOW_BUTTON_SIZE: f32 = 24.;
/// Width of the left gutter holding bullets, numbers and checkboxes.
pub const MARKER_WIDTH: f32 = 26.;

/// How far each level of nested blocks is shifted to the right: one
/// marker's width, so a child's text lines up after its parent's bullet.
pub const INDENT_WIDTH: f32 = MARKER_WIDTH;

/// Margin on each side of the page's text column: the drag handles of
/// top-level blocks sit in the left one.
pub const PAGE_SIDE_PADDING: f32 = 24.;

/// The least space between the highlights of two selected blocks.
pub const BLOCK_SELECTION_MIN_GAP: f32 = 2.;

/// Size of the ⋮⋮ handle that drags a block, in the margin left of it.
pub const DRAG_HANDLE_WIDTH: f32 = 18.;
pub const DRAG_HANDLE_HEIGHT: f32 = 24.;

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

/// Typography for each block type. Every type is listed, so a new type can't
/// silently get the wrong size.
pub fn metrics(kind: BlockKind) -> BlockMetrics {
    let (font_size, line_height, weight, space_above) = match kind {
        BlockKind::Title => (40., 48., FontWeight::BOLD, 0.),
        BlockKind::Heading1 => (30., 39., FontWeight::SEMIBOLD, 28.),
        BlockKind::Heading2 => (24., 31., FontWeight::SEMIBOLD, 20.),
        BlockKind::Heading3 => (20., 26., FontWeight::SEMIBOLD, 14.),
        BlockKind::Heading4 => (17., 24., FontWeight::SEMIBOLD, 10.),
        BlockKind::Paragraph
        | BlockKind::Bulleted
        | BlockKind::Numbered
        | BlockKind::Todo { .. }
        | BlockKind::Toggle { .. }
        | BlockKind::Quote
        | BlockKind::Callout
        | BlockKind::Divider
        | BlockKind::Page { .. } => (16., 24., FontWeight::NORMAL, 3.),
        BlockKind::Code => (14., 22., FontWeight::NORMAL, 6.),
    };
    BlockMetrics {
        font_size: px(font_size),
        line_height: px(line_height),
        weight,
        space_above: px(space_above),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_medium_weight_follows_the_font_family() {
        assert_eq!(medium_weight(UI_FONT_FAMILY), UI_MEDIUM_WEIGHT);
        assert_eq!(medium_weight(SERIF_FONT_FAMILY), FontWeight::MEDIUM);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn san_franciscos_medium_weight_is_its_own() {
        assert_eq!(UI_FONT_FAMILY, ".SystemUIFont");
        assert_eq!(UI_MEDIUM_WEIGHT, FontWeight(530.));
    }
}
