//! Selecting and moving the rows of a database's table.
//!
//! - **Selecting**: the box left of a row selects it (it shows when the
//!   mouse is over the row, and stays while rows are selected); the box of
//!   the header selects every row, or none. The view tabs then give way to
//!   "N selected" and "Delete", which moves the selected pages to the trash
//!   (one undo step). Escape clears the selection.
//! - **Moving**: the ⋮⋮ handle left of the box drags the row, or every
//!   selected row when it is one of them, to another place in the manual
//!   order (`Database::move_rows`, one undo step). A press on any of the
//!   row's cells does too, once the mouse moves: a click without moving
//!   keeps its own effect (editing the cell, opening the page), and a drag
//!   is never taken for a click. The cell being edited keeps its presses,
//!   for selecting its text. A line shows where the rows would land;
//!   Escape cancels.
//! - **In a sorted view**: the rows can be moved too. The sort gives way:
//!   the manual order first takes the order the view showed (the rows
//!   stay where the user saw them, `DataSource::take_shown_order`), the
//!   view loses its sorts, then the rows move; a notification card says
//!   so. It is all one undo step, which brings the sort back. A drop that
//!   changes nothing keeps the sort. Like the sidebar's drag, this uses plain
//!   mouse events: the drop place needs the rows' positions, recorded while
//!   they are drawn, and the UI tests can drive it.
//!
//! Selected and dragged rows always belong to one database: selecting a row
//! of another table clears the selection first.

use std::cell::RefCell;
use std::rc::Rc;

use atelier_core::{DataSource, DatabaseError, DocumentId, EditKind, ViewsOwner};
use gpui::{AnyElement, Bounds, Context, MouseDownEvent, Pixels, Point, px};

use super::drag_label::drag_label;
use super::{Editor, displayed_title};

/// How far the mouse moves, in pixels, before a press becomes a drag.
const DRAG_START_DISTANCE: f32 = 4.;

/// The table's rows drawn in the last frame, top to bottom, with where.
pub(super) type TableRowsBounds = Rc<RefCell<Vec<(DocumentId, Bounds<Pixels>)>>>;

/// Rows being dragged by their handle or one of their cells.
pub(super) struct RowDrag {
    /// Where the rows are dragged: a database's own table, or a view
    /// block's. The rows are the database's.
    owner: ViewsOwner,
    /// The dragged rows, in their order in the database.
    rows: Vec<DocumentId>,
    /// The rows the view showed when the press came, in the order shown
    /// (filtered and sorted): the drop places are counted among them.
    shown_rows: Vec<DocumentId>,
    start_position: Point<Pixels>,
    /// Where the mouse is now.
    position: Point<Pixels>,
    /// Whether the mouse moved far enough: a drag, not a click.
    moved: bool,
    /// The gap the rows would land in if released now: before the shown
    /// row at this index (`shown_rows.len()`: after the last).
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
            .source()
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
        let all_rows = database.source().rows().to_vec();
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
        if rows.iter().any(|&row| self.refuses_for_import(row)) {
            return cx.notify();
        }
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
        owner: ViewsOwner,
        row: DocumentId,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        // A read-only workspace keeps its order.
        if self.is_read_only() {
            return;
        }
        self.close_fields(cx);
        let rows = if self.is_row_selected(row) {
            self.selected_rows_in_order()
        } else {
            vec![row]
        };
        self.row_drag = Some(RowDrag {
            owner,
            rows,
            shown_rows: self.shown_rows(owner),
            start_position: event.position,
            position: event.position,
            moved: false,
            gap: None,
        });
        cx.notify();
    }

    /// Mouse press on one of a row's cells: gets ready to drag the row, as
    /// its handle does. The cell's click still comes if the mouse doesn't
    /// move (see `press_became_row_drag`).
    pub(super) fn press_row_cell(
        &mut self,
        owner: ViewsOwner,
        row: DocumentId,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.start_row_drag(owner, row, event, cx);
    }

    /// Whether the press that ends now dragged rows: the click it makes on
    /// a cell then does nothing. Asked by the cells' clicks, which come
    /// before the release ends the drag (`finish_row_drag`).
    pub(super) fn press_became_row_drag(&self) -> bool {
        self.row_drag.as_ref().is_some_and(|drag| drag.moved)
    }

    /// The mouse moved with the button held: updates where the rows would
    /// land.
    pub(super) fn update_row_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.row_drag else {
            return;
        };
        let gap = self.row_gap_at(&drag.shown_rows, position.y);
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
            crate::haptics::tick_on_new_drop_target(&drag.gap, &gap, cx);
            drag.gap = gap;
        }
        cx.notify();
    }

    /// The button was released: moves the rows where the line was, as one
    /// undo step. In a sorted view, the sort gives way first (see the
    /// module's doc). Returns `false` when no row was pressed.
    pub(super) fn finish_row_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.row_drag.take() else {
            return false;
        };
        cx.notify();
        let Some(gap) = drag.gap else {
            return true;
        };
        let database_id = drag.owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return true;
        };
        let sorted_view = {
            let view = self.shown_view(drag.owner, database);
            (!view.sorts.is_empty()).then_some(view.id)
        };
        let reorder = |source: &mut DataSource| -> Result<(), DatabaseError> {
            if sorted_view.is_some() {
                source.take_shown_order(&drag.shown_rows)?;
            }
            let manual_gap = manual_gap(source.rows(), &drag.shown_rows, gap);
            source.move_rows(&drag.rows, manual_gap)
        };
        // Dropped where they already were among the shown rows: nothing
        // to do, and a sorted view keeps its sort.
        let mut preview = database.source().clone();
        if reorder(&mut preview).is_err()
            || shown_in_order(preview.rows(), &drag.shown_rows) == drag.shown_rows
        {
            return true;
        }
        self.start_undo_step(EditKind::Other);
        if let Some(view) = sorted_view
            && let Err(error) = self
                .workspace
                .edit_views(drag.owner, |views| views.remove_all_sorts(view))
        {
            self.show_notice(error.to_string());
            return true;
        }
        if let Err(error) = self
            .workspace
            .edit_database(database_id, |database, _| reorder(database.source_mut()))
        {
            self.show_notice(error.to_string());
            return true;
        }
        if sorted_view.is_some() {
            self.announce_sort_removed(cx);
        }
        true
    }

    /// Says that moving rows by hand removed the view's sort, and how to
    /// bring it back.
    fn announce_sort_removed(&mut self, cx: &mut Context<Self>) {
        let undo_keys = crate::commands::shortcut_label(&super::Undo, cx)
            .map_or_else(|| "Undo".to_string(), |keys| keys.to_string());
        self.show_notification_card(
            "Sort removed",
            format!("The view now shows your own order. {undo_keys} brings the sort back."),
            None,
            cx,
        );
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

    /// The gap meant by the mouse at `mouse_y` among `shown_rows` (a
    /// table's rows, in the order shown): before the first of them drawn
    /// whose middle is below it, or after the last one drawn.
    fn row_gap_at(&self, shown_rows: &[DocumentId], mouse_y: Pixels) -> Option<usize> {
        let index_of = |row: DocumentId| shown_rows.iter().position(|&each| each == row);
        let all_drawn_rows = self.table_row_bounds.borrow();
        let drawn_rows: Vec<&(DocumentId, Bounds<Pixels>)> = all_drawn_rows
            .iter()
            .filter(|(row, _)| shown_rows.contains(row))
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

    /// Whether the line showing where dragged rows would land is drawn
    /// above the shown row at `row_index` of a table, and below it (only
    /// for the last row), while rows are dragged in that table (a
    /// database's own, or a view block's).
    pub(super) fn row_drop_lines(&self, owner: ViewsOwner, row_index: usize) -> (bool, bool) {
        let Some(drag) = self
            .row_drag
            .as_ref()
            .filter(|drag| drag.moved && drag.owner == owner)
        else {
            return (false, false);
        };
        let shown_count = drag.shown_rows.len();
        (
            drag.gap == Some(row_index),
            drag.gap == Some(shown_count) && row_index + 1 == shown_count,
        )
    }

    /// The dragged row's title (or how many rows), following the pointer.
    pub(super) fn render_row_drag_label(&self, cx: &gpui::App) -> Option<AnyElement> {
        let drag = self.row_drag.as_ref().filter(|drag| drag.moved)?;
        let label = match drag.rows.as_slice() {
            [single_row] => {
                let info = self.workspace.info(*single_row);
                displayed_title(info.map_or("", |info| info.title.as_str())).to_string()
            }
            rows => format!("{} pages", rows.len()),
        };
        Some(drag_label(None, label, drag.position, cx))
    }
}

/// The gap in the manual order `rows` meant by `shown_gap`, a gap among
/// `shown_rows`: before the shown row at that index, or right after the
/// last shown row (at the end when none is shown).
fn manual_gap(rows: &[DocumentId], shown_rows: &[DocumentId], shown_gap: usize) -> usize {
    let place_of = |row: &DocumentId| rows.iter().position(|each| each == row);
    match shown_rows.get(shown_gap) {
        Some(row) => place_of(row).unwrap_or(rows.len()),
        None => shown_rows
            .last()
            .and_then(place_of)
            .map_or(rows.len(), |place| place + 1),
    }
}

/// The rows of `shown_rows`, in their order in `rows`.
fn shown_in_order(rows: &[DocumentId], shown_rows: &[DocumentId]) -> Vec<DocumentId> {
    rows.iter()
        .copied()
        .filter(|row| shown_rows.contains(row))
        .collect()
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};
    use crate::haptics::{HapticFeedback, HapticRecorder};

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

    fn row_order(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| {
            editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .rows()
                .to_vec()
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
    fn the_trackpad_ticks_when_a_dragged_row_reaches_a_gap(cx: &mut TestAppContext) {
        let haptics = HapticRecorder::install(cx);
        let (workspace, books, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let below_sapiens = cx.debug_bounds("row-box-2").unwrap().bottom() + px(2.);
        drag_handle("row-handle-0", below_sapiens, cx);
        let played = haptics.played();
        assert!(!played.is_empty());
        assert!(played.iter().all(|tick| *tick == HapticFeedback::Alignment));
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
    fn a_row_dragged_by_its_title_cell_moves(cx: &mut TestAppContext) {
        let (workspace, books, rows) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let below_sapiens = cx.debug_bounds("row-box-2").unwrap().bottom() + px(2.);
        drag_handle("cell-0", below_sapiens, cx);
        assert_eq!(
            row_order(&editor, books, cx),
            [rows[1], rows[2], rows[0], rows[3]]
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                books,
                "the drag doesn't open the page"
            );
        });
    }

    #[gpui::test]
    fn a_row_dragged_back_to_its_place_opens_nothing(cx: &mut TestAppContext) {
        let (workspace, books, rows) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.run_until_parked();
        let start = cx.debug_bounds("cell-0").unwrap().center();
        let below = cx.debug_bounds("row-box-2").unwrap().bottom() + px(2.);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(point(start.x, below), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(row_order(&editor, books, cx), rows);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), books);
        });
    }

    #[gpui::test]
    fn a_click_on_a_title_cell_still_opens_its_page(cx: &mut TestAppContext) {
        let (workspace, books, rows) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("cell-0", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), rows[0]);
            assert!(editor.row_drag.is_none());
        });
    }

    #[gpui::test]
    fn a_press_in_the_edited_cell_selects_text_instead_of_dragging(cx: &mut TestAppContext) {
        let (mut workspace, books, rows) = books();
        workspace
            .add_property(books, "Author", atelier_core::PropertyType::Text)
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        // Row 0, column 1: the author of "Dune". Once edited, the cell is a
        // text field, drawn at the same place.
        cx.run_until_parked();
        let start = cx.debug_bounds("cell-1").unwrap().center();
        click("cell-1", cx);
        editor.read_with(cx, |editor, _| assert!(editor.cell_editor.is_some()));
        let below_sapiens = cx.debug_bounds("row-box-2").unwrap().bottom() + px(2.);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            point(start.x, below_sapiens),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_up(
            point(start.x, below_sapiens),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.run_until_parked();
        assert_eq!(row_order(&editor, books, cx), rows);
    }

    /// Sorts the shown view of `books` by title, Z to A: Ubik, Sapiens,
    /// Emma, Dune.
    fn sort_by_title_descending(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        cx: &mut VisualTestContext,
    ) {
        editor.update(cx, |editor, cx| {
            let database = editor.workspace.database(books).unwrap();
            let view = database.views()[0].id;
            let title = database.source().title_property().id;
            editor
                .workspace
                .edit_views(ViewsOwner::Database(books), |views| {
                    views.set_sort(view, title, atelier_core::SortDirection::Descending)
                })
                .unwrap();
            cx.notify();
        });
        cx.run_until_parked();
    }

    fn sorts_of_first_view(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        cx: &mut VisualTestContext,
    ) -> usize {
        editor.read_with(cx, |editor, _| {
            editor.workspace.database(books).unwrap().views()[0]
                .sorts
                .len()
        })
    }

    #[gpui::test]
    fn a_row_moved_in_a_sorted_view_keeps_the_shown_order_and_removes_the_sort(
        cx: &mut TestAppContext,
    ) {
        let (workspace, books, rows) = books();
        let [dune, emma, sapiens, ubik] = [rows[0], rows[1], rows[2], rows[3]];
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        sort_by_title_descending(&editor, books, cx);
        // Dune, shown last, goes under Ubik, shown first.
        let below_ubik = cx.debug_bounds("row-box-0").unwrap().bottom() + px(2.);
        drag_handle("row-handle-3", below_ubik, cx);
        assert_eq!(row_order(&editor, books, cx), [ubik, dune, sapiens, emma]);
        assert_eq!(sorts_of_first_view(&editor, books, cx), 0);
        assert!(is_drawn("notification-card", cx), "the user is told");
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(row_order(&editor, books, cx), rows, "one undo step");
        assert_eq!(sorts_of_first_view(&editor, books, cx), 1);
    }

    #[gpui::test]
    fn a_row_dropped_in_its_place_in_a_sorted_view_keeps_the_sort(cx: &mut TestAppContext) {
        let (workspace, books, rows) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        sort_by_title_descending(&editor, books, cx);
        // Ubik, shown first, dropped just under itself.
        let below_ubik = cx.debug_bounds("row-box-0").unwrap().bottom() + px(2.);
        drag_handle("row-handle-0", below_ubik, cx);
        assert_eq!(row_order(&editor, books, cx), rows);
        assert_eq!(sorts_of_first_view(&editor, books, cx), 1);
        assert!(!is_drawn("notification-card", cx));
    }

    #[gpui::test]
    fn the_drop_line_follows_the_shown_order_in_a_sorted_view(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        sort_by_title_descending(&editor, books, cx);
        cx.run_until_parked();
        let start = cx.debug_bounds("row-handle-3").unwrap().center();
        let below_ubik = cx.debug_bounds("row-box-0").unwrap().bottom() + px(2.);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            point(start.x, below_ubik),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.row_drop_lines(ViewsOwner::Database(books), 1),
                (true, false),
                "the line is drawn above the second shown row"
            );
        });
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
