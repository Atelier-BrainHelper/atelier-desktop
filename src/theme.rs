//! Design tokens: every color and size used by the interface.
//!
//! No other file hardcodes a color. This gives the app a consistent look, and
//! dark mode will only be a second set of values for these same functions.
//! The palette is quiet: warm dark grey text on white, and one blue
//! accent.

use atelier_core::{BlockFont, BlockKind, OptionColor};
use gpui::{FontWeight, Hsla, Pixels, px, rgb, rgba};

/// The font of the whole interface and of page text: San Francisco on macOS
/// (the system's font), Inter elsewhere, shipped with the app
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
/// block's font, otherwise the block's own. "Mono" uses the code's font,
/// Lilex.
pub fn block_font_family(kind: BlockKind, font: BlockFont) -> &'static str {
    match (kind, font) {
        (BlockKind::Code | BlockKind::Equation, _) => CODE_FONT_FAMILY,
        (_, BlockFont::Serif) => SERIF_FONT_FAMILY,
        (_, BlockFont::Sans) => UI_FONT_FAMILY,
        (_, BlockFont::Mono) => CODE_FONT_FAMILY,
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
/// blocks): lighter than a text selection.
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

/// Background of a database's "New" button, the soft blue of the design.
pub fn new_row_button() -> Hsla {
    rgb(0x76a5c8).into()
}

/// Text and icon of a database's "New" button.
pub fn new_row_button_text() -> Hsla {
    rgb(0xffffff).into()
}

/// "Add cover" while image files are dragged over the window: a light
/// blue, under a dashed accent outline.
pub fn cover_drop_target() -> Hsla {
    accent().opacity(0.1)
}

/// Background of a chip showing a setting the shown view applies (a sort,
/// later a filter), under the view tabs.
pub fn active_view_setting() -> Hsla {
    accent().opacity(0.1)
}

/// Background of a table row selected with its box.
pub fn selected_row() -> Hsla {
    accent().opacity(0.08)
}

/// Thin separators and menu outlines.
pub fn border() -> Hsla {
    rgba(0x37352f1f).into()
}

/// The chevron of the swipe arrow (see `editor::navigation_gestures`),
/// in the text's colour: the whole arrow fades in as the fingers move.
pub fn swipe_arrow_icon() -> Hsla {
    text()
}

/// Background of the swipe arrow once armed: lifting the fingers goes
/// back or forward.
pub fn swipe_arrow_armed_background() -> Hsla {
    accent()
}

/// The chevron of the armed swipe arrow.
pub fn swipe_arrow_armed_icon() -> Hsla {
    rgb(0xffffff).into()
}

/// Background of hovered or highlighted items.
pub fn hover() -> Hsla {
    rgba(0x37352f0f).into()
}

/// Background of a hover tooltip: dark, so it reads over any page.
pub fn tooltip_background() -> Hsla {
    rgba(0x2f2e2bf2).into()
}

/// Text of a hover tooltip.
pub fn tooltip_text() -> Hsla {
    rgb(0xffffff).into()
}

/// The shortcut in a hover tooltip, quieter than its name.
pub fn tooltip_shortcut() -> Hsla {
    rgba(0xffffff99).into()
}

/// Background of floating surfaces such as menus.
pub fn surface() -> Hsla {
    rgb(0xffffff).into()
}

/// The white over what a menu blurs (Figma "Material/Light/Popover"):
/// white at 80 %.
pub fn menu_popover_tint() -> Hsla {
    rgba(0xffffffcc).into()
}

/// The shadow under a menu.
pub fn menu_shadow() -> Hsla {
    rgba(0x0000001a).into()
}

/// The search palette (Cmd+K) floats higher than the menus: a wide, soft
/// shadow far below it, and a close one that sets it on the page.
pub fn page_palette_shadow() -> Hsla {
    rgba(0x0000002e).into()
}
pub fn page_palette_contact_shadow() -> Hsla {
    rgba(0x00000014).into()
}

/// The search palette's field: a light grey, outlined in blue-grey.
pub fn page_palette_search_background() -> Hsla {
    rgb(0xf3f3f3).into()
}
pub fn page_palette_search_border() -> Hsla {
    rgb(0x8fb1c8).into()
}

/// The chip of the search's filter ("Databases", "In Books"): the
/// accent, lightly.
pub fn omnisearch_chip() -> Hsla {
    accent().opacity(0.12)
}

/// The flash of the block a search result leads to, at its strongest:
/// the accent, lightly. Each frame scales it down (see `block_flash`).
pub fn block_flash() -> Hsla {
    accent().opacity(0.22)
}

/// The lines between groups of a menu.
pub fn menu_separator() -> Hsla {
    rgb(0xd9d9d9).into()
}

/// The search field of a menu: the text color at 8 %.
pub fn menu_search_background() -> Hsla {
    rgba(0x37352f14).into()
}

/// A menu's title and shortcuts: the text color at 60 %.
pub fn menu_text_secondary() -> Hsla {
    rgba(0x37352f99).into()
}

/// Destructive actions, such as "Delete" in a menu.
pub fn danger() -> Hsla {
    rgb(0xeb5757).into()
}

/// The sheet behind the page and the pinned sidebar: the paper's color the
/// user picked, or a light grey for the natural paper.
pub fn app_background(paper_color: PaperColor) -> Hsla {
    rgb(app_background_hex(paper_color)).into()
}

/// The sheet's color for the natural paper.
const NATURAL_APP_BACKGROUND: u32 = 0xfbfbfa;

/// [`app_background`], in hexadecimal, for the colors mixed from it.
fn app_background_hex(paper_color: PaperColor) -> u32 {
    match paper_color {
        PaperColor::Natural => NATURAL_APP_BACKGROUND,
        tinted => tinted.paper_hex(),
    }
}

/// The dots of the app's background: a neutral grey, from the text's
/// color, so they sit on the grey sheet without a blue cast.
pub fn background_dot() -> Hsla {
    rgba(0x37352f30).into()
}

// --- The paper material (ADR 0015) -------------------------------------------
//
// Every setting of the "paper" look, in one place: the frosted floating
// sidebar and the app's background. GPUI can't blur what is under an element, so the paper redraws
// the page's text under it as soft smudges, then covers them with a tint, a
// light sheen and a fine grain (see `editor/material.rs`).

/// The paper's own color, before any tint.
const NATURAL_PAPER: u32 = 0xf1f4f5;
/// The Ice paper, from the design reference.
const ICE_PAPER: u32 = 0xdfe8ea;
/// How much of the chosen color goes into the paper.
const PAPER_COLOR_STRENGTH: f32 = 0.16;
/// How much the paper covers what is under it.
const PAPER_OPACITY: f32 = 0.7;
/// How soft the page's text looks through the paper.
pub const PAPER_BLUR: f32 = 20.;
/// Strength of the grain on the paper.
pub const PAPER_GRAIN: f32 = 0.05;
/// Strength of the grain on the app's background.
pub const BACKGROUND_GRAIN: f32 = 0.06;
/// The grain's tile on screen (the file holds twice the pixels, for Retina).
pub const PAPER_GRAIN_TILE_SIZE: f32 = 256.;
/// How dark the page's text looks through the paper, before the tint
/// covers it.
pub const PAPER_TEXT_GHOST: f32 = 0.62;
/// How much of a line's height its smudge covers: letters don't fill it.
pub const PAPER_SMUDGE_HEIGHT_SHARE: f32 = 0.62;
/// Smudges fade out this close to a rounded panel's top and bottom: GPUI
/// clips to square corners, which would otherwise show at the rounded ones.
pub const PAPER_SMUDGE_EDGE_FADE: f32 = 26.;
/// How much of a line's height an emoji's smudge covers.
pub const PAPER_EMOJI_SMUDGE_SHARE: f32 = 0.9;
/// How strong an emoji's color is under the paper's tint.
pub const PAPER_EMOJI_GHOST: f32 = 1.;
/// How strong an emoji's color is over the paper's tint: under it alone,
/// colors would look washed out.
pub const PAPER_EMOJI_GLOW: f32 = 0.3;
/// Where the paper's sheen stops, as a share of the panel's diagonal.
pub const PAPER_SHEEN_REACH: f32 = 0.42;
/// The largest side, in pixels, of the tiny copy of a cover that the paper
/// stretches into a blur: smaller is blurrier. At this size, one pixel of
/// a cover across the page covers about `PAPER_BLUR` on screen, like the
/// text's smudges. Only macOS makes that copy for now.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const COVER_BLUR_SOURCE_SIZE: u32 = 80;
/// The height of the fade at a scrolling edge (the sidebar's list).
pub const SCROLL_FADE_HEIGHT: f32 = 28.;
/// How many pixels must be hidden for that fade to reach full strength.
pub const SCROLL_FADE_RAMP: f32 = 24.;
/// How many bands draw that fade (GPUI's gradients have two stops).
pub const SCROLL_FADE_BANDS: usize = 7;
/// Diameter of a dot of the app's background, and of a whiteboard. Drawn
/// at a whole number of device pixels (4 on a Retina screen, 2 otherwise),
/// so every dot looks the same.
pub const BACKGROUND_DOT_DIAMETER: f32 = 2.;

/// The paper's tint, over the softened content under it.
pub fn paper_tint(paper_color: PaperColor) -> Hsla {
    Hsla::from(rgb(paper_color.paper_hex())).opacity(PAPER_OPACITY)
}

/// The light falling on the top left of the paper.
pub fn paper_sheen() -> Hsla {
    rgba(0xffffff4d).into()
}

/// The thin highlight along the top of a paper panel.
pub fn paper_highlight() -> Hsla {
    rgba(0xffffffb8).into()
}

/// The light edge of a paper panel.
pub fn paper_edge() -> Hsla {
    rgba(0xffffffb3).into()
}

/// The color the user tints the app's paper with, in the Settings panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaperColor {
    /// The paper without any tint.
    Natural,
    #[default]
    Ice,
    Mist,
    Sage,
    Lilac,
    Blush,
    Sand,
    Slate,
}

impl PaperColor {
    /// Every choice, in the order the Settings panel shows them.
    pub const ALL: [Self; 8] = [
        Self::Natural,
        Self::Ice,
        Self::Mist,
        Self::Sage,
        Self::Lilac,
        Self::Blush,
        Self::Sand,
        Self::Slate,
    ];

    /// The name shown to the user.
    pub fn name(self) -> &'static str {
        match self {
            Self::Natural => "Natural",
            Self::Ice => "Ice",
            Self::Mist => "Mist",
            Self::Sage => "Sage",
            Self::Lilac => "Lilac",
            Self::Blush => "Blush",
            Self::Sand => "Sand",
            Self::Slate => "Slate",
        }
    }

    /// The color's name in the preferences file. Unlike [`Self::name`], it
    /// never gets translated or reworded.
    pub fn storage_key(self) -> &'static str {
        match self {
            Self::Natural => "natural",
            Self::Ice => "ice",
            Self::Mist => "mist",
            Self::Sage => "sage",
            Self::Lilac => "lilac",
            Self::Blush => "blush",
            Self::Sand => "sand",
            Self::Slate => "slate",
        }
    }

    /// The color saved under `storage_key`, if there is one.
    pub fn from_storage_key(storage_key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|color| color.storage_key() == storage_key)
    }

    /// The pure color, as its swatch shows it.
    fn swatch_hex(self) -> u32 {
        match self {
            Self::Natural => NATURAL_PAPER,
            Self::Ice => 0x7fa6bd,
            Self::Mist => 0x8a9aa6,
            Self::Sage => 0x84a08e,
            Self::Lilac => 0x9c94bd,
            Self::Blush => 0xc49a9f,
            Self::Sand => 0xb9a788,
            Self::Slate => 0x56626b,
        }
    }

    /// The swatch's color in the Settings panel.
    pub fn swatch(self) -> Hsla {
        rgb(self.swatch_hex()).into()
    }

    /// The paper once tinted: a small share of the color in the natural
    /// paper, so that every choice stays subtle.
    fn paper_hex(self) -> u32 {
        match self {
            // Ice, the default, is set from the design reference rather than
            // mixed: the middle of its #E5ECEE to #D9E3E7 gradient.
            Self::Ice => ICE_PAPER,
            _ => mix(NATURAL_PAPER, self.swatch_hex(), PAPER_COLOR_STRENGTH),
        }
    }
}

/// `from` moved toward `to` by `share` (0 keeps `from`, 1 gives `to`), for
/// two colors written in hexadecimal (`0xf1f4f5`). Each of red, green and
/// blue is mixed on its own.
fn mix(from: u32, to: u32, share: f32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |mixed, shift| {
        let from_channel = ((from >> shift) & 0xff) as f32;
        let to_channel = ((to >> shift) & 0xff) as f32;
        let channel = (from_channel + (to_channel - from_channel) * share).round() as u32;
        mixed | (channel.min(0xff) << shift)
    })
}

/// The color the sidebar's list fades into at its scrolling edges: the app's
/// background when pinned, the frosted panel (its tint over white) when
/// floating.
pub fn sidebar_scroll_fade(floating_amount: f32, paper_color: PaperColor) -> Hsla {
    let floating = mix(0xffffff, paper_color.paper_hex(), PAPER_OPACITY);
    rgb(mix(
        app_background_hex(paper_color),
        floating,
        floating_amount,
    ))
    .into()
}

/// The small, close shadow under the floating sidebar, at full strength.
pub fn floating_sidebar_contact_shadow() -> Hsla {
    rgba(0x19293314).into()
}

/// The sidebar's icons.
pub fn sidebar_icon() -> Hsla {
    rgb(SIDEBAR_ICON).into()
}

/// The sidebar's icons, in hexadecimal.
const SIDEBAR_ICON: u32 = 0x787774;

/// How much of the icon colour a disabled icon keeps: see-through, so that
/// it stays visible but faint on every paper colour (an opaque light grey
/// vanished on the tinted papers).
const DISABLED_ICON_OPACITY: f32 = 0.35;

/// A sidebar icon that can't be used right now (back with no history).
pub fn sidebar_icon_disabled() -> Hsla {
    Hsla::from(rgb(SIDEBAR_ICON)).opacity(DISABLED_ICON_OPACITY)
}

/// The sidebar's section headings.
pub fn sidebar_heading() -> Hsla {
    rgb(0x9b9a97).into()
}

/// The text of the search field.
pub fn sidebar_search_text() -> Hsla {
    rgb(0x797979).into()
}

/// The fill of the sidebar's controls, and its dividing line.
pub fn sidebar_control() -> Hsla {
    rgba(0x37352f14).into()
}

/// The workspace's round avatar.
pub fn workspace_avatar() -> Hsla {
    rgba(0x8c99a152).into()
}

/// The shadow of the floating sidebar, at full strength.
pub fn floating_sidebar_shadow() -> Hsla {
    rgba(0x19293326).into()
}

/// The hairline around the floating sidebar, at full strength.
pub fn floating_sidebar_outline() -> Hsla {
    rgba(0x0000001a).into()
}

/// The thin line around the page's container. The container casts no
/// shadow: it lies flat on the dotted sheet.
pub fn page_outline() -> Hsla {
    rgb(0xcbd8db).into()
}

/// Background of the open page's row in the sidebar.
pub fn sidebar_selected() -> Hsla {
    rgba(0x37352f14).into()
}

/// How long a row's hover highlight takes to fade after the mouse leaves
/// it: a quick sweep leaves a trail of two or three fading rows.
pub const HOVER_TRAIL_FADE_MS: u64 = 160;
/// Rounding of a hovered row: a page in the sidebar, a link to a sub-page.
pub const HOVER_ROW_RADIUS: f32 = 6.;

/// A sidebar row a dragged page would go inside.
pub fn sidebar_drop_target() -> Hsla {
    accent().opacity(0.18)
}

/// A page block of the open page that dragged page blocks would go
/// inside: lit like a row of the tree.
pub fn page_block_drop_target() -> Hsla {
    sidebar_drop_target()
}

/// Outline of the sidebar row the keyboard acts on.
pub fn sidebar_keyboard_outline() -> Hsla {
    accent().opacity(0.55)
}

/// Thickness of the line showing where a dragged page would land.
pub const SIDEBAR_DROP_LINE: f32 = 2.;
/// Widest label following the pointer while dragging a page.
pub const SIDEBAR_DRAG_LABEL_WIDTH: f32 = 240.;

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

/// A symbol used as a page's icon (Ionicons), wherever the page is listed.
pub fn page_symbol() -> Hsla {
    text_muted()
}

/// Side of one icon in the icon picker's grid.
pub const ICON_PICKER_CELL: f32 = 34.;
/// Size of an emoji or symbol in the icon picker.
pub const ICON_PICKER_GLYPH: f32 = 20.;
/// Height of the scrolling grid of the icon picker.
pub const ICON_PICKER_LIST_HEIGHT: f32 = 272.;
/// Height of a page's cover image.
pub const PAGE_COVER_HEIGHT: f32 = 220.;

/// Height of the cover band at the top of a gallery's cards.
pub const GALLERY_COVER_HEIGHT: f32 = 132.;

// --- Cover patterns and the cover picker (ADR 0017) ---------------------------

/// The paper under a pattern cover.
pub fn cover_pattern_background() -> Hsla {
    rgb(0xf7f8f9).into()
}

/// The dots of the "Dot grid" cover.
pub fn cover_pattern_dot() -> Hsla {
    rgba(0x8c99a180).into()
}

/// The lines of the "Graph Paper" cover.
pub fn cover_pattern_line() -> Hsla {
    rgba(0x8c99a138).into()
}

/// Distance between two dots, or two lines, of a pattern cover. Fixed in
/// pixels: a wider window shows more of the pattern, never a stretched one.
pub const COVER_PATTERN_PITCH: f32 = 18.;
/// Diameter of a dot of the "Dot grid" cover.
pub const COVER_PATTERN_DOT_DIAMETER: f32 = 2.;
/// Thickness of a line of the "Graph Paper" cover.
pub const COVER_PATTERN_LINE_WIDTH: f32 = 1.;
/// The pitch of a pattern in the cover picker's small previews.
pub const COVER_PREVIEW_PITCH: f32 = 7.;

/// The cover picker's panel (Figma "Cover picker").
pub const COVER_PICKER_WIDTH: f32 = 322.;
/// Inner margin of the cover picker.
pub const COVER_PICKER_PADDING: f32 = 20.;
/// The tallest the cover picker grows.
pub const COVER_PICKER_MAX_HEIGHT: f32 = 400.;
/// Corner radius of the cover picker.
pub const COVER_PICKER_RADIUS: f32 = 14.;
/// Background of the cover picker.
pub fn cover_picker_background() -> Hsla {
    rgb(0xfafafa).into()
}

/// A pattern card of the cover picker (Figma "Pattern Selector").
pub const COVER_CARD_WIDTH: f32 = 135.;
/// Height of a pattern card.
pub const COVER_CARD_HEIGHT: f32 = 90.;
/// Inner margin of a pattern card.
pub const COVER_CARD_PADDING: f32 = 8.;
/// Space between a card's title and its preview.
pub const COVER_CARD_GAP: f32 = 10.;
/// Corner radius of a pattern card.
pub const COVER_CARD_RADIUS: f32 = 7.2;
/// Space between two pattern cards.
pub const COVER_CARD_SPACING: f32 = 12.;
/// A pattern card's own color: white at 80 %.
pub fn cover_card_background() -> Hsla {
    rgba(0xffffffcc).into()
}

/// The shadow under a pattern card (0, 0.9, blur 1.8).
pub fn cover_card_shadow() -> Hsla {
    rgba(0x00000026).into()
}

/// The outline and check mark of the chosen pattern card.
pub fn cover_card_selected() -> Hsla {
    rgb(0x9dbbd0).into()
}

/// The page lines sketched in a pattern card's preview.
pub fn cover_preview_sketch() -> Hsla {
    rgba(0x8c99a14d).into()
}

/// The dashed outline of the "Drag files in" area.
pub fn cover_drop_outline() -> Hsla {
    rgba(0x37352f33).into()
}

/// Height of the "Drag files in" area.
pub const COVER_DROP_AREA_HEIGHT: f32 = 90.;
/// Size of the icon above a page's title.
pub const PAGE_ICON_SIZE: f32 = 64.;
/// Height of the line holding the icon above a page's title.
pub const PAGE_ICON_LINE_HEIGHT: f32 = 80.;
/// Width of the clickable box around the icon above a page's title.
pub const PAGE_ICON_BOX: f32 = 84.;
/// Top of "Add icon", in the space above a title without an icon.
pub const ADD_ICON_TOP: f32 = 20.;

/// Text of dates in the text (`@Tomorrow`): muted, so a date reads as a
/// note beside the words.
pub fn date_text() -> Hsla {
    text_muted()
}

/// Background of inline code (Cmd+E): a faint grey.
pub fn inline_code_background() -> Hsla {
    rgba(0x8783781f).into()
}

/// Text of inline code: a soft red.
pub fn inline_code_text() -> Hsla {
    rgb(0xeb5757).into()
}

/// Background of code blocks: a light grey, a little cooler than callouts.
pub fn code_background() -> Hsla {
    rgb(0xf3f3f1).into()
}

/// Background of callout blocks: a light warm grey.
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
/// in the light theme.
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

/// Width of the text column in pixels (the default page width).
pub const PAGE_WIDTH: f32 = 708.;
/// Width of the pinned sidebar. It sits [`PAGE_INSET`] from the window's
/// edges, like the page, so both start on a line of the dot grid.
pub const SIDEBAR_WIDTH: f32 = 208.;
/// Where the page's container starts when the sidebar is pinned: one gap
/// after the sidebar, on a line of the dot grid (8 + 18 × 12).
pub const PINNED_PAGE_LEFT: f32 = PAGE_INSET + SIDEBAR_WIDTH + PAGE_INSET;
/// Width of the sidebar floating over the page.
pub const FLOATING_SIDEBAR_WIDTH: f32 = 264.;
/// Space between the floating sidebar's edges and its content. The pinned
/// sidebar has none: its content lines up on the dot grid.
pub const FLOATING_SIDEBAR_PADDING: f32 = 12.;
/// Space left of an icon in a sidebar row (a page, the search field, the
/// footer): it centres an 18 px icon on a column of dots.
pub const SIDEBAR_CONTENT_INSET: f32 = 10.;
/// Height of a page row.
pub const SIDEBAR_ROW_HEIGHT: f32 = 32.;
/// Space between two page rows: with the row, two grid steps.
pub const SIDEBAR_ROW_GAP: f32 = 4.;
/// Space between the sidebar's sections (search, favourites, "Private"
/// and its pages): one grid step.
pub const SIDEBAR_SECTION_GAP: f32 = DOT_PITCH;
/// Height of the "Private" heading: one grid step.
pub const SIDEBAR_HEADING_HEIGHT: f32 = DOT_PITCH;
/// Size of the sidebar's text: page titles and search.
pub const SIDEBAR_TEXT_SIZE: f32 = 14.;
/// Line height of the sidebar's text.
pub const SIDEBAR_LINE_HEIGHT: f32 = 17.;
/// Size of the "Private" heading, smaller than the pages under it.
pub const SIDEBAR_HEADING_TEXT_SIZE: f32 = 13.;
/// Space between the "Private" heading and its first page: less than
/// between sections, so the heading reads as part of its list.
pub const SIDEBAR_HEADING_TO_ROWS_GAP: f32 = 11.;
/// How far the "Private" heading moves down from its section's grid line.
/// None: the heading sits on the line, so its pages start 7 px above the
/// next ones (18 + 11 = 29, not 36). Shifting it by
/// `2 * DOT_PITCH - SIDEBAR_HEADING_HEIGHT - SIDEBAR_HEADING_TO_ROWS_GAP`
/// (7) would put the pages back on the grid instead.
pub const SIDEBAR_HEADING_TOP_SHIFT: f32 = 0.;
/// Size of the sidebar's icons (navigation, footer).
pub const SIDEBAR_ICON_SIZE: f32 = 18.;
/// Space between two icons of the sidebar: icons sit every other column of
/// dots.
pub const SIDEBAR_ICON_GAP: f32 = DOT_PITCH;
/// Space between the controls row and the search field: half a grid step,
/// so that the field, [`SIDEBAR_SEARCH_HEIGHT`] tall, ends on a grid line.
pub const SIDEBAR_SEARCH_TOP_GAP: f32 = DOT_PITCH / 2.;
/// Height of the search field: two and a half grid steps, a larger target
/// than a page row.
pub const SIDEBAR_SEARCH_HEIGHT: f32 = 45.;
/// Height of the row holding the window buttons and the navigation.
pub const SIDEBAR_CONTROLS_HEIGHT: f32 = 36.;
/// Height of the footer's row of icons.
pub const SIDEBAR_FOOTER_ICONS_HEIGHT: f32 = 36.;
/// Height of the workspace switcher.
pub const SIDEBAR_SWITCHER_HEIGHT: f32 = 36.;
/// How many favourite tiles the sidebar shows, and their size. The tiles
/// are a placeholder for now: favourites don't exist yet.
pub const FAVOURITE_TILE_COUNT: usize = 4;
pub const FAVOURITE_TILE_WIDTH: f32 = 46.;
pub const FAVOURITE_TILE_HEIGHT: f32 = 36.;
pub const FAVOURITE_TILE_RADIUS: f32 = 6.;
/// Space between the window's edges and the floating sidebar.
pub const FLOATING_SIDEBAR_INSET: f32 = 16.;
/// Rounding of the floating sidebar's corners.
pub const FLOATING_SIDEBAR_RADIUS: f32 = 8.;
/// Space between the window's edges and the page's container.
pub const PAGE_INSET: f32 = 8.;
/// Rounding of the page container's corners.
pub const PAGE_CORNER_RADIUS: f32 = 8.;
/// The macOS window buttons, when the sidebar is pinned: the close
/// button (14 points wide) centred on the second column of dots, and the
/// three buttons centred in the controls row. macOS sets their size.
pub const WINDOW_BUTTONS_PINNED: (f32, f32) = (20., 19.);
/// The macOS window buttons, inside the floating sidebar: in its padding
/// corner, centred in the controls row.
pub const WINDOW_BUTTONS_FLOATING: (f32, f32) = (28., 39.);
/// The macOS window buttons of the small windows (unlocking a workspace…).
pub const WINDOW_BUTTONS_SMALL_WINDOW: (f32, f32) = (14., 13.);
/// Distance between the dots of the app's background: the grid every panel
/// of the window lines up on.
pub const DOT_PITCH: f32 = 18.;
/// The centre of the first dot, from the window's corner. With
/// [`PAGE_INSET`] at 8, the window's panels start on the first dot's top
/// and left edges, and every [`DOT_PITCH`] after that is a grid line.
pub const DOT_ORIGIN: f32 = 9.;
/// Diameter of a paper color's swatch in the Settings panel.
pub const PAPER_SWATCH_SIZE: f32 = 20.;
/// Space between two paper color swatches.
pub const PAPER_SWATCH_GAP: f32 = 6.;
/// Height of the top bar (back and forward, breadcrumb): two grid steps,
/// level with the sidebar's controls row. Also the title strip of the small
/// windows.
pub const TOP_BAR_HEIGHT: f32 = 36.;
/// Width of the shadow around the window, when the app draws its frame
/// (Linux). The mouse resizes the window from this margin.
pub const WINDOW_SHADOW_SIZE: f32 = 12.;
/// Rounding of the window's corners, when the app draws its frame.
pub const WINDOW_CORNER_RADIUS: f32 = 10.;
/// Diameter of the minimize, maximize and close buttons (Linux).
pub const WINDOW_BUTTON_SIZE: f32 = 24.;
/// Width and height of the symbol inside a window button (Linux): the
/// minimize dash, the maximize square, the close cross.
pub const WINDOW_BUTTON_SYMBOL_SIZE: f32 = 9.;
/// Thickness of the lines that draw the window buttons' symbols (Linux).
pub const WINDOW_BUTTON_SYMBOL_STROKE: f32 = 1.5;
/// Width of the left gutter holding bullets, numbers and checkboxes.
pub const MARKER_WIDTH: f32 = 26.;
/// Size of a toggle heading's chevron icon. The drawn chevron is half its
/// height (12 px), as in the design reference, at every heading level.
pub const TOGGLE_HEADING_CHEVRON_SIZE: f32 = 24.;
/// Clickable square around a toggle heading's chevron, shaded on hover.
pub const TOGGLE_HEADING_CHEVRON_BOX: f32 = 24.;

/// How far each level of nested blocks is shifted to the right: one
/// marker's width, so a child's text lines up after its parent's bullet.
pub const INDENT_WIDTH: f32 = MARKER_WIDTH;

/// Margin on each side of the page's text column: the drag handles of
/// top-level blocks sit in the left one.
pub const PAGE_SIDE_PADDING: f32 = 24.;

/// The least space between the highlights of two selected blocks.
pub const BLOCK_SELECTION_MIN_GAP: f32 = 2.;
/// How far a selected block's highlight reaches left of its text.
pub const BLOCK_SELECTION_PADDING_LEFT: f32 = 6.;

/// Space between a tooltip's edges and its text, left and right, and top
/// and bottom.
pub const TOOLTIP_PADDING_X: f32 = 8.;
pub const TOOLTIP_PADDING_Y: f32 = 4.;
/// Rounding of a tooltip's corners.
pub const TOOLTIP_RADIUS: f32 = 6.;
/// Size of a tooltip's text.
pub const TOOLTIP_TEXT_SIZE: f32 = 12.;
/// Space between a tooltip's name and its shortcut.
pub const TOOLTIP_SHORTCUT_GAP: f32 = 8.;

/// The Settings screen: its panel's width, the space kept between the panel
/// and the window's edges, and the padding inside the panel.
pub const SETTINGS_WIDTH: f32 = 560.;
pub const SETTINGS_SCREEN_MARGIN: f32 = 40.;
pub const SETTINGS_PADDING: f32 = 20.;

/// The list of keyboard shortcuts: its width, its tallest height, the
/// height of a line and the space above each section.
pub const SHORTCUTS_LIST_WIDTH: f32 = 520.;
pub const SHORTCUTS_LIST_MAX_HEIGHT: f32 = 640.;
pub const SHORTCUTS_LINE_HEIGHT: f32 = 30.;
pub const SHORTCUTS_SECTION_GAP: f32 = 14.;

/// Width of a menu (Figma "Menu").
pub const MENU_WIDTH: f32 = 230.;
/// Space between a menu's edges and its buttons, left and right.
pub const MENU_PADDING_X: f32 = 6.;
/// Space between a menu's edges and its buttons, top and bottom.
pub const MENU_PADDING_Y: f32 = 8.;
/// Space between a menu's title, groups and separators.
pub const MENU_SECTION_GAP: f32 = 2.;
/// Space between two buttons of a group.
pub const MENU_BUTTON_GAP: f32 = 1.;
/// Rounding of a menu's corners.
pub const MENU_RADIUS: f32 = 12.;
/// How far a menu's shadow falls, and how soft it is.
pub const MENU_SHADOW_OFFSET: f32 = 6.;
pub const MENU_SHADOW_BLUR: f32 = 24.;
/// Height of a menu button.
pub const MENU_BUTTON_HEIGHT: f32 = 32.;
/// Space between a button's edges and its content, left and right; also
/// the margin of the title and of the separators.
pub const MENU_BUTTON_PADDING_X: f32 = 12.;
/// Rounding of a button's highlight.
pub const MENU_BUTTON_RADIUS: f32 = 6.;
/// Space between a button's label and its shortcut.
pub const MENU_SHORTCUT_GAP: f32 = 12.;
/// Size of a button's icon, and the space after it.
pub const MENU_ICON_SIZE: f32 = 16.;
pub const MENU_ICON_GAP: f32 = 10.;
/// Size of the hand drawn in a "Cmd+click" shortcut.
pub const MENU_SHORTCUT_ICON_SIZE: f32 = 15.;
/// Space above and below a menu's title.
pub const MENU_TITLE_PADDING_Y: f32 = 6.;
/// Text size and line height of everything in a menu.
pub const MENU_TEXT_SIZE: f32 = 12.;
pub const MENU_LINE_HEIGHT: f32 = 15.;
/// The search field at the top of a menu, and the space under it.
pub const MENU_SEARCH_HEIGHT: f32 = 32.;
pub const MENU_SEARCH_PADDING_X: f32 = 8.;
pub const MENU_SEARCH_RADIUS: f32 = 4.;
pub const MENU_SEARCH_TEXT_SIZE: f32 = 14.;
pub const MENU_SEARCH_LINE_HEIGHT: f32 = 16.;
pub const MENU_SEARCH_GAP: f32 = 6.;
/// The block menu's padding, the same on every side (the page menu's is
/// narrower left and right), and the left and right padding of its title.
pub const BLOCK_MENU_PADDING: f32 = 8.;
pub const BLOCK_MENU_TITLE_PADDING_X: f32 = 8.;
/// Space between a menu and the sub-menu opened beside it.
pub const SUBMENU_GAP: f32 = 4.;
/// Height of a menu's title (its text and padding).
pub const MENU_TITLE_HEIGHT: f32 = MENU_LINE_HEIGHT + 2. * MENU_TITLE_PADDING_Y;
/// Width of the search of pages (Cmd+K), and how far below the window's
/// top it opens.
pub const PAGE_PALETTE_WIDTH: f32 = 480.;
pub const PAGE_PALETTE_TOP: f32 = 96.;
/// The search palette's shadows: how far each falls, and how soft it is.
pub const PAGE_PALETTE_SHADOW_OFFSET: f32 = 24.;
pub const PAGE_PALETTE_SHADOW_BLUR: f32 = 64.;
pub const PAGE_PALETTE_CONTACT_SHADOW_OFFSET: f32 = 2.;
pub const PAGE_PALETTE_CONTACT_SHADOW_BLUR: f32 = 8.;
/// The search palette's field (Figma mock-up of 2026-11-25).
pub const PAGE_PALETTE_SEARCH_HEIGHT: f32 = 44.;
pub const PAGE_PALETTE_SEARCH_PADDING_X: f32 = 14.;
pub const PAGE_PALETTE_SEARCH_RADIUS: f32 = 12.;
pub const PAGE_PALETTE_SEARCH_BORDER: f32 = 1.5;
pub const PAGE_PALETTE_SEARCH_TEXT_SIZE: f32 = 18.;
pub const PAGE_PALETTE_SEARCH_LINE_HEIGHT: f32 = 22.;
/// Space around the search palette's content.
pub const PAGE_PALETTE_PADDING: f32 = 10.;
/// The chip of the search's filter, before the typed text.
pub const OMNISEARCH_CHIP_PADDING_X: f32 = 8.;
pub const OMNISEARCH_CHIP_PADDING_Y: f32 = 2.;
pub const OMNISEARCH_CHIP_RADIUS: f32 = 6.;
pub const OMNISEARCH_CHIP_GAP: f32 = 8.;
pub const OMNISEARCH_CHIP_TEXT_SIZE: f32 = 14.;
pub const OMNISEARCH_CHIP_LINE_HEIGHT: f32 = 18.;
pub const OMNISEARCH_CHIP_MAX_WIDTH: f32 = 200.;
/// A search result found by its content: padding above and below, space
/// between its title and its excerpt, and the excerpt's indent (under the
/// title, past the icon).
pub const OMNISEARCH_RESULT_PADDING_Y: f32 = 6.;
pub const OMNISEARCH_EXCERPT_GAP: f32 = 2.;
pub const OMNISEARCH_EXCERPT_INDENT: f32 = 24.;
/// Width of "Move to", opened from the page menu.
pub const MOVE_PALETTE_WIDTH: f32 = 300.;
/// The text menu (Figma "Text Edit Menu"), over selected text.
pub const TEXT_MENU_WIDTH: f32 = 190.;
pub const TEXT_MENU_PADDING: f32 = 12.;
/// Space between the block type button, the line under it and the grid.
pub const TEXT_MENU_GAP: f32 = 8.;
/// The grid of styles: two rows of five buttons.
pub const TEXT_MENU_GRID_COLUMNS: usize = 5;
pub const TEXT_MENU_GRID_ROW_HEIGHT: f32 = 40.;
pub const TEXT_MENU_GRID_ROW_GAP: f32 = 1.;
pub const TEXT_MENU_GRID_ICON_SIZE: f32 = 20.;
pub const TEXT_MENU_GRID_BUTTON_RADIUS: f32 = 8.;
/// The framed "A" of the color button.
pub const TEXT_MENU_COLOR_BOX_SIZE: f32 = 24.;
pub const TEXT_MENU_COLOR_BOX_RADIUS: f32 = 6.;
/// Space between the text menu and the selected text.
pub const TEXT_MENU_OFFSET: f32 = 8.;
/// Height of the whole text menu.
pub const TEXT_MENU_HEIGHT: f32 = 2. * TEXT_MENU_PADDING
    + MENU_BUTTON_HEIGHT
    + 2. * TEXT_MENU_GAP
    + 1.
    + 2. * TEXT_MENU_GRID_ROW_HEIGHT
    + TEXT_MENU_GRID_ROW_GAP;
/// How long a menu takes to fade in when it opens.
pub const MENU_FADE_IN_MS: u64 = 120;
/// How long a notification card stays before it goes by itself, if the
/// pointer never came on it.
pub const NOTIFICATION_CARD_SHOWN_FOR_MS: u64 = 30_000;
/// Space between a notification card and the window's bottom-right corner.
pub const NOTIFICATION_CARD_MARGIN: f32 = 20.;
/// The width of a notification card; a longer text wraps.
pub const NOTIFICATION_CARD_WIDTH: f32 = 300.;
/// Space kept between a menu and the window's edges.
pub const MENU_WINDOW_MARGIN: f32 = 8.;
/// How visible a button is when it can't be used yet. Not in the Figma
/// file: a proposal to validate.
pub const MENU_DISABLED_OPACITY: f32 = 0.4;

/// The ⋮⋮ handle's frame: white at 80 %.
pub fn drag_handle_background() -> Hsla {
    rgba(0xffffffcc).into()
}

/// The ⋮⋮ handle's dots: the text color at 24 %.
pub fn drag_handle_dots() -> Hsla {
    rgba(0x37352f3d).into()
}

/// The shadow under the ⋮⋮ handle, while the mouse is on it. Not in the
/// Figma file: a proposal to validate.
pub fn drag_handle_shadow() -> Hsla {
    rgba(0x0000001f).into()
}

/// Rounding of the ⋮⋮ handle's frame.
pub const DRAG_HANDLE_RADIUS: f32 = 4.;
/// The shadow under the ⋮⋮ handle while the mouse is on it.
pub const DRAG_HANDLE_SHADOW_OFFSET: f32 = 1.;
pub const DRAG_HANDLE_SHADOW_BLUR: f32 = 4.;

/// Width of the text cursor, and inside inline code (drawn in the code's
/// color there, a little wider, to show typing adds code).
pub const CARET_WIDTH: f32 = 2.;
pub const CARET_IN_CODE_WIDTH: f32 = 2.5;
/// The cursor's blink: solid this long after it moves or text is typed,
/// then on, a fade out, off, a fade in, again and again.
pub const CARET_SOLID_AFTER_ACTIVITY_MS: u64 = 500;
pub const CARET_BLINK_ON_MS: u64 = 450;
pub const CARET_BLINK_FADE_MS: u64 = 180;
pub const CARET_BLINK_OFF_MS: u64 = 300;
/// How long the cursor takes to glide to another block.
pub const CARET_GLIDE_MS: u64 = 110;
/// The flash of the block a search result leads to: how long each pulse
/// lasts, and how many there are.
pub const BLOCK_FLASH_PULSE_MS: u64 = 600;
pub const BLOCK_FLASH_PULSES: u64 = 2;

/// Size of the ⋮⋮ handle that drags a block, in the margin left of it,
/// centered on the block's first line whatever the block's length: as tall
/// as a line of text.
pub const DRAG_HANDLE_WIDTH: f32 = 20.;
pub const DRAG_HANDLE_HEIGHT: f32 = 24.;
/// Size of the handle's six dots (`icons/drag-handle.svg`, cropped to
/// them), drawn centered in it: dots 3 pixels wide, 6 apart across and
/// 7.5 down.
pub const DRAG_HANDLE_DOTS_WIDTH: f32 = 9.;
pub const DRAG_HANDLE_DOTS_HEIGHT: f32 = 18.;
/// Space between the ⋮⋮ handle and its block's text: more than the
/// selected block's highlight reaches (`BLOCK_SELECTION_PADDING_LEFT`), so
/// the handle never covers it.
pub const DRAG_HANDLE_GAP: f32 = 12.;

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
        // A toggle heading looks like the heading of its level.
        BlockKind::Heading1 | BlockKind::ToggleHeading1 { .. } => {
            (30., 39., FontWeight::SEMIBOLD, 28.)
        }
        BlockKind::Heading2 | BlockKind::ToggleHeading2 { .. } => {
            (24., 31., FontWeight::SEMIBOLD, 20.)
        }
        BlockKind::Heading3 | BlockKind::ToggleHeading3 { .. } => {
            (20., 26., FontWeight::SEMIBOLD, 14.)
        }
        BlockKind::Heading4 | BlockKind::ToggleHeading4 { .. } => {
            (17., 24., FontWeight::SEMIBOLD, 10.)
        }
        BlockKind::Paragraph
        | BlockKind::Bulleted
        | BlockKind::Numbered
        | BlockKind::Todo { .. }
        | BlockKind::Toggle { .. }
        | BlockKind::Quote
        | BlockKind::Callout
        | BlockKind::Divider
        | BlockKind::Page { .. }
        | BlockKind::DatabaseView { .. }
        | BlockKind::Image { .. }
        | BlockKind::File { .. } => (16., 24., FontWeight::NORMAL, 3.),
        BlockKind::Code | BlockKind::Equation => (14., 22., FontWeight::NORMAL, 6.),
    };
    BlockMetrics {
        font_size: px(font_size),
        line_height: px(line_height),
        weight,
        space_above: px(space_above),
    }
}

// --- Whiteboards (ADR 0025) ----------------------------------------------------

// A whiteboard lies on the app's own background: the same colour, grain
// and dots ([`DOT_PITCH`], [`background_dot`]), the dots following the
// board's zoom.

/// The board's dots stay between this spacing on screen, in pixels, and
/// twice it, whatever the zoom: zooming out, every other dot fades away;
/// zooming in, new dots fade in between. The screen keeps about the same
/// number of dots.
pub const WHITEBOARD_MIN_DOT_SPACING: f32 = 12.;
/// Over how many pixels of spacing above [`WHITEBOARD_MIN_DOT_SPACING`]
/// the dots in between fade in: at 100 % (18 pixels) they are all there.
pub const WHITEBOARD_DOT_FADE_SPAN: f32 = 6.;

/// Width of the zoom menu's slider, in the bottom-right corner of a board.
pub const WHITEBOARD_ZOOM_SLIDER_WIDTH: f32 = 120.;
/// Thickness of the slider's track.
pub const WHITEBOARD_ZOOM_TRACK_HEIGHT: f32 = 2.;
/// Diameter of the slider's knob.
pub const WHITEBOARD_ZOOM_KNOB_SIZE: f32 = 12.;
/// The slider snaps to 100 % when this close to it, as a share of its
/// track.
pub const WHITEBOARD_ZOOM_SNAP: f32 = 0.03;
/// How long the view takes to glide back to the board centre.
pub const WHITEBOARD_CENTRE_GLIDE_MILLIS: u64 = 280;
/// Size of the cross marking the board centre, on screen whatever the zoom.
pub const WHITEBOARD_CENTRE_CROSS_SIZE: f32 = 9.;

/// The zoom slider's track.
pub fn whiteboard_zoom_track() -> Hsla {
    border()
}

/// The cross marking the board centre: the accent, barely there.
pub fn whiteboard_centre_cross() -> Hsla {
    accent().opacity(0.35)
}

/// Closest and farthest zoom of a whiteboard.
pub const WHITEBOARD_ZOOM_RANGE: (f32, f32) = (0.1, 4.);
/// Size of a document's card on a whiteboard, in canvas units.
pub const WHITEBOARD_CARD_WIDTH: f32 = 240.;
pub const WHITEBOARD_CARD_HEIGHT: f32 = 56.;
/// Corner radius, padding and text size of a card at 100 %.
pub const WHITEBOARD_CARD_RADIUS: f32 = 10.;
pub const WHITEBOARD_CARD_PADDING: f32 = 14.;
pub const WHITEBOARD_CARD_TEXT_SIZE: f32 = 15.;
/// Where the canvas's origin sits on screen when a board opens for the
/// first time, from the canvas's top-left corner, in pixels: under the
/// top bar and the board's title.
pub const WHITEBOARD_FIRST_VIEW_MARGIN: f32 = 120.;
/// Where the board's title sits, from the top-left corner of the board.
pub const WHITEBOARD_TITLE_TOP: f32 = TOP_BAR_HEIGHT + 8.;
pub const WHITEBOARD_TITLE_LEFT: f32 = 18.;

/// A card's shadow, under it on the canvas.
pub fn whiteboard_card_shadow() -> Hsla {
    rgba(0x0f172a1f).into()
}

/// The outline of a card being dragged.
pub fn whiteboard_card_dragged_outline() -> Hsla {
    accent()
}

// --- Swipe arrow ----------------------------------------------------------------

/// Diameter of the round arrow that slides in from the page's edge while
/// two fingers swipe back or forward.
pub const SWIPE_ARROW_SIZE: f32 = 36.;
/// How far inside the page's edge the arrow ends, once the swipe has gone
/// far enough.
pub const SWIPE_ARROW_INSET: f32 = 16.;
/// Diameter of the swipe arrow once armed: a little bigger, as it turns
/// blue.
pub const SWIPE_ARROW_ARMED_SIZE: f32 = 40.;
/// How much further, in pixels, the arrow creeps past its armed place when
/// the fingers keep going (at most, as the fingers go very far).
pub const SWIPE_ARROW_OVERSHOOT: f32 = 16.;
/// Size of the chevron inside the swipe arrow.
pub const SWIPE_ARROW_ICON_SIZE: f32 = 18.;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_paper_is_the_ice_tint_of_the_design_reference() {
        assert_eq!(PaperColor::default(), PaperColor::Ice);
        assert_eq!(PaperColor::Ice.paper_hex(), 0xdfe8ea);
    }

    #[test]
    fn the_sheet_takes_the_papers_color_except_the_natural_one() {
        assert_eq!(app_background_hex(PaperColor::Ice), 0xdfe8ea);
        assert_eq!(
            app_background_hex(PaperColor::Sage),
            PaperColor::Sage.paper_hex()
        );
        assert_eq!(
            app_background_hex(PaperColor::Natural),
            NATURAL_APP_BACKGROUND
        );
    }

    #[test]
    fn the_natural_paper_has_no_tint() {
        assert_eq!(PaperColor::Natural.paper_hex(), NATURAL_PAPER);
    }

    #[test]
    fn every_paper_color_has_its_own_paper() {
        for (index, color) in PaperColor::ALL.iter().enumerate() {
            for other_color in &PaperColor::ALL[index + 1..] {
                assert_ne!(color.paper_hex(), other_color.paper_hex());
            }
        }
    }

    #[test]
    fn a_disabled_sidebar_icon_stays_visible_on_every_paper() {
        for paper_color in PaperColor::ALL {
            let paper = paper_color.paper_hex();
            let drawn = mix(paper, SIDEBAR_ICON, DISABLED_ICON_OPACITY);
            let channel_gap = [16, 8, 0]
                .into_iter()
                .map(|shift| ((paper >> shift) & 0xff).abs_diff((drawn >> shift) & 0xff))
                .max()
                .unwrap();
            assert!(
                channel_gap >= 24,
                "{} paper: the disabled icon is {channel_gap} away",
                paper_color.name()
            );
        }
    }

    #[test]
    fn mixing_moves_each_channel_toward_the_other_color() {
        assert_eq!(mix(0x000000, 0xffffff, 0.), 0x000000);
        assert_eq!(mix(0x000000, 0xffffff, 1.), 0xffffff);
        assert_eq!(mix(0x102030, 0x30a050, 0.5), 0x206040);
    }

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
