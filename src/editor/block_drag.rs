//! Dragging blocks by their handle (ADR 0010, step 3).
//!
//! Hovering a block shows a ⋮⋮ handle in the margin, left of it. Pressing it
//! selects the block (or keeps the current selection, if the block is part
//! of it); moving the mouse with the button held drags the selected blocks:
//! a blue line shows where they will land, and how deep, and the dragged
//! blocks fade. Releasing moves them there (one undo step); Escape cancels.
//!
//! - **Where**: the row under the mouse, above it in its upper half, below
//!   it in its lower half (below a closed toggle means after its hidden
//!   children).
//! - **How deep**: moving the mouse right or left by one indentation step
//!   nests the blocks one level deeper or shallower, within what the core
//!   allows there (`Page::depths_for_drag`: like Tab, only list items and
//!   toggles become the child of the block above): the line shows the depth
//!   the blocks will really get.
//! - Near the top or bottom edge of the page, the page scrolls.
//! - Page blocks dragged without other blocks (sub-pages, sub-databases or
//!   sub-whiteboards, one or several) can leave the page for the sidebar's
//!   tree, to be moved there (see `document_drop`). Dropped on the middle
//!   of another page block of the page, they go inside its document, as on
//!   a row of the tree: that block lights up.
//!
//! The drag uses plain mouse events (like the text selection), not GPUI's
//! drag and drop: the drop place needs the rows' positions anyway, and this
//! way the UI tests drive it with simulated mouse events.

use std::ops::Range;

use atelier_core::{BlockKind, BlockPlace, DocumentId, EditKind, PagePlace};
use gpui::{Context, MouseDownEvent, Pixels, Point, Window, px};

use super::Editor;
use super::document_drop::DocumentDrop;
use super::sidebar_drag::{ROW_EDGE_SHARE, SidebarPlace};
use crate::theme;

/// How far the mouse may move, in pixels, between pressing and releasing
/// the handle for it to still be a click (which opens the block menu).
const CLICK_TOLERANCE: f32 = 4.;

/// Distance from the top or bottom edge of the page where a drag scrolls.
const DRAG_SCROLL_EDGE: f32 = 48.;

/// The blocks being dragged, and where they would land now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BlockDrag {
    /// The dragged blocks, with their children (indexes before the move).
    pub(super) group: Range<usize>,
    /// The depth of the group's shallowest block before the move.
    group_depth: usize,
    /// Where the mouse was pressed: moving right or left from there changes
    /// the depth.
    start_x: Pixels,
    /// Where the mouse was pressed, in the window: a release without
    /// moving away is a click, which opens the block menu there.
    start_position: Point<Pixels>,
    /// Whether the mouse moved more than a few pixels since: a drag, not a
    /// click.
    moved: bool,
    /// Where the blocks would land if released now, with a depth the tree
    /// allows; `None` before the mouse moves, over their own place, or
    /// over the sidebar.
    pub(super) drop: Option<BlockPlace>,
    /// The documents of the dragged page blocks, in the page's order, when
    /// the group holds only page blocks: they can go to the sidebar's tree
    /// or into another page block. Empty for any other group.
    documents: Vec<DocumentId>,
    /// The document of the page block the mouse is over the middle of,
    /// when the dragged documents can go inside it: the drop is then
    /// there, not between blocks.
    into_document: Option<DocumentId>,
    /// Where the mouse is now.
    position: Point<Pixels>,
    /// Whether the mouse is over the sidebar with a document: the drop is
    /// then in the tree.
    over_sidebar: bool,
    /// Where the documents would land in the sidebar, over it: in the
    /// tree or among the favourites.
    tree_drop: Option<SidebarPlace>,
}

/// Where a block drag would land, as the haptic feedback follows it: a
/// place in the page, in the sidebar's tree, or inside a page block's
/// document. At most one of them is set at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BlockDropTarget {
    Page(BlockPlace),
    Sidebar(SidebarPlace),
    IntoDocument(DocumentId),
}

impl BlockDropTarget {
    /// The target among a drag's three possible ones, or `None` when the
    /// blocks would land nowhere (no line drawn).
    fn new(
        drop: Option<BlockPlace>,
        tree_drop: Option<SidebarPlace>,
        into_document: Option<DocumentId>,
    ) -> Option<Self> {
        drop.map(Self::Page)
            .or(tree_drop.map(Self::Sidebar))
            .or(into_document.map(Self::IntoDocument))
    }
}

impl BlockDrag {
    /// Where the blocks would land now (see [`BlockDropTarget`]).
    fn drop_target(&self) -> Option<BlockDropTarget> {
        BlockDropTarget::new(self.drop, self.tree_drop, self.into_document)
    }
}

impl Editor {
    /// Mouse press on a block's handle: selects the block, unless it is
    /// already selected, and gets ready to drag the selection.
    pub(super) fn start_block_drag(
        &mut self,
        block_index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        window.focus(&self.focus_handle, cx);
        let already_selected = self
            .selected_group()
            .is_some_and(|group| group.contains(&block_index));
        if !already_selected {
            self.select_blocks(block_index, block_index, cx);
        }
        let Some(group) = self.selected_group() else {
            return;
        };
        let group_depth = self.page().blocks[group.clone()]
            .iter()
            .map(|block| block.depth)
            .min()
            .unwrap_or(0);
        // Only a group of page blocks can leave the page: text has no
        // place in the tree.
        let documents: Vec<DocumentId> = self.page().blocks[group.clone()]
            .iter()
            .map(|block| block.kind.linked_page())
            .collect::<Option<_>>()
            .unwrap_or_default();
        self.pane.block_drag = Some(BlockDrag {
            group,
            group_depth,
            start_x: event.position.x,
            start_position: event.position,
            moved: false,
            drop: None,
            documents,
            into_document: None,
            position: event.position,
            over_sidebar: false,
            tree_drop: None,
        });
        cx.notify();
    }

    /// The mouse moved with the button held during a drag: updates where
    /// the blocks would land, and scrolls near the edges. Page blocks
    /// dragged over the sidebar would land in the tree instead, and over
    /// the middle of another page block, inside its document.
    pub(super) fn update_block_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.pane.block_drag else {
            return;
        };
        let to_tree = !drag.documents.is_empty() && self.pointer_is_on_sidebar(position);
        let into_document = if to_tree {
            None
        } else {
            self.page_block_to_go_into(drag, position)
        };
        let (drop, tree_drop) = if to_tree {
            (None, self.sidebar_place_at(&drag.documents, position))
        } else if into_document.is_some() {
            (None, None)
        } else {
            (self.drop_place_at(drag, position), None)
        };
        if let Some(drag) = &mut self.pane.block_drag {
            let distance = position - drag.start_position;
            if distance.x.abs() > px(CLICK_TOLERANCE) || distance.y.abs() > px(CLICK_TOLERANCE) {
                drag.moved = true;
            }
            let over_sidebar = to_tree;
            crate::haptics::tick_on_new_drop_target(
                &drag.drop_target(),
                &BlockDropTarget::new(drop, tree_drop, into_document),
                cx,
            );
            if drag.drop != drop
                || drag.tree_drop != tree_drop
                || drag.into_document != into_document
                || drag.over_sidebar != over_sidebar
                || over_sidebar
            {
                cx.notify();
            }
            drag.drop = drop;
            drag.tree_drop = tree_drop;
            drag.into_document = into_document;
            drag.over_sidebar = over_sidebar;
            drag.position = position;
        }
        self.follow_tree_place(tree_drop.and_then(SidebarPlace::tree_place), cx);
        if to_tree {
            self.scroll_sidebar_near_edges(position.y);
        } else {
            self.scroll_near_edges(position.y, cx);
        }
    }

    /// The mouse button was released: moves the dragged blocks where the
    /// line was, and keeps them selected. Returns `false` when no drag was
    /// going on.
    pub(super) fn finish_block_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.pane.block_drag.take() else {
            return false;
        };
        self.pending_unfold = None;
        if drag.over_sidebar {
            // Over the sidebar, the page blocks go to the tree, or stay.
            if let Some(place) = drag.tree_drop {
                self.drop_documents_in_sidebar(&drag.documents, place, cx);
            }
        } else if let Some(target) = drag.into_document {
            self.move_documents_in_tree(&drag.documents, PagePlace::Inside(target), cx);
        } else if let Some(place) = drag.drop {
            self.start_undo_step(EditKind::Other);
            if let Some(moved) = self.edit_page(|page| page.move_blocks(drag.group, place)) {
                self.select_blocks(moved.start, moved.end - 1, cx);
            }
        } else if !drag.moved {
            // A click on the handle, not a drag: the block menu.
            self.open_block_menu(drag.start_position, cx);
        }
        cx.notify();
        true
    }

    /// Escape during a drag: the blocks stay where they are (and selected).
    /// Returns `false` when no drag was going on.
    pub(super) fn cancel_block_drag(&mut self, cx: &mut Context<Self>) -> bool {
        if self.pane.block_drag.take().is_none() {
            return false;
        }
        self.pending_unfold = None;
        cx.notify();
        true
    }

    /// The document of the page block whose middle the mouse is over, when
    /// the dragged page blocks can all go inside it (see
    /// `Workspace::can_move_pages`). The top and bottom quarters of the
    /// row still drop between blocks, as on a row of the tree.
    fn page_block_to_go_into(
        &self,
        drag: &BlockDrag,
        position: Point<Pixels>,
    ) -> Option<DocumentId> {
        if drag.documents.is_empty() {
            return None;
        }
        let page = self.page();
        let (index, bounds) = (1..page.blocks.len())
            .filter(|index| {
                !self
                    .pane
                    .hidden_blocks
                    .get(*index)
                    .copied()
                    .unwrap_or(false)
            })
            .filter_map(|index| Some((index, self.pane.block_list.bounds_for_item(index)?)))
            .find(|(_, bounds)| bounds.top() <= position.y && position.y < bounds.bottom())?;
        if drag.group.contains(&index) {
            return None;
        }
        let target = page.blocks[index].kind.linked_page()?;
        let share_down = (position.y - bounds.top()) / bounds.size.height;
        if !(ROW_EDGE_SHARE..1. - ROW_EDGE_SHARE).contains(&share_down) {
            return None;
        }
        self.workspace
            .can_move_pages(&drag.documents, PagePlace::Inside(target))
            .then_some(target)
    }

    /// Whether the block at `block_index` is the page block that the
    /// dragged page blocks would go inside (it lights up).
    pub(super) fn is_page_block_drop_target(&self, block_index: usize) -> bool {
        let Some(target) = self
            .pane
            .block_drag
            .as_ref()
            .and_then(|drag| drag.into_document)
        else {
            return false;
        };
        self.page().blocks[block_index].kind.linked_page() == Some(target)
    }

    /// Where the dragged group would land with the mouse at `position`:
    /// above or below the row under it, at the depth that the horizontal
    /// distance from the start asks for, brought within what the tree
    /// allows. `None` over the group's own place at its own depth (nothing
    /// would change), or where it can't go.
    fn drop_place_at(&self, drag: &BlockDrag, position: Point<Pixels>) -> Option<BlockPlace> {
        let page = self.page();
        let before = self.drop_index_at(position)?;

        let steps = ((position.x - drag.start_x) / px(theme::INDENT_WIDTH)).round() as isize;
        let wished_depth = (drag.group_depth as isize + steps).max(0) as usize;
        let allowed = page.depths_for_drag(&drag.group, before)?;
        let depth = wished_depth.clamp(*allowed.start(), *allowed.end());

        let stays_in_place = before == drag.group.start || before == drag.group.end;
        if stays_in_place && depth == drag.group_depth {
            return None;
        }
        Some(BlockPlace { before, depth })
    }

    /// The index of the block that something dropped with the mouse at
    /// `position` would go above: the row under the mouse, above it in its
    /// upper half, below it in its lower half (below a closed toggle is
    /// after its hidden children). Never above the title; `None` when no
    /// row is drawn.
    pub(super) fn drop_index_at(&self, position: Point<Pixels>) -> Option<usize> {
        let page = self.page();
        let block_count = page.blocks.len();
        // The visible row under the mouse, and whether the mouse is in its
        // upper half. Rows off screen have no bounds and are skipped.
        let mut target: Option<(usize, bool)> = None;
        for index in 0..block_count {
            if self.pane.hidden_blocks.get(index).copied().unwrap_or(false) {
                continue;
            }
            let Some(bounds) = self.pane.block_list.bounds_for_item(index) else {
                continue;
            };
            if position.y < bounds.top() {
                target = target.or(Some((index, true)));
                break;
            }
            if position.y < bounds.bottom() {
                target = Some((index, position.y < bounds.center().y));
                break;
            }
            // Below this row: after it, unless a lower row is under the mouse.
            target = Some((index, false));
        }
        let before = match target? {
            // Nothing goes above the title.
            (0, _) => 1,
            (index, true) => index,
            // Below a closed toggle is after its hidden children.
            (index, false) if page.blocks[index].kind.is_closed_toggle() => page.subtree_end(index),
            (index, false) => index + 1,
        };
        Some(before)
    }

    /// During a drag, near the top or bottom edge of the page: scrolls it,
    /// faster closer to the edge.
    pub(super) fn scroll_near_edges(&mut self, mouse_y: Pixels, cx: &mut Context<Self>) {
        let viewport = self.pane.block_list.viewport_bounds();
        let edge = px(DRAG_SCROLL_EDGE);
        let distance = if mouse_y < viewport.top() + edge {
            -(viewport.top() + edge - mouse_y)
        } else if mouse_y > viewport.bottom() - edge {
            mouse_y - (viewport.bottom() - edge)
        } else {
            return;
        };
        self.pane.block_list.scroll_by(distance / 2.);
        cx.notify();
    }

    /// Whether a block has a drag handle: every block of an ordinary page
    /// but the title (a database page holds only its title), unless the
    /// workspace can only be read.
    pub(super) fn has_drag_handle(&self, block_index: usize) -> bool {
        !self.is_read_only()
            && block_index > 0
            && !self.page().is_database()
            && self.page().blocks[block_index].kind != BlockKind::Title
    }

    /// Whether a block is being dragged (it fades).
    pub(super) fn is_dragged(&self, block_index: usize) -> bool {
        self.pane.block_drag.as_ref().is_some_and(|drag| {
            (drag.drop.is_some() || drag.over_sidebar || drag.into_document.is_some())
                && drag.group.contains(&block_index)
        })
    }

    /// The drop line to draw at the top of a list item (before the block at
    /// `item_index`, or at the end when it is the item after the last
    /// block): its depth, `None` when the line isn't there. It shows where
    /// dragged blocks, or a page dragged from the tree, would land.
    pub(super) fn drop_line_depth(&self, item_index: usize) -> Option<usize> {
        let drop = match self.sidebar_drag_drop() {
            Some(DocumentDrop::Page(place)) => place,
            _ => self.pane.block_drag.as_ref()?.drop?,
        };
        (drop.before == item_index).then_some(drop.depth)
    }

    /// The page blocks' documents carried toward the tree, once the mouse
    /// moved; empty for a group that can't leave the page.
    pub(super) fn block_drag_documents(&self) -> Vec<DocumentId> {
        self.pane
            .block_drag
            .as_ref()
            .filter(|drag| drag.moved)
            .map(|drag| drag.documents.clone())
            .unwrap_or_default()
    }

    /// Where the dragged page blocks' documents would land in the tree.
    pub(super) fn block_drag_tree_place(&self) -> Option<PagePlace> {
        self.pane.block_drag.as_ref()?.tree_drop?.tree_place()
    }

    /// Where the dragged page blocks' documents would land among the
    /// favourites.
    pub(super) fn block_drag_favourites_index(&self) -> Option<usize> {
        self.pane.block_drag.as_ref()?.tree_drop?.favourites_index()
    }

    /// Over the sidebar, the dragged page blocks' documents and the
    /// pointer, for their label.
    pub(super) fn block_drag_label_place(&self) -> Option<(Vec<DocumentId>, Point<Pixels>)> {
        let drag = self
            .pane
            .block_drag
            .as_ref()
            .filter(|drag| drag.over_sidebar)?;
        (!drag.documents.is_empty()).then(|| (drag.documents.clone(), drag.position))
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, BlockPlace, Caret};
    use gpui::{
        Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
    };

    use crate::editor::test_support::{handle_of_block, open_editor, outline, point_in_row};
    use crate::haptics::{HapticFeedback, HapticRecorder};
    use crate::theme::INDENT_WIDTH;

    const TITLE: BlockKind = BlockKind::Title;
    const TEXT: BlockKind = BlockKind::Paragraph;

    /// T / a / a1 (in a) / b / c
    const PAGE: &[(BlockKind, &str, usize)] = &[
        (TITLE, "T", 0),
        (TEXT, "a", 0),
        (TEXT, "a1", 1),
        (TEXT, "b", 0),
        (TEXT, "c", 0),
    ];

    const UPPER_HALF: f32 = 0.25;
    const LOWER_HALF: f32 = 0.75;

    fn press(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    }

    fn move_to(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    }

    fn release(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    }

    fn line(text: &str, depth: usize) -> (String, usize) {
        (text.to_string(), depth)
    }

    #[gpui::test]
    fn a_handle_keeps_its_size_at_the_top_of_a_long_block(cx: &mut TestAppContext) {
        let page = [
            (TITLE, "T", 0),
            (TEXT, "one line", 0),
            (TEXT, "first\nsecond\nthird\nfourth", 0),
        ];
        let (_, cx) = open_editor(cx, &page, Caret::new(2, 0));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        let short = cx.debug_bounds("drag-handle-1").expect("drawn");
        let long = cx.debug_bounds("drag-handle-2").expect("drawn");
        let highlight = cx.debug_bounds("block-highlight-2").expect("selected");
        let height = gpui::px(crate::theme::DRAG_HANDLE_HEIGHT);
        assert_eq!(short.size.height, height);
        assert_eq!(long.size.height, height, "the same size");
        assert_eq!(long.top(), highlight.top(), "at the top of the block");
        assert!(long.bottom() < highlight.bottom());
    }

    #[gpui::test]
    fn a_handles_dots_are_centered_in_it(cx: &mut TestAppContext) {
        let (_, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.run_until_parked();
        let handle = cx.debug_bounds("drag-handle-3").expect("b has a handle");
        let dots = cx.debug_bounds("drag-handle-dots-3").expect("drawn");
        assert_eq!(dots.center(), handle.center());
        assert_eq!(
            dots.size.height,
            gpui::px(crate::theme::DRAG_HANDLE_DOTS_HEIGHT)
        );
    }

    #[gpui::test]
    fn pressing_a_handle_selects_its_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let handle = handle_of_block(&editor, 1, cx);
        press(handle, cx);
        release(handle, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..3), "\"a\" with its child");
            assert_eq!(editor.pane.block_drag, None);
        });
    }

    #[gpui::test]
    fn the_trackpad_ticks_once_each_time_the_drop_line_moves(cx: &mut TestAppContext) {
        let haptics = HapticRecorder::install(cx);
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let handle = handle_of_block(&editor, 1, cx);
        press(handle, cx);
        let below_c = point_in_row(&editor, 4, LOWER_HALF, handle, 0., cx);
        move_to(below_c, cx);
        assert_eq!(haptics.played(), [HapticFeedback::Alignment]);

        move_to(below_c + point(px(0.), px(2.)), cx);
        assert_eq!(haptics.played().len(), 1, "the line stays: no tick");

        let above_c = point_in_row(&editor, 4, UPPER_HALF, handle, 0., cx);
        move_to(above_c, cx);
        assert_eq!(haptics.played().len(), 2, "a new place: one more tick");

        let own_place = point_in_row(&editor, 3, UPPER_HALF, handle, 0., cx);
        move_to(own_place, cx);
        assert_eq!(haptics.played().len(), 2, "no line over its own place");

        release(own_place, cx);
        assert_eq!(haptics.played().len(), 2, "dropping plays nothing more");
    }

    #[gpui::test]
    fn dragging_a_block_below_another_moves_it_with_its_children(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let before = outline(&editor, cx);
        let handle = handle_of_block(&editor, 1, cx);
        press(handle, cx);
        let below_c = point_in_row(&editor, 4, LOWER_HALF, handle, 0., cx);
        move_to(below_c, cx);
        release(below_c, cx);
        assert_eq!(
            outline(&editor, cx),
            [
                line("T", 0),
                line("b", 0),
                line("c", 0),
                line("a", 0),
                line("a1", 1)
            ]
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.selected_group(),
                Some(3..5),
                "the moved blocks stay selected"
            );
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(outline(&editor, cx), before, "one undo step");
    }

    #[gpui::test]
    fn moving_right_while_dragging_nests_the_block_one_level(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let handle = handle_of_block(&editor, 4, cx);
        press(handle, cx);
        // Above "b", one indentation step to the right: under "a", next to "a1".
        let above_b = point_in_row(&editor, 3, UPPER_HALF, handle, INDENT_WIDTH, cx);
        move_to(above_b, cx);
        editor.read_with(cx, |editor, _| {
            let drop = editor.pane.block_drag.as_ref().and_then(|drag| drag.drop);
            assert_eq!(
                drop,
                Some(BlockPlace {
                    before: 3,
                    depth: 1
                }),
                "the line shows it"
            );
        });
        release(above_b, cx);
        assert_eq!(
            outline(&editor, cx),
            [
                line("T", 0),
                line("a", 0),
                line("a1", 1),
                line("c", 1),
                line("b", 0)
            ]
        );
    }

    #[gpui::test]
    fn a_dragged_paragraph_never_becomes_the_child_of_the_block_above(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let handle = handle_of_block(&editor, 4, cx);
        press(handle, cx);
        let far_right = point_in_row(&editor, 3, UPPER_HALF, handle, INDENT_WIDTH * 6., cx);
        move_to(far_right, cx);
        release(far_right, cx);
        assert_eq!(
            outline(&editor, cx)[3],
            line("c", 1),
            "beside \"a1\", not inside it (like Tab)"
        );
    }

    #[gpui::test]
    fn a_dragged_bullet_goes_at_most_one_level_under_the_block_above(cx: &mut TestAppContext) {
        let bullets = &[
            (TITLE, "T", 0),
            (TEXT, "a", 0),
            (TEXT, "a1", 1),
            (TEXT, "b", 0),
            (BlockKind::Bulleted, "c", 0),
        ];
        let (editor, cx) = open_editor(cx, bullets, Caret::new(1, 0));
        let handle = handle_of_block(&editor, 4, cx);
        press(handle, cx);
        let far_right = point_in_row(&editor, 3, UPPER_HALF, handle, INDENT_WIDTH * 6., cx);
        move_to(far_right, cx);
        release(far_right, cx);
        assert_eq!(outline(&editor, cx)[3], line("c", 2), "a child of \"a1\"");
    }

    #[gpui::test]
    fn escape_cancels_a_drag(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let before = outline(&editor, cx);
        let handle = handle_of_block(&editor, 1, cx);
        press(handle, cx);
        let below_c = point_in_row(&editor, 4, LOWER_HALF, handle, 0., cx);
        move_to(below_c, cx);
        cx.simulate_keystrokes("escape");
        release(below_c, cx);
        assert_eq!(outline(&editor, cx), before);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..3))
        });
    }

    #[gpui::test]
    fn dropping_a_block_on_its_own_place_changes_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let before = outline(&editor, cx);
        let handle = handle_of_block(&editor, 3, cx);
        press(handle, cx);
        let on_itself = point_in_row(&editor, 3, UPPER_HALF, handle, 0., cx);
        move_to(on_itself, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.pane.block_drag.as_ref().and_then(|drag| drag.drop),
                None,
                "no line"
            );
        });
        release(on_itself, cx);
        assert_eq!(outline(&editor, cx), before);
    }

    #[gpui::test]
    fn dragging_a_selected_block_moves_the_whole_selection(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("shift-down");
        let handle = handle_of_block(&editor, 4, cx);
        press(handle, cx);
        let above_a = point_in_row(&editor, 1, UPPER_HALF, handle, 0., cx);
        move_to(above_a, cx);
        release(above_a, cx);
        assert_eq!(
            outline(&editor, cx),
            [
                line("T", 0),
                line("b", 0),
                line("c", 0),
                line("a", 0),
                line("a1", 1)
            ]
        );
    }

    #[gpui::test]
    fn dropping_on_the_title_puts_the_blocks_first(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let handle = handle_of_block(&editor, 4, cx);
        press(handle, cx);
        let on_title = point_in_row(&editor, 0, LOWER_HALF, handle, 0., cx);
        move_to(on_title, cx);
        release(on_title, cx);
        assert_eq!(outline(&editor, cx)[1], line("c", 0));
    }
}
