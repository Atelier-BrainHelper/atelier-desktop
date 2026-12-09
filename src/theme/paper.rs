//! The materials (ADR 0015, ADR 0044): the textured sheet under
//! everything, and the Paper, what floats over the page (the floating
//! sidebar, menus). Their colours are tokens of the palette; this module
//! holds how they are drawn: opacity, blur, grain, sheen, shadow.
//!
//! GPUI can't blur what is under an element, so the Paper redraws the
//! page's text under it as soft smudges, then covers them with its tint, a
//! light sheen and a fine grain (see `editor/material.rs`).

/// How much the Paper covers what is under it, in light mode.
pub const PAPER_OPACITY_LIGHT: f32 = 0.72;
/// How much the Paper covers what is under it, in dark mode.
pub const PAPER_OPACITY_DARK: f32 = 0.78;
/// How much a menu's tracing paper covers what is under it (light mode):
/// nearly opaque, so what lies under it only shows as a pale shadow.
pub const TRACING_PAPER_OPACITY: f32 = 0.92;
/// How long a gallery or board card takes to lift under the pointer, or
/// to settle back, in milliseconds.
pub const CARD_LIFT_MS: u64 = 150;
/// How far a lifted card rises.
pub const CARD_LIFT_HEIGHT: f32 = 3.;
/// How far a lifted card's colour moves from a menu's neutral surface
/// toward the Paper's tint: a hint of colour under the pointer.
pub const CARD_LIFTED_TINT: f32 = 0.45;
/// A lifted card's shadow: how far it falls, and how soft it is. Smaller
/// than the overlay shadow, so it stays inside the gap between cards
/// (wider, the neighbouring cards would cut it off).
pub const CARD_SHADOW_OFFSET: f32 = 2.;
pub const CARD_SHADOW_BLUR: f32 = 8.;
/// The one shadow of the app, under what floats: how far it falls, and
/// how soft it is.
pub const OVERLAY_SHADOW_OFFSET: f32 = 6.;
pub const OVERLAY_SHADOW_BLUR: f32 = 24.;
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
/// How strongly the veil over the side panel's cover is blurred while
/// the panel is resized, as the Gaussian's standard deviation in pixels
/// of the cover's tiny copy: a very strong blur, saying the image is still
/// there, waiting for its new width.
pub const COVER_VEIL_BLUR_SIGMA: f32 = 7.;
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
