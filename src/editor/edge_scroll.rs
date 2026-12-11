//! Scrolling a page by itself while a gesture is held near its top or
//! bottom edge: a text selection, a selection across blocks, the selection
//! rectangle, a dragged block or a page dragged from the tree.

use std::time::Duration;

use gpui::{Context, Pixels, Point, Task, px};

use super::Editor;

/// Distance from the top or bottom edge of the page where a gesture scrolls.
const EDGE_SCROLL_ZONE: f32 = 48.;
/// How far the mouse must be from where it was pressed before the page
/// scrolls: a click near an edge, with a shaky hand, is not a gesture.
const EDGE_SCROLL_START_DISTANCE: f32 = 4.;
/// Time between two steps of the scrolling: about 60 per second, whatever
/// the screen's refresh rate.
const EDGE_SCROLL_STEP: Duration = Duration::from_millis(16);

/// The scrolling in progress, while a gesture is held near an edge.
pub(super) struct EdgeScroll {
    /// Where the mouse was last seen: it may not move again.
    pointer: Point<Pixels>,
    /// Takes the steps. Dropping it stops the scrolling.
    _steps: Task<()>,
}

impl Editor {
    /// How far the page scrolls at each step with the mouse at `mouse_y`:
    /// negative upward, faster closer to the edge or beyond it, `None` away
    /// from both edges.
    fn edge_scroll_distance(&self, mouse_y: Pixels) -> Option<Pixels> {
        let viewport = self.pane.block_list.viewport_bounds();
        let zone = px(EDGE_SCROLL_ZONE);
        let past_the_zone = if mouse_y < viewport.top() + zone {
            mouse_y - (viewport.top() + zone)
        } else if mouse_y > viewport.bottom() - zone {
            mouse_y - (viewport.bottom() - zone)
        } else {
            return None;
        };
        Some(past_the_zone / 2.)
    }

    /// Whether a gesture that scrolls the page is going on. A press that
    /// has neither selected nor dragged anything yet is not one.
    fn has_scrolling_gesture(&self) -> bool {
        let selects_text = self.pane.is_selecting
            && (self.pane.block_selection.is_some() || !self.selected_range().is_empty());
        selects_text
            || self.pane.marquee.is_some()
            || self.is_dragging_blocks_over_page()
            || self.is_dragging_tree_page_over_page()
    }

    /// The mouse moved with the button held: starts the scrolling when a
    /// gesture reaches an edge, and stops it when it leaves.
    pub(super) fn follow_edge_scroll(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let moved = pointer - self.press_position;
        if f32::from(moved.x).hypot(f32::from(moved.y)) < EDGE_SCROLL_START_DISTANCE
            || !self.has_scrolling_gesture()
            || self.edge_scroll_distance(pointer.y).is_none()
        {
            self.stop_edge_scroll();
            return;
        }
        if let Some(edge_scroll) = &mut self.edge_scroll {
            edge_scroll.pointer = pointer;
            return;
        }
        let steps = cx.spawn(async move |editor, cx| {
            loop {
                cx.background_executor().timer(EDGE_SCROLL_STEP).await;
                let goes_on = editor.update(cx, |editor, cx| editor.step_edge_scroll(cx));
                if !matches!(goes_on, Ok(true)) {
                    break;
                }
            }
        });
        self.edge_scroll = Some(EdgeScroll {
            pointer,
            _steps: steps,
        });
    }

    /// Ends the scrolling, if any.
    pub(super) fn stop_edge_scroll(&mut self) {
        self.edge_scroll = None;
    }

    /// One step: the gesture takes in what the last step brought into view,
    /// then the page scrolls further. Returns `false` once it is over.
    fn step_edge_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pointer) = self.edge_scroll.as_ref().map(|scroll| scroll.pointer) else {
            return false;
        };
        let distance = self
            .has_scrolling_gesture()
            .then(|| self.edge_scroll_distance(pointer.y))
            .flatten();
        let Some(distance) = distance else {
            self.stop_edge_scroll();
            return false;
        };
        if self.pane.marquee.is_some() {
            self.update_marquee(pointer, cx);
        } else if self.pane.is_selecting {
            self.extend_text_selection(pointer, cx);
        } else if self.pane.block_drag.is_some() {
            self.update_block_drag(pointer, cx);
        } else {
            self.update_sidebar_drag(pointer, cx);
        }
        self.pane.block_list.scroll_by(distance);
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use atelier_core::{BlockKind, Caret, Workspace};
    use gpui::{
        Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
    };

    use crate::editor::Editor;
    use crate::editor::test_support::{
        handle_of_block, margin_point, open_editor, open_editor_on, point_in_block,
    };

    /// A page far taller than the test window.
    fn open_long_page(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
        let mut page = vec![(BlockKind::Title, "T", 0)];
        page.extend(std::iter::repeat_n((BlockKind::Paragraph, "line", 0), 200));
        open_editor(cx, &page, Caret::new(1, 0))
    }

    /// Lets time pass, frame after frame, with the mouse not moving.
    fn hold_still(frames: usize, cx: &mut VisualTestContext) {
        for _ in 0..frames {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.run_until_parked();
        }
    }

    /// The first block drawn in the page.
    fn first_shown_block(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
        editor.read_with(cx, |editor, _| {
            editor.pane.block_list.logical_scroll_top().item_ix
        })
    }

    /// A point just inside the bottom (or top) edge of the page, below (or
    /// above) `at`.
    fn near_edge(
        editor: &Entity<Editor>,
        at: Point<Pixels>,
        bottom: bool,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        editor.read_with(cx, |editor, _| {
            let viewport = editor.pane.block_list.viewport_bounds();
            let y = if bottom {
                viewport.bottom() - px(4.)
            } else {
                viewport.top() + px(4.)
            };
            point(at.x, y)
        })
    }

    fn press_and_move(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    }

    fn release(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn a_selection_held_at_the_bottom_edge_scrolls_and_extends(cx: &mut TestAppContext) {
        let (editor, cx) = open_long_page(cx);
        let start = point_in_block(&editor, 1, 0., cx);
        let edge = near_edge(&editor, start, true, cx);
        press_and_move(start, edge, cx);
        let selected_at_first = editor.read_with(cx, |editor, _| editor.selected_group());
        let selected_at_first = selected_at_first.expect("blocks are selected");
        hold_still(40, cx);
        assert!(first_shown_block(&editor, cx) > 5, "the page scrolled");
        editor.read_with(cx, |editor, _| {
            let selected = editor.selected_group().expect("still selected");
            assert_eq!(selected.start, 1, "the start doesn't move");
            assert!(selected.end > selected_at_first.end + 5, "it follows");
        });
    }

    #[gpui::test]
    fn releasing_the_button_stops_the_scrolling(cx: &mut TestAppContext) {
        let (editor, cx) = open_long_page(cx);
        let start = point_in_block(&editor, 1, 0., cx);
        let edge = near_edge(&editor, start, true, cx);
        press_and_move(start, edge, cx);
        hold_still(20, cx);
        release(edge, cx);
        let left_at = first_shown_block(&editor, cx);
        assert!(left_at > 0, "the page scrolled");
        hold_still(20, cx);
        assert_eq!(first_shown_block(&editor, cx), left_at);
    }

    #[gpui::test]
    fn a_selection_held_at_the_top_edge_scrolls_up(cx: &mut TestAppContext) {
        let (editor, cx) = open_long_page(cx);
        cx.run_until_parked();
        editor.update(cx, |editor, cx| {
            editor.pane.block_list.scroll_by(px(1500.));
            cx.notify();
        });
        cx.run_until_parked();
        let top_before = first_shown_block(&editor, cx);
        let start = point_in_block(&editor, top_before + 8, 0., cx);
        let edge = near_edge(&editor, start, false, cx);
        press_and_move(start, edge, cx);
        hold_still(30, cx);
        assert!(first_shown_block(&editor, cx) + 5 < top_before);
        editor.read_with(cx, |editor, _| {
            let selected = editor.selected_group().expect("blocks are selected");
            assert_eq!(selected.end, top_before + 9, "the start doesn't move");
            assert!(selected.start < top_before);
        });
    }

    #[gpui::test]
    fn a_click_near_the_edge_does_not_scroll(cx: &mut TestAppContext) {
        let (editor, cx) = open_long_page(cx);
        let start = point_in_block(&editor, 1, 0., cx);
        let edge = near_edge(&editor, start, true, cx);
        cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            point(edge.x + px(1.), edge.y),
            MouseButton::Left,
            Modifiers::none(),
        );
        hold_still(20, cx);
        assert_eq!(first_shown_block(&editor, cx), 0);
    }

    #[gpui::test]
    fn the_rectangle_keeps_the_blocks_scrolled_out_of_view(cx: &mut TestAppContext) {
        let (editor, cx) = open_long_page(cx);
        let start = margin_point(&editor, 2, 0.5, cx);
        let edge = near_edge(&editor, start, true, cx);
        press_and_move(start, edge, cx);
        hold_still(60, cx);
        assert!(first_shown_block(&editor, cx) > 5, "block 2 is out of view");
        editor.read_with(cx, |editor, _| {
            let selected = editor.selected_group().expect("blocks are selected");
            assert_eq!(selected.start, 2, "the rectangle starts where it did");
            assert!(selected.end > 20);
        });
        release(edge, cx);
        editor.read_with(cx, |editor, _| assert_eq!(editor.pane.marquee, None));
    }

    #[gpui::test]
    fn a_dragged_block_held_at_the_edge_scrolls_the_page(cx: &mut TestAppContext) {
        let (editor, cx) = open_long_page(cx);
        let handle = handle_of_block(&editor, 1, cx);
        let edge = near_edge(&editor, handle, true, cx);
        press_and_move(handle, edge, cx);
        hold_still(30, cx);
        assert!(first_shown_block(&editor, cx) > 5);
    }

    #[gpui::test]
    fn a_page_dragged_from_the_tree_scrolls_the_page_at_its_edge(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let long_page = workspace.create_page("long");
        let carried = workspace.create_page("carried");
        workspace.edit_page(long_page, |page| {
            let line = atelier_core::Block::new(BlockKind::Paragraph, "line");
            page.blocks.extend(std::iter::repeat_n(line, 200));
        });
        let (editor, cx) = open_editor_on(cx, workspace, long_page, Caret::new(1, 0));
        let beside_text = point_in_block(&editor, 1, 0., cx);
        let row = editor.read_with(cx, |editor, _| {
            let rows = editor.sidebar_row_bounds.borrow();
            let row = rows.iter().find(|row| row.page == carried);
            row.expect("the row is drawn").bounds.center()
        });
        let edge = near_edge(&editor, beside_text, true, cx);
        press_and_move(row, edge, cx);
        hold_still(30, cx);
        assert!(first_shown_block(&editor, cx) > 5);
    }
}
