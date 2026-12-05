//! The flash of a block: when a search result is opened, the block where
//! the query was found pulses twice in the accent colour, so the eye finds
//! it (ADR 0027).
//!
//! The flash starts at the first frame that draws the page (opening a page
//! may take a frame), brings the block into view if it is off screen, and
//! asks for frames only while it lasts. Its timing is a plain function of
//! time ([`flash_opacity`]), tested on its own.

use std::time::{Duration, Instant};

use atelier_core::BlockId;
use gpui::{Context, Window};

use super::Editor;
use crate::theme;

/// A block flashing, or about to.
#[derive(Clone, Copy, Debug)]
pub(super) struct BlockFlash {
    /// The block, by id: an edit above it doesn't move the flash.
    block: BlockId,
    /// When the flash started: the first frame that drew it.
    started: Option<Instant>,
    /// How strong the flash is in this frame, 0 to 1.
    opacity: f32,
}

/// How strong the flash is `elapsed` after it started: pulses of
/// [`theme::BLOCK_FLASH_PULSE_MS`], each rising from nothing to full and
/// back, [`theme::BLOCK_FLASH_PULSES`] times. `None` once it is over.
pub(super) fn flash_opacity(elapsed: Duration) -> Option<f32> {
    let pulse = theme::BLOCK_FLASH_PULSE_MS as f32;
    let elapsed_ms = elapsed.as_secs_f32() * 1000.;
    if elapsed_ms >= pulse * theme::BLOCK_FLASH_PULSES as f32 {
        return None;
    }
    let phase = (elapsed_ms % pulse) / pulse;
    Some((std::f32::consts::PI * phase).sin())
}

impl Editor {
    /// Makes `block` of the open page flash, from the next frame on.
    pub(super) fn flash_block(&mut self, block: BlockId, cx: &mut Context<Self>) {
        self.pane.block_flash = Some(BlockFlash {
            block,
            started: None,
            opacity: 0.,
        });
        cx.notify();
    }

    /// Called once per frame, after the block list is up to date: starts
    /// the flash (scrolling to its block if needed), moves it along, and
    /// asks for the next frame while it lasts.
    pub(super) fn advance_block_flash(&mut self, window: &mut Window) {
        let Some(flash) = self.pane.block_flash else {
            return;
        };
        let Some(block_index) = self
            .page()
            .blocks
            .iter()
            .position(|block| block.id == flash.block)
        else {
            // The block is gone, or another page is open.
            self.pane.block_flash = None;
            return;
        };
        let now = Instant::now();
        let started = flash.started.unwrap_or_else(|| {
            let visible = self.pane.block_list.viewport_bounds();
            let in_view = self
                .pane
                .block_list
                .bounds_for_item(block_index)
                .is_some_and(|bounds| {
                    bounds.bottom() > visible.top() && bounds.top() < visible.bottom()
                });
            if !in_view {
                self.pane.block_list.scroll_to_reveal_item(block_index);
            }
            now
        });
        match flash_opacity(now.saturating_duration_since(started)) {
            Some(opacity) => {
                self.pane.block_flash = Some(BlockFlash {
                    started: Some(started),
                    opacity,
                    ..flash
                });
                window.request_animation_frame();
            }
            None => self.pane.block_flash = None,
        }
    }

    /// How strong the flash of the block at `block_index` is in this
    /// frame, `None` when it isn't flashing.
    pub(super) fn block_flash_opacity(&self, block_index: usize) -> Option<f32> {
        let flash = self.pane.block_flash?;
        let block = self.page().blocks.get(block_index)?;
        (block.id == flash.block).then_some(flash.opacity)
    }

    /// The block flashing (or about to), for the tests.
    #[cfg(test)]
    pub(super) fn flashed_block(&self) -> Option<BlockId> {
        self.pane.block_flash.map(|flash| flash.block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn millis(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn the_flash_rises_and_falls_once_per_pulse_then_stops() {
        let pulse = theme::BLOCK_FLASH_PULSE_MS;
        assert_eq!(flash_opacity(millis(0)), Some(0.));
        let full = flash_opacity(millis(pulse / 2)).unwrap();
        assert!((full - 1.).abs() < 0.01, "full in the middle of a pulse");
        let second_full = flash_opacity(millis(pulse + pulse / 2)).unwrap();
        assert!((second_full - 1.).abs() < 0.01, "a second pulse");
        let quarter = flash_opacity(millis(pulse / 4)).unwrap();
        assert!(quarter > 0.5 && quarter < 0.9, "it rises softly");
        assert_eq!(
            flash_opacity(millis(pulse * theme::BLOCK_FLASH_PULSES)),
            None
        );
    }
}
