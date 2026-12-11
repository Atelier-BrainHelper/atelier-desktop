//! Dragging pages in the sidebar's tree, to reorganise it, or out of it,
//! onto the open document.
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
//! Over the "Favourites" list, the page doesn't move: it becomes a
//! favourite where the line shows (see `favourites`). A row of that list,
//! dragged, only moves among the favourites.
//! Out of the sidebar, the page can land in the open page, on the open
//! whiteboard or in the open database (see `document_drop`). Releasing
//! moves the page (one undo step); Escape cancels. What is allowed is the
//! core's rule (`Workspace::can_move_page` and its siblings). Like the
//! blocks' drag, this uses plain mouse events: the drop place needs the
//! rows' positions, and the UI tests can drive it.

use std::cell::RefCell;
use std::rc::Rc;

use atelier_core::{DocumentId, DocumentKind, PagePlace};
use gpui::{Bounds, Context, MouseDownEvent, Pixels, Point, point, px};

use super::Editor;
use super::document_drop::DocumentDrop;

/// How far the mouse moves, in pixels, before a press becomes a drag.
const DRAG_START_DISTANCE: f32 = 4.;
/// The share of a row, at its top and at its bottom, that means "next to
/// it" rather than "inside it".
pub(super) const ROW_EDGE_SHARE: f32 = 0.25;
/// Distance from the top or bottom of the list where a drag scrolls it.
const DRAG_SCROLL_EDGE: f32 = 32.;

/// Where one row of the tree was drawn in the last frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct SidebarRowBounds {
    pub(super) page: DocumentId,
    pub(super) bounds: Bounds<Pixels>,
}

/// The rows of the last frame, top to bottom, filled while they are drawn.
pub(super) type SidebarRowsBounds = Rc<RefCell<Vec<SidebarRowBounds>>>;

/// Where documents carried over the sidebar would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SidebarPlace {
    /// In the tree of the "Documents" list: the documents move there.
    Tree(PagePlace),
    /// In the "Favourites" list, before the favourite at this index (at
    /// the end past the last one): the documents stay where they are and
    /// become favourites.
    Favourites(usize),
}

impl SidebarPlace {
    /// The place in the tree, `None` among the favourites.
    pub(super) fn tree_place(self) -> Option<PagePlace> {
        match self {
            Self::Tree(place) => Some(place),
            Self::Favourites(_) => None,
        }
    }

    /// The index among the favourites, `None` in the tree.
    pub(super) fn favourites_index(self) -> Option<usize> {
        match self {
            Self::Favourites(index) => Some(index),
            Self::Tree(_) => None,
        }
    }
}

/// A page being dragged from the sidebar.
pub(super) struct SidebarDrag {
    page: DocumentId,
    /// Whether the page was pressed in the "Favourites" list: it then only
    /// moves among the favourites.
    from_favourites: bool,
    start_position: Point<Pixels>,
    /// Where the mouse is now.
    position: Point<Pixels>,
    /// Whether the mouse moved far enough: a drag, not a click.
    moved: bool,
    /// Whether the mouse is over the sidebar.
    over_sidebar: bool,
    /// Where the page would land if released now.
    drop: Option<DocumentDrop>,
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
        self.start_sidebar_drag_from(page, false, event, cx);
    }

    /// Mouse press on a row of the "Favourites" list: gets ready to move
    /// that favourite among the others.
    pub(super) fn start_favourite_drag(
        &mut self,
        page: DocumentId,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.start_sidebar_drag_from(page, true, event, cx);
    }

    /// Mouse press on a row, in the tree or among the favourites.
    fn start_sidebar_drag_from(
        &mut self,
        page: DocumentId,
        from_favourites: bool,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.sidebar_press_dragged = false;
        // The tree's order is the workspace's: it stays put when read-only.
        if event.modifiers.modified() || self.is_read_only() {
            return;
        }
        self.sidebar_drag = Some(SidebarDrag {
            page,
            from_favourites,
            start_position: event.position,
            position: event.position,
            moved: false,
            over_sidebar: true,
            drop: None,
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

    /// Whether a page of the tree is pressed or dragged with the mouse over
    /// the sidebar: the floating sidebar stays open meanwhile. Out of it,
    /// over the open document, it may close and leave the whole page in
    /// sight.
    pub(super) fn sidebar_drag_is_over_sidebar(&self) -> bool {
        self.sidebar_drag
            .as_ref()
            .is_some_and(|drag| drag.over_sidebar)
    }

    /// The mouse moved with the button held: updates where the page would
    /// land, and scrolls near the edges of the list or of the page.
    pub(super) fn update_sidebar_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let over_sidebar = self.pointer_is_on_sidebar(position);
        let Some(drag) = &mut self.sidebar_drag else {
            return;
        };
        drag.position = position;
        drag.over_sidebar = over_sidebar;
        let distance = position - drag.start_position;
        if distance.x.abs() > px(DRAG_START_DISTANCE) || distance.y.abs() > px(DRAG_START_DISTANCE)
        {
            drag.moved = true;
        }
        if !drag.moved {
            return;
        }
        let dragged_page = drag.page;
        let drop = if drag.from_favourites {
            // A favourite only moves among the favourites.
            over_sidebar
                .then(|| self.favourites_drop_at(position))
                .flatten()
                .map(DocumentDrop::Favourites)
        } else if over_sidebar {
            self.sidebar_place_at(&[dragged_page], position)
                .map(DocumentDrop::from)
        } else {
            self.open_document_drop_at(dragged_page, position)
        };
        if let Some(drag) = &mut self.sidebar_drag {
            crate::haptics::tick_on_new_drop_target(
                &drag.drop.map(DocumentDrop::feedback_target),
                &drop.map(DocumentDrop::feedback_target),
                cx,
            );
            drag.drop = drop;
        }
        self.follow_tree_place(self.sidebar_drag_tree_place(), cx);
        if over_sidebar {
            self.scroll_sidebar_near_edges(position.y);
        }
        cx.notify();
    }

    /// Whether a page dragged from the tree is over an ordinary page,
    /// having moved.
    pub(super) fn is_dragging_tree_page_over_page(&self) -> bool {
        self.sidebar_drag.as_ref().is_some_and(|drag| drag.moved)
            && !self.sidebar_drag_is_over_sidebar()
            && !self.shows_whiteboard()
            && !self.page().is_database()
    }

    /// The button was released: moves the page where the mark was. Returns
    /// `false` when no page was pressed.
    pub(super) fn finish_sidebar_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.sidebar_drag.take() else {
            return false;
        };
        self.pending_unfold = None;
        // The click that ends a drag must not also open the page.
        self.sidebar_press_dragged = drag.moved;
        if let Some(drop) = drag.drop {
            self.drop_document(drag.page, drop, cx);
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
        self.pending_unfold = None;
        self.sidebar_press_dragged = drag.moved;
        cx.notify();
        drag.moved
    }

    /// Moves a page as one undo step, and unfolds a new parent.
    pub(super) fn move_page_in_tree(
        &mut self,
        page: DocumentId,
        place: PagePlace,
        cx: &mut Context<Self>,
    ) {
        self.move_documents_in_tree(&[page], place, cx);
    }

    /// Moves `documents`, side by side in this order, as one undo step (all
    /// or nothing, see `Workspace::move_pages`), and unfolds a new parent.
    pub(super) fn move_documents_in_tree(
        &mut self,
        documents: &[DocumentId],
        place: PagePlace,
        cx: &mut Context<Self>,
    ) {
        if documents.is_empty() {
            return;
        }
        if documents.iter().any(|&page| self.refuses_for_import(page)) {
            return cx.notify();
        }
        let moved = self.change_page_tree(|workspace| workspace.move_pages(documents, place), cx);
        if moved
            && let PagePlace::Inside(new_parent) = place
            && !self.expanded_in_sidebar.contains(&new_parent)
        {
            self.toggle_in_sidebar(new_parent, cx);
        }
    }

    /// Where `dragged_pages` would land in the sidebar with the mouse at
    /// `position`: among the favourites over their list, else in the tree
    /// (see [`Editor::sidebar_drop_at`]).
    pub(super) fn sidebar_place_at(
        &self,
        dragged_pages: &[DocumentId],
        position: Point<Pixels>,
    ) -> Option<SidebarPlace> {
        if let Some(index) = self.favourites_drop_at(position) {
            return Some(SidebarPlace::Favourites(index));
        }
        self.sidebar_drop_at(dragged_pages, position)
            .map(SidebarPlace::Tree)
    }

    /// Drops `documents` at `place` in the sidebar: moves them in the tree
    /// (one undo step), or makes them favourites there.
    pub(super) fn drop_documents_in_sidebar(
        &mut self,
        documents: &[DocumentId],
        place: SidebarPlace,
        cx: &mut Context<Self>,
    ) {
        match place {
            SidebarPlace::Tree(place) => self.move_documents_in_tree(documents, place, cx),
            SidebarPlace::Favourites(index) => self.add_to_favourites_at(documents, index, cx),
        }
    }

    /// Where `dragged_pages` would land in the tree with the mouse at
    /// `position`: `None` outside the rows, or where the core refuses one
    /// of them.
    pub(super) fn sidebar_drop_at(
        &self,
        dragged_pages: &[DocumentId],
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
            .can_move_pages(dragged_pages, place)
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

    /// During a drag, near the top or bottom of the list: scrolls it, faster
    /// closer to the edge.
    pub(super) fn scroll_sidebar_near_edges(&self, mouse_y: Pixels) {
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

    /// The page dragged from the tree, once the mouse moved.
    pub(super) fn sidebar_carried_document(&self) -> Option<DocumentId> {
        self.sidebar_drag
            .as_ref()
            .filter(|drag| drag.moved)
            .map(|drag| drag.page)
    }

    /// Where the page dragged from the tree would land, if released now.
    pub(super) fn sidebar_drag_drop(&self) -> Option<DocumentDrop> {
        self.sidebar_drag.as_ref()?.drop
    }

    /// Where the page dragged from the tree would land in the tree.
    pub(super) fn sidebar_drag_tree_place(&self) -> Option<PagePlace> {
        match self.sidebar_drag_drop()? {
            DocumentDrop::Tree(place) => Some(place),
            _ => None,
        }
    }

    /// The page dragged from the tree and the pointer, for its label.
    pub(super) fn sidebar_drag_label_place(&self) -> Option<(Vec<DocumentId>, Point<Pixels>)> {
        let drag = self.sidebar_drag.as_ref().filter(|drag| drag.moved)?;
        Some((vec![drag.page], drag.position))
    }

    // --- Drawing ------------------------------------------------------------

    /// Whether this row's page is the one carried (it fades).
    pub(super) fn is_dragged_in_sidebar(&self, page: DocumentId) -> bool {
        self.carried_documents().contains(&page)
    }

    /// What this row shows about where the carried document would land.
    pub(super) fn sidebar_drop_mark(&self, page: DocumentId) -> Option<RowDropMark> {
        match self.tree_drop_place()? {
            PagePlace::Before(target) if target == page => Some(RowDropMark::LineAbove),
            PagePlace::After(target) if target == page => Some(RowDropMark::LineBelow),
            PagePlace::Inside(target) if target == page => Some(RowDropMark::Inside),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{PageIcon, Workspace};
    use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::document_drop::UNFOLD_DELAY;
    use crate::editor::test_support::open_editor_on;
    use atelier_core::Caret;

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
    fn pages_are_reordered_in_the_floating_sidebar_too(cx: &mut TestAppContext) {
        let (editor, cx, [a, b, c, ..]) = tree(cx);
        editor.update(cx, |editor, cx| {
            editor.sidebar_motion = super::super::sidebar_motion::SidebarMotion::floating_at_rest();
            cx.notify();
        });
        cx.run_until_parked();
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
            assert_eq!(editor.history.current_document(), c);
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
            assert_eq!(editor.history.current_document(), a);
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
            assert_eq!(editor.pane.caret, Caret::new(1, 3));
            assert_eq!(editor.page().blocks[1].text, "after");
        });
    }
}
