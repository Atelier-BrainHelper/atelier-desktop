//! Dragging pages in the sidebar's tree, to reorganize it.
//!
//! Pressing a row and moving the mouse drags the page, with its sub-pages.
//! Where it lands depends on the part of the row under the mouse:
//!
//! - the **top quarter**: before that page (a line shows it);
//! - the **middle**: inside it, as its last sub-page (the row lights up);
//!   staying there a moment unfolds a folded page;
//! - the **bottom quarter**: after it, or as its first sub-page when it is
//!   unfolded, since that is what is right under the line.
//!
//! A database takes no page inside it, so it only has a top and a bottom.
//! Releasing moves the page (one undo step); Escape cancels. What is allowed
//! is the core's rule (`Workspace::can_move_page`). Like the blocks' drag,
//! this uses plain mouse events: the drop place needs the rows' positions,
//! and the UI tests can drive it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use atelier_core::{BlockId, Caret, DocumentId, DocumentKind, EditKind, PagePlace};
use gpui::{
    AnyElement, Bounds, Context, MouseDownEvent, Pixels, Point, Task, anchored, deferred, div,
    point, prelude::*, px,
};

use super::{Editor, displayed_icon, displayed_title};
use crate::theme;

/// How far the mouse moves, in pixels, before a press becomes a drag.
const DRAG_START_DISTANCE: f32 = 4.;
/// The share of a row, at its top and at its bottom, that means "next to
/// it" rather than "inside it".
const ROW_EDGE_SHARE: f32 = 0.25;
/// How long the mouse stays on a folded page before it unfolds.
const UNFOLD_DELAY: Duration = Duration::from_millis(600);
/// Distance from the top or bottom of the list where a drag scrolls it.
const DRAG_SCROLL_EDGE: f32 = 32.;
/// Where the dragged page's label sits, from the pointer.
const DRAG_LABEL_OFFSET: f32 = 12.;

/// Where one row of the tree was drawn in the last frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct SidebarRowBounds {
    pub(super) page: DocumentId,
    pub(super) bounds: Bounds<Pixels>,
}

/// The rows of the last frame, top to bottom, filled while they are drawn.
pub(super) type SidebarRowsBounds = Rc<RefCell<Vec<SidebarRowBounds>>>;

/// A page being dragged in the sidebar.
pub(super) struct SidebarDrag {
    page: DocumentId,
    start_position: Point<Pixels>,
    /// Where the mouse is now.
    position: Point<Pixels>,
    /// Whether the mouse moved far enough: a drag, not a click.
    moved: bool,
    /// Where the page would land if released now.
    drop: Option<PagePlace>,
    /// Waits to unfold the page under the mouse. Dropping it cancels it.
    unfold_timer: Option<Task<()>>,
}

/// What a row shows about the current drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowDropMark {
    /// A line above the row.
    LineAbove,
    /// A line below the row.
    LineBelow,
    /// The page would go inside this row.
    Inside,
}

impl Editor {
    /// Mouse press on a row: gets ready to drag its page.
    pub(super) fn start_sidebar_drag(
        &mut self,
        page: DocumentId,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.sidebar_press_dragged = false;
        if event.modifiers.modified() {
            return;
        }
        self.sidebar_drag = Some(SidebarDrag {
            page,
            start_position: event.position,
            position: event.position,
            moved: false,
            drop: None,
            unfold_timer: None,
        });
        cx.notify();
    }

    /// Whether the press that just ended on a row was a drag. GPUI may
    /// deliver the row's click before the window's release, so a drag still
    /// going on counts.
    pub(super) fn press_became_sidebar_drag(&self) -> bool {
        self.sidebar_press_dragged || self.sidebar_drag.as_ref().is_some_and(|drag| drag.moved)
    }

    /// Whether a page is being dragged or about to be.
    pub(super) fn has_sidebar_drag(&self) -> bool {
        self.sidebar_drag.is_some()
    }

    /// The mouse moved with the button held: updates where the page would
    /// land, and scrolls near the list's edges.
    pub(super) fn update_sidebar_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.sidebar_drag else {
            return;
        };
        drag.position = position;
        let distance = position - drag.start_position;
        if distance.x.abs() > px(DRAG_START_DISTANCE) || distance.y.abs() > px(DRAG_START_DISTANCE)
        {
            drag.moved = true;
        }
        if !drag.moved {
            return;
        }
        let dragged_page = drag.page;
        let drop = self.sidebar_drop_at(dragged_page, position);
        let unfold_timer = self.unfold_timer_for(drop, cx);
        if let Some(drag) = &mut self.sidebar_drag
            && drag.drop != drop
        {
            drag.drop = drop;
            drag.unfold_timer = unfold_timer;
        }
        self.scroll_sidebar_near_edges(position.y);
        cx.notify();
    }

    /// The button was released: moves the page where the mark was. Returns
    /// `false` when no page was pressed.
    pub(super) fn finish_sidebar_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.sidebar_drag.take() else {
            return false;
        };
        // The click that ends a drag must not also open the page.
        self.sidebar_press_dragged = drag.moved;
        if let Some(place) = drag.drop {
            self.move_page_in_tree(drag.page, place, cx);
        }
        cx.notify();
        true
    }

    /// Escape during a drag: the page stays where it is. Returns `false`
    /// when no page was being dragged.
    pub(super) fn cancel_sidebar_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.sidebar_drag.take() else {
            return false;
        };
        self.sidebar_press_dragged = drag.moved;
        cx.notify();
        drag.moved
    }

    /// Moves a page as one undo step. A move can change the blocks of the
    /// open page (it may be the old or the new parent): the cursor then
    /// follows its block.
    fn move_page_in_tree(&mut self, page: DocumentId, place: PagePlace, cx: &mut Context<Self>) {
        let caret_block = self.page().blocks[self.caret.block].id;
        let blocks_before = self.open_page_block_ids();
        self.start_undo_step(EditKind::Other);
        if !self.workspace.move_page(page, place) {
            return;
        }
        if let PagePlace::Inside(new_parent) = place
            && !self.expanded_in_sidebar.contains(&new_parent)
        {
            self.toggle_in_sidebar(new_parent, cx);
        }
        let blocks_after = self.open_page_block_ids();
        if blocks_after != blocks_before {
            let caret = match blocks_after.iter().position(|&id| id == caret_block) {
                Some(block_index) => Caret::new(block_index, self.caret.offset),
                None => Caret::new(self.caret.block.min(blocks_after.len() - 1), 0),
            };
            self.set_caret(caret, cx);
        }
    }

    fn open_page_block_ids(&self) -> Vec<BlockId> {
        self.page().blocks.iter().map(|block| block.id).collect()
    }

    /// Where `dragged_page` would land with the mouse at `position`: `None`
    /// outside the sidebar, or where the core refuses it.
    fn sidebar_drop_at(
        &self,
        dragged_page: DocumentId,
        position: Point<Pixels>,
    ) -> Option<PagePlace> {
        let rows = self.sidebar_row_bounds.borrow();
        let first_row = rows.first()?;
        if position.x < first_row.bounds.left() || position.x > first_row.bounds.right() {
            return None;
        }
        let viewport = self.sidebar_scroll.bounds();
        let mouse_y = position.y.clamp(viewport.top(), viewport.bottom());
        let place = if mouse_y < first_row.bounds.top() {
            PagePlace::Before(first_row.page)
        } else {
            match rows.iter().find(|row| mouse_y < row.bounds.bottom()) {
                Some(row) => self.place_on_row(row, mouse_y),
                // Under the list: last of the top level.
                None => PagePlace::After(*self.workspace.root_documents().last()?),
            }
        };
        self.workspace
            .can_move_page(dragged_page, place)
            .then_some(place)
    }

    /// The place meant by the mouse at `mouse_y` over a row.
    fn place_on_row(&self, row: &SidebarRowBounds, mouse_y: Pixels) -> PagePlace {
        let info = self.workspace.info(row.page);
        let is_database = info.is_some_and(|info| info.kind == DocumentKind::Database);
        let share_down = (mouse_y - row.bounds.top()) / row.bounds.size.height;
        let edge_share = if is_database { 0.5 } else { ROW_EDGE_SHARE };
        if share_down < edge_share {
            return PagePlace::Before(row.page);
        }
        if share_down < 1. - edge_share {
            return PagePlace::Inside(row.page);
        }
        // Right under an unfolded page is its first sub-page.
        let first_shown_child = info
            .filter(|info| info.kind != DocumentKind::Database)
            .filter(|_| self.expanded_in_sidebar.contains(&row.page))
            .and_then(|info| info.children.first().copied());
        match first_shown_child {
            Some(first_child) => PagePlace::Before(first_child),
            None => PagePlace::After(row.page),
        }
    }

    /// A timer unfolding the page the mouse is on, when it has hidden
    /// sub-pages.
    fn unfold_timer_for(
        &self,
        drop: Option<PagePlace>,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let Some(PagePlace::Inside(target)) = drop else {
            return None;
        };
        let has_hidden_children = !self.expanded_in_sidebar.contains(&target)
            && self
                .workspace
                .info(target)
                .is_some_and(|info| !info.children.is_empty());
        has_hidden_children.then(|| {
            cx.spawn(async move |editor, cx| {
                cx.background_executor().timer(UNFOLD_DELAY).await;
                editor
                    .update(cx, |editor, cx| {
                        let still_there = editor
                            .sidebar_drag
                            .as_ref()
                            .is_some_and(|drag| drag.drop == Some(PagePlace::Inside(target)));
                        if still_there && !editor.expanded_in_sidebar.contains(&target) {
                            editor.toggle_in_sidebar(target, cx);
                        }
                    })
                    .ok();
            })
        })
    }

    /// During a drag, near the top or bottom of the list: scrolls it, faster
    /// closer to the edge.
    fn scroll_sidebar_near_edges(&self, mouse_y: Pixels) {
        let viewport = self.sidebar_scroll.bounds();
        let edge = px(DRAG_SCROLL_EDGE);
        let distance = if mouse_y < viewport.top() + edge {
            viewport.top() + edge - mouse_y
        } else if mouse_y > viewport.bottom() - edge {
            viewport.bottom() - edge - mouse_y
        } else {
            return;
        };
        let offset = self.sidebar_scroll.offset();
        let lowest_offset = -self.sidebar_scroll.max_offset().y;
        let new_y = (offset.y + distance / 4.).clamp(lowest_offset, px(0.));
        self.sidebar_scroll.set_offset(point(offset.x, new_y));
    }

    // --- Drawing ------------------------------------------------------------

    /// Whether this row's page is the one being dragged (it fades).
    pub(super) fn is_dragged_in_sidebar(&self, page: DocumentId) -> bool {
        self.sidebar_drag
            .as_ref()
            .is_some_and(|drag| drag.moved && drag.page == page)
    }

    /// What this row shows about where the dragged page would land.
    pub(super) fn sidebar_drop_mark(&self, page: DocumentId) -> Option<RowDropMark> {
        match self.sidebar_drag.as_ref()?.drop? {
            PagePlace::Before(target) if target == page => Some(RowDropMark::LineAbove),
            PagePlace::After(target) if target == page => Some(RowDropMark::LineBelow),
            PagePlace::Inside(target) if target == page => Some(RowDropMark::Inside),
            _ => None,
        }
    }

    /// The dragged page's icon and title, following the pointer.
    pub(super) fn render_sidebar_drag_label(&self) -> Option<AnyElement> {
        let drag = self.sidebar_drag.as_ref().filter(|drag| drag.moved)?;
        let info = self.workspace.info(drag.page);
        let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
        let offset = px(DRAG_LABEL_OFFSET);
        Some(
            deferred(
                anchored()
                    .position(drag.position + point(offset, offset))
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .max_w(px(theme::SIDEBAR_DRAG_LABEL_WIDTH))
                            .h(px(theme::SIDEBAR_ROW_HEIGHT))
                            .px(px(10.))
                            .rounded(px(6.))
                            .bg(theme::surface())
                            .border_1()
                            .border_color(theme::border())
                            .shadow_lg()
                            .opacity(0.92)
                            .text_size(px(14.))
                            .text_color(theme::text())
                            .child(displayed_icon(info))
                            .child(div().truncate().child(title)),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{PageIcon, Workspace};
    use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    const IN_THE_TOP: f32 = 0.1;
    const IN_THE_MIDDLE: f32 = 0.5;
    const IN_THE_BOTTOM: f32 = 0.9;

    /// Top-level pages a, b (with b1 and b2) and c, opened on a.
    fn tree(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext, [DocumentId; 5]) {
        let mut workspace = Workspace::new();
        let a = workspace.create_page("a");
        let b = workspace.create_page("b");
        let c = workspace.create_page("c");
        let b1 = workspace.create_sub_page(b, 1, "b1").unwrap();
        let b2 = workspace.create_sub_page(b, 1, "b2").unwrap();
        workspace.edit_page(a, |page| page.icon = Some(PageIcon::emoji("🅰️")));
        let (editor, cx) = open_editor_on(cx, workspace, a, Caret::new(1, 0));
        (editor, cx, [a, b, c, b1, b2])
    }

    fn point_on_row(
        editor: &Entity<Editor>,
        page: DocumentId,
        share_down: f32,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let rows = editor.sidebar_row_bounds.borrow();
            let row = rows
                .iter()
                .find(|row| row.page == page)
                .expect("row is drawn");
            point(
                row.bounds.center().x,
                row.bounds.top() + row.bounds.size.height * share_down,
            )
        })
    }

    fn drag(
        editor: &Entity<Editor>,
        page: DocumentId,
        target: DocumentId,
        share_down: f32,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        let start = point_on_row(editor, page, IN_THE_MIDDLE, cx);
        let end = point_on_row(editor, target, share_down, cx);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        end
    }

    fn drag_and_drop(
        editor: &Entity<Editor>,
        page: DocumentId,
        target: DocumentId,
        share_down: f32,
        cx: &mut VisualTestContext,
    ) {
        let end = drag(editor, page, target, share_down, cx);
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    /// Shows a page's sub-pages at once, without the animation (which
    /// follows the real clock).
    fn unfold(editor: &Entity<Editor>, page: DocumentId, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            editor.expanded_in_sidebar.insert(page);
            cx.notify();
        });
        cx.run_until_parked();
    }

    fn roots(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| editor.workspace.root_documents().to_vec())
    }

    fn children(
        editor: &Entity<Editor>,
        page: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| {
            editor.workspace.info(page).unwrap().children.clone()
        })
    }

    #[gpui::test]
    fn the_top_of_a_row_puts_the_page_before_it(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, ..]) = tree(cx);
        drag_and_drop(&editor, c, a, IN_THE_TOP, cx);
        assert_eq!(roots(&editor, cx), [c, a, b]);
    }

    #[gpui::test]
    fn the_bottom_of_a_row_puts_the_page_after_it(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, ..]) = tree(cx);
        drag_and_drop(&editor, a, b, IN_THE_BOTTOM, cx);
        assert_eq!(roots(&editor, cx), [b, a, c]);
    }

    #[gpui::test]
    fn the_middle_of_a_row_puts_the_page_inside_and_unfolds_it(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, ..]) = tree(cx);
        drag_and_drop(&editor, c, a, IN_THE_MIDDLE, cx);
        assert_eq!(roots(&editor, cx), [a, b]);
        assert_eq!(children(&editor, a, cx), [c]);
        editor.read_with(cx, |editor, _| {
            assert!(editor.expanded_in_sidebar.contains(&a));
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn one_undo_puts_a_dragged_page_back(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, ..]) = tree(cx);
        drag_and_drop(&editor, c, a, IN_THE_MIDDLE, cx);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(roots(&editor, cx), [a, b, c]);
        assert_eq!(children(&editor, a, cx), []);
    }

    #[gpui::test]
    fn right_under_an_unfolded_page_is_its_first_sub_page(cx: &mut TestAppContext) {
        let (editor, cx, [_, b, c, b1, b2]) = tree(cx);
        unfold(&editor, b, cx);
        drag_and_drop(&editor, c, b, IN_THE_BOTTOM, cx);
        assert_eq!(children(&editor, b, cx), [c, b1, b2]);
    }

    #[gpui::test]
    fn a_page_is_not_dropped_into_its_own_sub_page(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, b1, b2]) = tree(cx);
        unfold(&editor, b, cx);
        let end = drag(&editor, b, b1, IN_THE_MIDDLE, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.sidebar_drag.as_ref().unwrap().drop, None, "no mark");
        });
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        assert_eq!(roots(&editor, cx), [a, b, c]);
        assert_eq!(children(&editor, b, cx), [b1, b2]);
    }

    #[gpui::test]
    fn a_click_on_a_row_still_opens_its_page(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, ..]) = tree(cx);
        let on_c = point_on_row(&editor, c, IN_THE_MIDDLE, cx);
        cx.simulate_click(on_c, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_page(), c);
            assert!(editor.sidebar_drag.is_none());
        });
        assert_eq!(roots(&editor, cx), [a, b, c]);
    }

    #[gpui::test]
    fn a_drag_ending_on_its_own_row_does_not_open_the_page(cx: &mut TestAppContext) {
        let (editor, cx, [a, _, c, ..]) = tree(cx);
        let on_c = point_on_row(&editor, c, IN_THE_MIDDLE, cx);
        cx.simulate_mouse_down(on_c, MouseButton::Left, Modifiers::none());
        let moved = on_c + point(px(10.), px(0.));
        cx.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_page(), a);
        });
    }

    #[gpui::test]
    fn escape_cancels_a_drag(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, ..]) = tree(cx);
        let end = drag(&editor, c, a, IN_THE_TOP, cx);
        cx.simulate_keystrokes("escape");
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        assert_eq!(roots(&editor, cx), [a, b, c]);
    }

    #[gpui::test]
    fn staying_on_a_folded_page_unfolds_it(cx: &mut TestAppContext) {
        let (editor, cx, [_, b, c, ..]) = tree(cx);
        let end = drag(&editor, c, b, IN_THE_MIDDLE, cx);
        editor.read_with(cx, |editor, _| {
            assert!(!editor.expanded_in_sidebar.contains(&b));
        });
        cx.executor().advance_clock(UNFOLD_DELAY);
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.expanded_in_sidebar.contains(&b));
        });
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn the_cursor_follows_its_block_when_a_sub_page_leaves_the_open_page(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let parent = workspace.create_page("parent");
        let other = workspace.create_page("other");
        let sub_page = workspace.create_sub_page(parent, 1, "sub").unwrap();
        workspace.edit_page(parent, |page| {
            page.blocks.push(atelier_core::Block::new(
                atelier_core::BlockKind::Paragraph,
                "after",
            ));
        });
        let (editor, cx) = open_editor_on(cx, workspace, parent, Caret::new(2, 3));
        unfold(&editor, parent, cx);
        drag_and_drop(&editor, sub_page, other, IN_THE_MIDDLE, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.caret, Caret::new(1, 3));
            assert_eq!(editor.page().blocks[1].text, "after");
        });
    }
}
