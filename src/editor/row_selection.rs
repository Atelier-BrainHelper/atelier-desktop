//! Selecting and moving the rows of a database's table.
//!
//! - **Selecting**: the box left of a row selects it (it shows when the
//!   mouse is over the row, and stays while rows are selected); the box of
//!   the header selects every row, or none. The view tabs then give way to
//!   "N selected" and "Delete", which moves the selected pages to the trash
//!   (one undo step). Escape clears the selection.
//! - **Moving**: the ⋮⋮ handle left of the box drags the row, or every
//!   selected row when it is one of them, to another place in the manual
//!   order (`Database::move_rows`, one undo step). A line shows where they
//!   would land; Escape cancels. Like the sidebar's drag, this uses plain
//!   mouse events: the drop place needs the rows' positions, recorded while
//!   they are drawn, and the UI tests can drive it.
//!
//! Selected and dragged rows always belong to one database: selecting a row
//! of another table clears the selection first.

use std::cell::RefCell;
use std::rc::Rc;

use atelier_core::{DocumentId, EditKind};
use gpui::{
    AnyElement, Bounds, Context, MouseDownEvent, Pixels, Point, anchored, deferred, div, point,
    prelude::*, px,
};

use super::{Editor, displayed_title};
use crate::theme;

/// How far the mouse moves, in pixels, before a press becomes a drag.
const DRAG_START_DISTANCE: f32 = 4.;
/// Where the dragged rows' label sits, from the pointer.
const DRAG_LABEL_OFFSET: f32 = 12.;

/// The table's rows drawn in the last frame, top to bottom, with where.
pub(super) type TableRowsBounds = Rc<RefCell<Vec<(DocumentId, Bounds<Pixels>)>>>;

/// Rows being dragged by their handle.
pub(super) struct RowDrag {
    /// The database whose rows are dragged.
    database: DocumentId,
    /// The dragged rows, in their order in the database.
    rows: Vec<DocumentId>,
    start_position: Point<Pixels>,
    /// Where the mouse is now.
    position: Point<Pixels>,
    /// Whether the mouse moved far enough: a drag, not a click.
    moved: bool,
    /// The gap the rows would land in if released now: before the row at
    /// this index of the database's order (the row count: after the last).
    gap: Option<usize>,
}

impl Editor {
    // --- Selection --------------------------------------------------------------

    /// The database a row belongs to: its parent page.
    fn database_of_row(&self, row: DocumentId) -> Option<DocumentId> {
        self.workspace.info(row)?.parent
    }

    /// The selected rows that are still rows of their database, in its
    /// order. A selected row deleted meanwhile (or undone) drops out.
    pub(super) fn selected_rows_in_order(&self) -> Vec<DocumentId> {
        self.selected_rows
            .first()
            .and_then(|&row| self.database_of_row(row))
            .map_or_else(Vec::new, |database_id| self.selected_rows_in(database_id))
    }

    /// The selected rows of a database, in its order: empty when the
    /// selection is in another table.
    pub(super) fn selected_rows_in(&self, database_id: DocumentId) -> Vec<DocumentId> {
        let Some(database) = self.workspace.database(database_id) else {
            return Vec::new();
        };
        database
            .rows()
            .iter()
            .copied()
            .filter(|row| self.selected_rows.contains(row))
            .collect()
    }

    pub(super) fn is_row_selected(&self, row: DocumentId) -> bool {
        self.selected_rows.contains(&row)
    }

    /// The box left of a row: selects it, or unselects it.
    pub(super) fn toggle_row_selection(&mut self, row: DocumentId, cx: &mut Context<Self>) {
        self.close_fields(cx);
        // One table at a time: a row of another table starts a new
        // selection.
        let selection_database = self
            .selected_rows
            .first()
            .and_then(|&selected| self.database_of_row(selected));
        if selection_database.is_some() && selection_database != self.database_of_row(row) {
            self.selected_rows.clear();
        }
        if let Some(index) = self
            .selected_rows
            .iter()
            .position(|&selected| selected == row)
        {
            self.selected_rows.remove(index);
        } else {
            self.selected_rows.push(row);
        }
        cx.notify();
    }

    /// The header's box: selects every row of its database, or none when
    /// all are selected.
    pub(super) fn toggle_all_rows(&mut self, database_id: DocumentId, cx: &mut Context<Self>) {
        self.close_fields(cx);
        let Some(database) = self.workspace.database(database_id) else {
            return;
        };
        let all_rows = database.rows().to_vec();
        let all_selected =
            !all_rows.is_empty() && all_rows.iter().all(|row| self.selected_rows.contains(row));
        self.selected_rows = if all_selected { Vec::new() } else { all_rows };
        cx.notify();
    }

    /// Escape, or another page opening. Returns `false` when no row was
    /// selected.
    pub(super) fn clear_row_selection(&mut self, cx: &mut Context<Self>) -> bool {
        if self.selected_rows.is_empty() {
            return false;
        }
        self.selected_rows.clear();
        cx.notify();
        true
    }

    /// "Delete" while rows are selected: moves their pages to the trash, as
    /// one undo step. They can be restored from there.
    pub(super) fn delete_selected_rows(&mut self, cx: &mut Context<Self>) {
        let rows = self.selected_rows_in_order();
        self.selected_rows.clear();
        if rows.is_empty() {
            return cx.notify();
        }
        self.close_fields(cx);
        self.start_undo_step(EditKind::Other);
        for row in rows {
            if let Some(trashed) = self.workspace.move_to_trash(row) {
                self.after_page_left_the_tree(&trashed, cx);
            }
        }
        cx.notify();
    }

    // --- Moving ---------------------------------------------------------------

    /// Mouse press on a row's handle: gets ready to drag it, with the other
    /// selected rows if it is selected.
    pub(super) fn start_row_drag(
        &mut self,
        row: DocumentId,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(database_id) = self.database_of_row(row) else {
            return;
        };
        // A sorted view decides the order (its handles are hidden anyway).
        if self.view_is_sorted(database_id) {
            return;
        }
        self.close_fields(cx);
        let rows = if self.is_row_selected(row) {
            self.selected_rows_in_order()
        } else {
            vec![row]
        };
        self.row_drag = Some(RowDrag {
            database: database_id,
            rows,
            start_position: event.position,
            position: event.position,
            moved: false,
            gap: None,
        });
        cx.notify();
    }

    /// The mouse moved with the button held: updates where the rows would
    /// land.
    pub(super) fn update_row_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(database_id) = self.row_drag.as_ref().map(|drag| drag.database) else {
            return;
        };
        let gap = self.row_gap_at(database_id, position.y);
        let Some(drag) = &mut self.row_drag else {
            return;
        };
        drag.position = position;
        let distance = position - drag.start_position;
        if distance.x.abs() > px(DRAG_START_DISTANCE) || distance.y.abs() > px(DRAG_START_DISTANCE)
        {
            drag.moved = true;
        }
        if drag.moved {
            drag.gap = gap;
        }
        cx.notify();
    }

    /// The button was released: moves the rows where the line was, as one
    /// undo step. Returns `false` when no handle was pressed.
    pub(super) fn finish_row_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.row_drag.take() else {
            return false;
        };
        cx.notify();
        let Some(gap) = drag.gap else {
            return true;
        };
        let database_id = drag.database;
        let Some(database) = self.workspace.database(database_id) else {
            return true;
        };
        // Dropped where they already are: no undo step for nothing.
        let mut preview = database.clone();
        if preview.move_rows(&drag.rows, gap).is_err() || preview.rows() == database.rows() {
            return true;
        }
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.edit_database(database_id, |database, _| {
            database.move_rows(&drag.rows, gap)
        }) {
            self.show_notice(error.to_string());
        }
        true
    }

    /// Escape during a drag: the rows stay where they are. Returns `false`
    /// when no row was being dragged.
    pub(super) fn cancel_row_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.row_drag.take() else {
            return false;
        };
        cx.notify();
        drag.moved
    }

    /// The gap meant by the mouse at `mouse_y` in a database's table:
    /// before the first of its drawn rows whose middle is below it, or after
    /// its last drawn row.
    fn row_gap_at(&self, database_id: DocumentId, mouse_y: Pixels) -> Option<usize> {
        let database = self.workspace.database(database_id)?;
        let index_of = |row: DocumentId| database.rows().iter().position(|&each| each == row);
        let all_drawn_rows = self.table_row_bounds.borrow();
        let drawn_rows: Vec<&(DocumentId, Bounds<Pixels>)> = all_drawn_rows
            .iter()
            .filter(|(row, _)| database.rows().contains(row))
            .collect();
        match drawn_rows
            .iter()
            .find(|(_, bounds)| mouse_y < bounds.center().y)
        {
            Some(&&(row, _)) => index_of(row),
            None => drawn_rows
                .last()
                .and_then(|&&(row, _)| index_of(row))
                .map(|index| index + 1),
        }
    }

    // --- Drawing ------------------------------------------------------------

    /// Whether this row is being dragged (it fades).
    pub(super) fn is_row_dragged(&self, row: DocumentId) -> bool {
        self.row_drag
            .as_ref()
            .is_some_and(|drag| drag.moved && drag.rows.contains(&row))
    }

    /// Where the dragged rows would land in a database's table, while rows
    /// of that database are dragged.
    pub(super) fn row_drop_gap(&self, database_id: DocumentId) -> Option<usize> {
        self.row_drag
            .as_ref()
            .filter(|drag| drag.moved && drag.database == database_id)?
            .gap
    }

    /// The dragged row's title (or how many rows), following the pointer.
    pub(super) fn render_row_drag_label(&self) -> Option<AnyElement> {
        let drag = self.row_drag.as_ref().filter(|drag| drag.moved)?;
        let label = match drag.rows.as_slice() {
            [single_row] => {
                let info = self.workspace.info(*single_row);
                displayed_title(info.map_or("", |info| info.title.as_str())).to_string()
            }
            rows => format!("{} pages", rows.len()),
        };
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
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(label),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    /// A "Books" database with four rows, and their ids.
    fn books() -> (Workspace, DocumentId, Vec<DocumentId>) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let rows = ["Dune", "Emma", "Sapiens", "Ubik"]
            .iter()
            .map(|title| workspace.add_database_row(books, *title).unwrap())
            .collect();
        (workspace, books, rows)
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
    }

    fn is_drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
        cx.run_until_parked();
        cx.debug_bounds(selector).is_some()
    }

    fn row_order(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| {
            editor.workspace.database(books).unwrap().rows().to_vec()
        })
    }

    /// Presses the handle of row `from`, moves to `to_y` and releases.
    fn drag_handle(from: &'static str, to_y: Pixels, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let start = cx.debug_bounds(from).unwrap().center();
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        for step in 1..=4 {
            let y = start.y + (to_y - start.y) * (step as f32 / 4.);
            cx.simulate_mouse_move(point(start.x, y), MouseButton::Left, Modifiers::none());
        }
        cx.simulate_mouse_up(point(start.x, to_y), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn ticked_rows_are_deleted_together_and_undo_brings_them_back(cx: &mut TestAppContext) {
        let (workspace, books, rows) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("row-box-0", cx);
        click("row-box-2", cx);
        assert!(is_drawn("delete-selected-rows", cx));
        assert!(!is_drawn("view-tab-0", cx), "the tabs give way");
        click("delete-selected-rows", cx);
        assert_eq!(row_order(&editor, books, cx), [rows[1], rows[3]]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.trash().len(), 2);
            assert!(editor.selected_rows.is_empty());
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(row_order(&editor, books, cx), rows);
    }

    #[gpui::test]
    fn the_header_box_selects_every_row_then_none(cx: &mut TestAppContext) {
        let (workspace, books, rows) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("select-all-rows", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_rows_in_order(), rows);
        });
        click("select-all-rows", cx);
        editor.read_with(cx, |editor, _| assert!(editor.selected_rows.is_empty()));
    }

    #[gpui::test]
    fn escape_clears_the_selection(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("row-box-1", cx);
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert!(editor.selected_rows.is_empty()));
    }

    #[gpui::test]
    fn the_handle_drags_a_row_to_another_place(cx: &mut TestAppContext) {
        let (workspace, books, rows) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let below_sapiens = cx.debug_bounds("row-box-2").unwrap().bottom() + px(2.);
        drag_handle("row-handle-0", below_sapiens, cx);
        assert_eq!(
            row_order(&editor, books, cx),
            [rows[1], rows[2], rows[0], rows[3]]
        );
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(row_order(&editor, books, cx), rows);
    }

    #[gpui::test]
    fn dragging_a_selected_row_moves_the_whole_selection(cx: &mut TestAppContext) {
        let (workspace, books, rows) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("row-box-0", cx);
        click("row-box-2", cx);
        let below_ubik = cx.debug_bounds("row-box-3").unwrap().bottom() + px(4.);
        drag_handle("row-handle-2", below_ubik, cx);
        assert_eq!(
            row_order(&editor, books, cx),
            [rows[1], rows[3], rows[0], rows[2]]
        );
    }

    #[gpui::test]
    fn a_click_on_the_handle_moves_nothing(cx: &mut TestAppContext) {
        let (workspace, books, rows) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("row-handle-1", cx);
        assert_eq!(row_order(&editor, books, cx), rows);
        editor.read_with(cx, |editor, _| assert!(editor.row_drag.is_none()));
    }
}
