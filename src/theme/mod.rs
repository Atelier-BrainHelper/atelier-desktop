//! Design tokens: every colour and size the interface uses. No other file
//! hardcodes one, so the app keeps one look, in every tint and in both
//! light and dark mode.
//!
//! **Colours** (ADR 0044) are not constants: they form a [`Palette`]
//! computed from the tint the user picks ([`Tint`]), the mode (light or
//! dark, from the [`Appearance`] setting and the system) and fixed rules
//! written in OKLCH. The interface reads the palette in use with
//! [`palette()`]:
//!
//! ```ignore
//! let palette = theme::palette(cx);
//! div().bg(palette.page).text_color(palette.text)
//! ```
//!
//! **Sizes** are constants, grouped by the part of the app they shape.
//!
//! The modules, from the bottom up:
//!
//! - `colour`: OKLCH to `Hsla`, mixing, contrast;
//! - `tint`, `tint_choice` and `appearance`: what the user picks;
//! - `palette`: the tokens and the rules of each mode;
//! - `active`: the palette in use, as GPUI global state;
//! - `paper`: how the materials (the sheet, the Paper) are drawn;
//! - `fonts`, `layout`, `blocks`, `menus`, `whiteboard`: the sizes.

mod active;
mod appearance;
mod blocks;
mod colour;
mod fonts;
mod layout;
mod menus;
mod palette;
mod paper;
mod tint;
mod tint_choice;
mod whiteboard;

pub use active::{
    appearance, follow_system_appearance, install, palette, set_appearance, set_system_accent,
    set_tint, system_tint, tint_choice,
};
pub use appearance::Appearance;
pub use blocks::*;
pub use fonts::*;
pub use layout::*;
pub use menus::*;
pub use palette::Palette;
pub use paper::*;
pub use tint::Tint;
pub use tint_choice::TintChoice;
pub use whiteboard::*;
