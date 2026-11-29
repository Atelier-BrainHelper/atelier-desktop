//! The hover trail: a row's hover highlight lights up at once, but fades
//! out over a few milliseconds after the mouse leaves it. Moving quickly
//! down a list of pages leaves a tiny trail of two or three fading
//! highlights behind the pointer, as a comet does.
//!
//! The trail only keeps times; the rows read how lit they are when drawn,
//! and the editor asks for frames while a highlight is still fading. It
//! works for any kind of row: the sidebar's pages, and the links to
//! sub-pages in a page.

use std::time::{Duration, Instant};

use crate::theme;

/// The rows that are lit, the one under the mouse and the fading ones.
#[derive(Debug)]
pub(super) struct HoverTrail<Row> {
    /// The row under the mouse, fully lit.
    hovered: Option<Row>,
    /// Rows the mouse left, with when it left them.
    fading: Vec<(Row, Instant)>,
}

impl<Row> Default for HoverTrail<Row> {
    fn default() -> Self {
        Self {
            hovered: None,
            fading: Vec::new(),
        }
    }
}

impl<Row: Copy + PartialEq> HoverTrail<Row> {
    /// The mouse entered (`is_hovered`) or left `row` at `now`.
    pub(super) fn hover(&mut self, row: Row, is_hovered: bool, now: Instant) {
        if is_hovered {
            self.fading.retain(|(fading_row, _)| *fading_row != row);
            if let Some(previous) = self.hovered.replace(row)
                && previous != row
            {
                self.fading.push((previous, now));
            }
        } else if self.hovered == Some(row) {
            self.hovered = None;
            self.fading.push((row, now));
        }
    }

    /// How lit `row` is at `now`: 1 under the mouse, then down to 0 as it
    /// fades.
    pub(super) fn amount(&self, row: Row, now: Instant) -> f32 {
        if self.hovered == Some(row) {
            return 1.;
        }
        self.fading
            .iter()
            .find(|(fading_row, _)| *fading_row == row)
            .map_or(0., |(_, left_at)| {
                fade_amount(now.saturating_duration_since(*left_at))
            })
    }

    /// Forgets the highlights that are gone, and says whether one is still
    /// fading (another frame is then needed).
    pub(super) fn advance(&mut self, now: Instant) -> bool {
        self.fading
            .retain(|(_, left_at)| now.saturating_duration_since(*left_at) < fade_duration());
        !self.fading.is_empty()
    }
}

fn fade_duration() -> Duration {
    Duration::from_millis(theme::HOVER_TRAIL_FADE_MS)
}

/// How lit a row still is `elapsed` after the mouse left it: fast at first,
/// then gently to nothing.
fn fade_amount(elapsed: Duration) -> f32 {
    let progress = (elapsed.as_secs_f32() / fade_duration().as_secs_f32()).clamp(0., 1.);
    (1. - progress).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, milliseconds: u64) -> Instant {
        start + Duration::from_millis(milliseconds)
    }

    #[test]
    fn a_row_lights_at_once_and_fades_after_the_mouse_leaves() {
        let start = Instant::now();
        let mut trail = HoverTrail::default();
        trail.hover(1, true, start);
        assert_eq!(trail.amount(1, start), 1.);
        trail.hover(1, false, after(start, 10));
        let half_way = after(start, 10 + theme::HOVER_TRAIL_FADE_MS / 2);
        let lit = trail.amount(1, half_way);
        assert!(lit > 0. && lit < 1., "{lit}");
        let gone = after(start, 10 + theme::HOVER_TRAIL_FADE_MS);
        assert_eq!(trail.amount(1, gone), 0.);
        assert!(!trail.advance(gone), "nothing left to animate");
    }

    #[test]
    fn a_quick_sweep_leaves_a_trail_that_fades_in_order() {
        let start = Instant::now();
        let mut trail = HoverTrail::default();
        // Rows 1 to 4, 20 ms each, entering the next before leaving.
        for (index, row) in [1, 2, 3, 4].into_iter().enumerate() {
            trail.hover(row, true, after(start, 20 * index as u64));
        }
        let now = after(start, 60);
        assert_eq!(trail.amount(4, now), 1.);
        assert!(trail.amount(3, now) > trail.amount(2, now));
        assert!(trail.amount(2, now) > trail.amount(1, now));
        assert!(trail.advance(now), "still fading");
    }

    #[test]
    fn coming_back_to_a_fading_row_lights_it_again() {
        let start = Instant::now();
        let mut trail = HoverTrail::default();
        trail.hover(1, true, start);
        trail.hover(1, false, after(start, 10));
        trail.hover(1, true, after(start, 20));
        assert_eq!(trail.amount(1, after(start, 500)), 1.);
    }

    #[gpui::test]
    fn a_link_to_a_sub_page_lights_on_hover_then_fades(cx: &mut gpui::TestAppContext) {
        use atelier_core::{Caret, Workspace};
        use gpui::{Modifiers, point, px};

        let mut workspace = Workspace::new();
        let parent = workspace.create_page("Parent");
        workspace.create_sub_page(parent, 1, "Child").unwrap();
        let (editor, cx) =
            crate::editor::test_support::open_editor_on(cx, workspace, parent, Caret::new(0, 0));
        cx.run_until_parked();
        let link = cx
            .debug_bounds("page-link-title-1")
            .expect("the link is drawn");
        let block_id = editor.read_with(cx, |editor, _| editor.page().blocks[1].id);
        let amount = |cx: &mut gpui::VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor
                    .page_link_hover_trail
                    .amount(block_id, Instant::now())
            })
        };
        cx.simulate_mouse_move(link.center(), None, Modifiers::none());
        assert_eq!(amount(cx), 1.);
        cx.simulate_mouse_move(
            link.center() + point(px(0.), px(300.)),
            None,
            Modifiers::none(),
        );
        let fading = amount(cx);
        assert!(fading > 0. && fading < 1., "{fading}");
    }
}
