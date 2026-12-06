//! The row menu: what can be done to a database's rows, opened by a
//! right-click on a row (a table's row, a gallery's or a board's card) or
//! by a click on a row's ⋮⋮ handle, in full page and in a view block.
//!
//! The row clicked is selected first, unless it already is: the menu then
//! acts on every selected row.
//!
//! - "Copy" puts the rows in the clipboard: Atelier pastes them back as
//!   copies, other apps get their titles, one per line.
//! - "Paste" puts copies of the rows copied, from this database or
//!   another, right after the clicked row. Rows from another database have
//!   their values matched to this one's properties (ADR 0053); the
//!   notice names the properties it doesn't show. It is greyed out when
//!   the clipboard holds no rows, or when this database is locked and the
//!   rows come from another one.
//!   Cmd+V with no row selected, on the page of a database, puts them at its
//!   end.
//! - "Duplicate" puts copies right after the rows.
//! - "Delete" moves the rows to the Bin; it turns red under the mouse.
//!
//! Each action is one undo step. The copies are made by the core
//! (`Workspace::copy_rows`), with their values, content and sub-pages.
//! "Paste" and "Duplicate" ask first when they would copy more than
//! `MANY_ROWS_TO_COPY` rows: the rows themselves, or the rows of the
//! databases under them. For the latter, as the sidebar's "Duplicate"
//! does, the answer can also copy those databases empty (ADR 0023).

use atelier_core::{DatabaseError, DocumentId, EditKind, MANY_ROWS_TO_COPY, ViewsOwner};
use gpui::{AnyElement, ClipboardItem, Context, Pixels, Point, prelude::*};

use super::menu::{self, Shortcut};
use super::trash::Confirmation;
use super::{Editor, displayed_title};

/// Starts the clipboard metadata of copied rows: the rest is their ids.
const COPIED_ROWS_MARKER: &str = "atelier-rows:";

/// The row menu while it is open.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RowMenu {
    /// The view the rows were clicked in.
    owner: ViewsOwner,
    /// The rows it acts on, in their shown order: the clicked row, or every
    /// selected row.
    rows: Vec<DocumentId>,
    /// The row clicked: "Paste" puts the copies after it.
    clicked_row: DocumentId,
    /// Where it opens, in the window.
    position: Point<Pixels>,
}

/// Rows copied with the row menu's "Copy", to paste them back.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CopiedRows {
    /// Their database.
    database: DocumentId,
    rows: Vec<DocumentId>,
}

/// A copy of rows asked by "Paste" or "Duplicate", kept while the user
/// answers whether to copy the rows of their databases too.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RowCopy {
    /// The view the copies are selected in.
    owner: ViewsOwner,
    /// The rows copied, in order.
    rows: Vec<DocumentId>,
    /// The copies go right after this row, or at the end of the database
    /// when it is `None`.
    after: Option<DocumentId>,
}

impl RowCopy {
    /// The rows copied, for the question asked.
    pub(super) fn rows(&self) -> &[DocumentId] {
        &self.rows
    }
}

/// What a copy of `rows` leaves in the clipboard's metadata, to know a
/// paste is still about them.
fn copied_rows_metadata(rows: &[DocumentId]) -> String {
    let ids: Vec<String> = rows.iter().map(|row| row.0.to_string()).collect();
    format!("{COPIED_ROWS_MARKER}{}", ids.join(","))
}

/// What the notice says after rows are pasted into a database that doesn't
/// show some of their properties, `None` when it shows them all. The values
/// are not lost: they stay in the pasted rows.
fn unmatched_properties_notice(unmatched_properties: &[String]) -> Option<String> {
    if unmatched_properties.is_empty() {
        return None;
    }
    Some(format!(
        "Not matched: {} (kept hidden in the pasted rows)",
        unmatched_properties.join(", ")
    ))
}

impl Editor {
    /// Opens the row menu on `row`, clicked in `owner`'s view at
    /// `position`: selects the row first, unless it already is. Nothing
    /// opens in a read-only workspace but "Copy".
    pub(super) fn open_row_menu(
        &mut self,
        owner: ViewsOwner,
        row: DocumentId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        self.close_block_menu(cx);
        if !self.is_row_selected(row) {
            self.pane.selected_rows = vec![row];
            self.pane.last_clicked_row = Some((owner, row));
        }
        let rows = self.selected_rows_in_order();
        self.row_menu = Some(RowMenu {
            owner,
            rows,
            clicked_row: row,
            position,
        });
        cx.notify();
    }

    /// Closes the row menu. Returns `false` when it wasn't open.
    pub(super) fn close_row_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.row_menu.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// "Copy" (and Cmd+C on selected rows): puts `rows` of `database` in
    /// the clipboard (see the module's doc).
    fn copy_rows_to_clipboard(
        &mut self,
        database: DocumentId,
        rows: &[DocumentId],
        cx: &mut Context<Self>,
    ) {
        let titles: Vec<&str> = rows
            .iter()
            .map(|&row| {
                displayed_title(
                    self.workspace
                        .info(row)
                        .map_or("", |info| info.title.as_str()),
                )
            })
            .collect();
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
            titles.join("\n"),
            copied_rows_metadata(rows),
        ));
        self.copied_rows = Some(CopiedRows {
            database,
            rows: rows.to_vec(),
        });
    }

    /// The rows "Paste" would copy into `database`: those copied, from it
    /// or from another database, while the clipboard still holds them.
    /// `None` otherwise, and when `database` is locked and the rows come
    /// from another database (matching their values may create options).
    fn rows_to_paste(&self, database: DocumentId, cx: &gpui::App) -> Option<Vec<DocumentId>> {
        let copied = self.copied_rows.as_ref()?;
        let locked = self
            .workspace
            .database(database)
            .is_some_and(|database| database.is_locked());
        if copied.database != database && locked {
            return None;
        }
        let still_in_clipboard = cx.read_from_clipboard().is_some_and(|clipboard| {
            clipboard.metadata().map(String::as_str)
                == Some(copied_rows_metadata(&copied.rows).as_str())
        });
        still_in_clipboard.then(|| copied.rows.clone())
    }

    /// Copies `rows` right after `after`, as one undo step, and selects the
    /// copies. "Paste" and "Duplicate". Asks first when there are more
    /// than [`MANY_ROWS_TO_COPY`] rows, or when the databases under them
    /// hold more.
    fn copy_rows_after(
        &mut self,
        owner: ViewsOwner,
        rows: &[DocumentId],
        after: Option<DocumentId>,
        cx: &mut Context<Self>,
    ) {
        let copy = RowCopy {
            owner,
            rows: rows.to_vec(),
            after,
        };
        if rows.len() > MANY_ROWS_TO_COPY || self.inner_rows_copied_with(rows) > MANY_ROWS_TO_COPY {
            self.asked_row_copy = Some(copy);
            return self.ask_to_confirm(Confirmation::CopyRows, cx);
        }
        self.copy_rows_now(copy, true, cx);
    }

    /// How many rows of the databases under `rows` a copy would copy too.
    pub(super) fn inner_rows_copied_with(&self, rows: &[DocumentId]) -> usize {
        rows.iter()
            .map(|&row| self.workspace.rows_copied_with(row))
            .sum()
    }

    /// Makes `copy`, the rows of the databases under its rows copied too
    /// or left out, and selects the copies.
    pub(super) fn copy_rows_now(
        &mut self,
        copy: RowCopy,
        with_inner_rows: bool,
        cx: &mut Context<Self>,
    ) {
        let RowCopy { owner, rows, after } = copy;
        let target = owner.database();
        let from_another_database = rows
            .first()
            .and_then(|&row| self.workspace.info(row))
            .and_then(|info| info.parent)
            .is_some_and(|source| source != target);
        self.start_undo_step(EditKind::Other);
        let copies = if from_another_database {
            // Matching the values to the properties of the target may leave
            // some out: the notice says which.
            let pasted = if with_inner_rows {
                self.workspace.copy_rows_into(&rows, target, after)
            } else {
                self.workspace
                    .copy_rows_into_without_inner_rows(&rows, target, after)
            };
            pasted.map(|pasted| {
                if let Some(notice) = unmatched_properties_notice(&pasted.unmatched_properties) {
                    self.show_notice(notice);
                }
                pasted.rows
            })
        } else {
            // Inside one database, "the end" is after its last row.
            let last_row = self
                .workspace
                .database(target)
                .and_then(|database| database.source().rows().last().copied());
            match after.or(last_row) {
                None => Err(DatabaseError::NotADatabase(target)),
                Some(after) if with_inner_rows => self.workspace.copy_rows(&rows, after),
                Some(after) => self.workspace.copy_rows_without_inner_rows(&rows, after),
            }
        };
        match copies {
            Ok(copies) => {
                self.pane.last_clicked_row = copies.last().map(|&copy| (owner, copy));
                self.pane.selected_rows = copies;
            }
            Err(error) => self.show_notice(error.to_string()),
        }
        cx.notify();
    }

    // --- Keyboard -----------------------------------------------------------

    /// The selected rows, all of one database, with the view they were
    /// selected in: what the keyboard's Copy, Paste, Duplicate and Delete
    /// act on. `None` when no row is selected.
    fn rows_for_keys(&self) -> Option<(ViewsOwner, Vec<DocumentId>)> {
        let (owner, _) = self.pane.last_clicked_row?;
        let rows = self.selected_rows_in(owner.database());
        (!rows.is_empty()).then_some((owner, rows))
    }

    /// Cmd+C with rows selected: copies them. Returns `false` when no row
    /// is selected.
    pub(super) fn copy_selected_rows(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((owner, rows)) = self.rows_for_keys() else {
            return false;
        };
        self.copy_rows_to_clipboard(owner.database(), &rows, cx);
        true
    }

    /// Cmd+V with rows selected and rows of their database copied: the
    /// copies go after the last selected row. Returns `false` otherwise:
    /// the page pastes the clipboard.
    pub(super) fn paste_rows_after_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((owner, rows)) = self.rows_for_keys() else {
            return false;
        };
        let Some(copied_rows) = self.rows_to_paste(owner.database(), cx) else {
            return false;
        };
        let Some(&last_row) = rows.last() else {
            return false;
        };
        self.copy_rows_after(owner, &copied_rows, Some(last_row), cx);
        true
    }

    /// Cmd+V with no row selected, on the page of a database, and rows
    /// copied (from it or from another database) still in the clipboard:
    /// the copies go at the end of the database. Returns `false` otherwise,
    /// also when text or blocks are selected: the page pastes the
    /// clipboard.
    ///
    /// Only the database of the open page is a target: a view block in a
    /// page has no obvious one.
    pub(super) fn paste_rows_at_end_of_open_database(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(database) = self.open_database_id() else {
            return false;
        };
        if self.pane.block_selection.is_some()
            || self.pane.selection_anchor != self.pane.caret.offset
        {
            return false;
        }
        let Some(copied_rows) = self.rows_to_paste(database, cx) else {
            return false;
        };
        self.copy_rows_after(ViewsOwner::Database(database), &copied_rows, None, cx);
        true
    }

    /// Cmd+D with rows selected: copies them right after themselves.
    /// Returns `false` when no row is selected.
    pub(super) fn duplicate_selected_rows(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((owner, rows)) = self.rows_for_keys() else {
            return false;
        };
        let Some(&last_row) = rows.last() else {
            return false;
        };
        self.copy_rows_after(owner, &rows, Some(last_row), cx);
        true
    }

    /// Delete or Backspace with rows selected (the row menu's rows are):
    /// moves them to the Bin. Returns `false` when no row is selected.
    pub(super) fn delete_rows_from_keys(&mut self, cx: &mut Context<Self>) -> bool {
        if self.rows_for_keys().is_none() {
            return false;
        }
        self.close_row_menu(cx);
        self.delete_selected_rows(cx);
        true
    }

    // --- Drawing ------------------------------------------------------------

    /// The row menu, when open, above everything else.
    pub(super) fn render_row_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.row_menu.clone()?;
        let title = match menu.rows.len() {
            1 => "Page".to_string(),
            count => format!("{count} pages"),
        };

        let copy_menu = menu.clone();
        let copy = menu::button(
            "row-menu-copy",
            "icons/copy.svg",
            "Copy",
            Shortcut::of(&super::Copy, cx),
            cx,
        )
        .debug_selector(|| "row-menu-copy".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.copy_rows_to_clipboard(copy_menu.owner.database(), &copy_menu.rows, cx);
            editor.close_row_menu(cx);
        }));
        let paste = match self.rows_to_paste(menu.owner.database(), cx) {
            Some(copied_rows) => {
                let (owner, after) = (menu.owner, menu.clicked_row);
                let paste = menu::button(
                    "row-menu-paste",
                    "icons/clipboard-paste.svg",
                    "Paste",
                    Shortcut::of(&super::Paste, cx),
                    cx,
                )
                .debug_selector(|| "row-menu-paste".to_string())
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.close_row_menu(cx);
                    editor.copy_rows_after(owner, &copied_rows, Some(after), cx);
                }));
                self.with_menu_hover(paste, ("row-menu", 1), cx)
                    .into_any_element()
            }
            None => menu::disabled_button(
                "icons/clipboard-paste.svg",
                "Paste",
                Shortcut::of(&super::Paste, cx),
                cx,
            )
            .debug_selector(|| "row-menu-paste-disabled".to_string())
            .into_any_element(),
        };
        let (duplicate_owner, duplicate_rows) = (menu.owner, menu.rows.clone());
        let duplicate = menu::button(
            "row-menu-duplicate",
            "icons/copy-plus.svg",
            "Duplicate",
            Shortcut::of(&super::DuplicateBlocks, cx),
            cx,
        )
        .debug_selector(|| "row-menu-duplicate".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.close_row_menu(cx);
            if let Some(&last_row) = duplicate_rows.last() {
                editor.copy_rows_after(duplicate_owner, &duplicate_rows, Some(last_row), cx);
            }
        }));
        let delete = menu::destructive_button(
            "row-menu-delete",
            "icons/trash-2.svg",
            "Delete",
            Shortcut::Delete,
            self.menu_hover_amount(("row-menu", 3)) >= 1.,
            cx,
        )
        .debug_selector(|| "row-menu-delete".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.close_row_menu(cx);
            // The menu's rows are the selected ones.
            editor.delete_selected_rows(cx);
        }));
        let copy = self.with_menu_hover(copy, ("row-menu", 0), cx);
        let duplicate = self.with_menu_hover(duplicate, ("row-menu", 2), cx);
        let delete = self.with_menu_hover(delete, ("row-menu", 3), cx);

        let read_only = self.is_read_only();
        let panel = menu::panel("row-menu", cx)
            .debug_selector(|| "row-menu".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_row_menu(cx);
            }))
            .child(menu::title(title, cx))
            .child(
                menu::group()
                    .child(copy)
                    .when(!read_only, |group| group.child(paste).child(duplicate)),
            )
            .when(!read_only, |panel| {
                panel
                    .child(menu::separator(cx))
                    .child(menu::group().child(delete))
            });
        Some(
            menu::at_position(menu.position, menu::fade_in("row-menu-fade", panel))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, ViewSource, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// A "Books" database with three rows.
    fn books() -> (Workspace, DocumentId, [DocumentId; 3]) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let rows = ["Dune", "Emma", "Sapiens"]
            .map(|title| workspace.add_database_row(books, title).unwrap());
        (workspace, books, rows)
    }

    fn right_click(selector: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let center = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        cx.simulate_mouse_down(center, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(center, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    fn order(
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

    fn titles(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Vec<String> {
        let rows = order(editor, books, cx);
        editor.read_with(cx, |editor, _| {
            rows.iter()
                .map(|&row| editor.workspace.info(row).unwrap().title.clone())
                .collect()
        })
    }

    #[gpui::test]
    fn a_right_click_on_a_row_selects_it_and_opens_the_row_menu(cx: &mut TestAppContext) {
        let (workspace, books, [_, emma, _]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        // Emma's title: the second row's first cell.
        let emma_cell = format!("cell-{}", crate::editor::table::MAX_COLUMNS);
        right_click(emma_cell.leak(), cx);
        assert!(is_drawn("row-menu", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_rows_in_order(), [emma]);
        });
    }

    #[gpui::test]
    fn a_click_on_a_rows_handle_opens_the_row_menu(cx: &mut TestAppContext) {
        let (workspace, books, [dune, ..]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("row-handle-0", cx);
        assert!(is_drawn("row-menu", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_rows_in_order(), [dune]);
        });
    }

    #[gpui::test]
    fn duplicate_puts_a_copy_after_the_row_and_undo_removes_it(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        right_click("cell-0", cx);
        click("row-menu-duplicate", cx);
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Dune (copy)", "Emma", "Sapiens"]
        );
        assert!(!is_drawn("row-menu", cx));
        cx.simulate_keystrokes("secondary-z");
        cx.run_until_parked();
        assert_eq!(titles(&editor, books, cx), ["Dune", "Emma", "Sapiens"]);
    }

    #[gpui::test]
    fn copied_rows_are_pasted_after_the_row_clicked(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        right_click("cell-0", cx);
        click("row-menu-copy", cx);
        // Sapiens is the third row: its first cell's number is 2 × the
        // columns' count.
        let sapiens_cell = format!("cell-{}", 2 * crate::editor::table::MAX_COLUMNS);
        right_click(sapiens_cell.leak(), cx);
        click("row-menu-paste", cx);
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Emma", "Sapiens", "Dune (copy)"]
        );
    }

    #[gpui::test]
    fn paste_is_greyed_out_without_rows_copied_from_the_database(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        right_click("cell-0", cx);
        assert!(is_drawn("row-menu-paste-disabled", cx));
        assert!(!is_drawn("row-menu-paste", cx));
    }

    #[gpui::test]
    fn delete_moves_the_selected_rows_to_the_bin(cx: &mut TestAppContext) {
        let (workspace, books, [dune, emma, sapiens]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("row-box-0", cx);
        click("row-box-1", cx);
        right_click("cell-0", cx);
        click("row-menu-delete", cx);
        assert_eq!(order(&editor, books, cx), [sapiens]);
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.is_in_trash(dune) && editor.workspace.is_in_trash(emma));
        });
    }

    /// "Notes" with a "Books" view block (its second block) of two rows.
    fn notes_with_books() -> (Workspace, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (books, _) = workspace
            .create_database_view(
                notes,
                1,
                ViewSource::New {
                    title: "Books".into(),
                },
            )
            .unwrap();
        for title in ["Dune", "Emma"] {
            workspace.add_database_row(books, title).unwrap();
        }
        (workspace, notes, books)
    }

    #[gpui::test]
    fn a_right_click_on_a_row_of_a_view_block_opens_the_row_menu_not_the_block_menu(
        cx: &mut TestAppContext,
    ) {
        let (workspace, notes, _) = notes_with_books();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        right_click("cell-0", cx);
        assert!(is_drawn("row-menu", cx));
        assert!(!is_drawn("block-menu", cx));
        editor.read_with(cx, |editor, _| {
            assert!(
                editor.pane.block_selection.is_none(),
                "the block isn't selected"
            );
        });
    }

    #[gpui::test]
    fn a_right_click_elsewhere_in_a_view_block_selects_nothing(cx: &mut TestAppContext) {
        let (workspace, notes, _) = notes_with_books();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        right_click("inline-database-tabs-1", cx);
        assert!(!is_drawn("block-menu", cx));
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.block_selection.is_none());
        });
    }

    #[gpui::test]
    fn a_right_click_on_a_column_header_opens_its_property_menu(cx: &mut TestAppContext) {
        let (workspace, notes, _) = notes_with_books();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        right_click("header-cell-0", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.property_menu.is_some());
            assert!(editor.pane.block_selection.is_none());
        });
    }

    #[gpui::test]
    fn a_right_click_on_a_gallery_card_opens_the_row_menu(cx: &mut TestAppContext) {
        let (mut workspace, books, [_, emma, _]) = books();
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_views(ViewsOwner::Database(books), |views| {
                views.set_view_layout(view, atelier_core::ViewLayout::Gallery)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        right_click("gallery-card-1", cx);
        assert!(is_drawn("row-menu", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_rows_in_order(), [emma]);
        });
    }

    #[gpui::test]
    fn cmd_c_then_cmd_v_on_selected_rows_pastes_copies_after_them(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("row-box-0", cx);
        cx.simulate_keystrokes("secondary-c");
        // Dune unselected, Sapiens selected.
        click("row-box-0", cx);
        click("row-box-2", cx);
        cx.simulate_keystrokes("secondary-v");
        cx.run_until_parked();
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Emma", "Sapiens", "Dune (copy)"]
        );
    }

    #[gpui::test]
    fn cmd_d_duplicates_the_selected_rows(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("row-box-0", cx);
        click("row-box-1", cx);
        cx.simulate_keystrokes("secondary-d");
        cx.run_until_parked();
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Emma", "Dune (copy)", "Emma (copy)", "Sapiens"]
        );
    }

    #[gpui::test]
    fn delete_moves_the_selected_rows_to_the_bin_from_the_keyboard(cx: &mut TestAppContext) {
        let (workspace, books, [_, emma, sapiens]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("row-box-0", cx);
        cx.simulate_keystrokes("backspace");
        cx.run_until_parked();
        assert_eq!(order(&editor, books, cx), [emma, sapiens]);

        // With the row menu open, as its "Delete" line says.
        right_click("cell-0", cx);
        cx.simulate_keystrokes("delete");
        cx.run_until_parked();
        assert_eq!(order(&editor, books, cx), [sapiens]);
        assert!(!is_drawn("row-menu", cx));
    }

    #[gpui::test]
    fn a_click_in_the_text_forgets_the_selected_rows(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        click("row-box-0", cx);
        // Into the page's title, then Backspace: the text loses a letter,
        // the rows stay.
        let title = editor
            .read_with(cx, |editor, _| editor.pane.block_list.bounds_for_item(0))
            .expect("the title is drawn");
        cx.simulate_click(title.center(), Modifiers::none());
        cx.simulate_keystrokes("backspace");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.selected_rows_in_order().is_empty());
            assert_eq!(
                editor
                    .workspace
                    .database(books)
                    .unwrap()
                    .source()
                    .rows()
                    .len(),
                2
            );
        });
    }

    /// Dune holds a "Characters" database with more rows than
    /// `MANY_ROWS_TO_COPY`.
    fn books_with_a_big_inner_database() -> (Workspace, DocumentId, DocumentId) {
        let (mut workspace, books, [dune, ..]) = books();
        let characters = workspace
            .create_sub_database(dune, 1, "Characters")
            .unwrap();
        for number in 0..=atelier_core::MANY_ROWS_TO_COPY {
            workspace
                .add_database_row(characters, format!("Character {number}"))
                .unwrap();
        }
        (workspace, books, dune)
    }

    #[gpui::test]
    fn duplicating_a_row_with_many_inner_rows_asks_first(cx: &mut TestAppContext) {
        let (workspace, books, _) = books_with_a_big_inner_database();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        right_click("cell-0", cx);
        click("row-menu-duplicate", cx);
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Emma", "Sapiens"],
            "nothing is copied before the answer"
        );
        click("duplicate-without-rows", cx);
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Dune (copy)", "Emma", "Sapiens"]
        );
        editor.update(cx, |editor, _| {
            let copy = editor.workspace.database(books).unwrap().source().rows()[1];
            let copied_database = editor.workspace.info(copy).unwrap().children[0];
            editor.workspace.open_database(copied_database);
            assert!(
                editor
                    .workspace
                    .database(copied_database)
                    .unwrap()
                    .source()
                    .rows()
                    .is_empty()
            );
        });
    }

    #[gpui::test]
    fn pasting_rows_with_many_inner_rows_can_copy_everything(cx: &mut TestAppContext) {
        let (workspace, books, _) = books_with_a_big_inner_database();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        right_click("cell-0", cx);
        click("row-menu-copy", cx);
        right_click("cell-0", cx);
        click("row-menu-paste", cx);
        click("duplicate-everything", cx);
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Dune (copy)", "Emma", "Sapiens"]
        );
        editor.read_with(cx, |editor, _| {
            let copy = editor.workspace.database(books).unwrap().source().rows()[1];
            assert_eq!(
                editor.workspace.rows_copied_with(copy),
                atelier_core::MANY_ROWS_TO_COPY + 1
            );
        });
    }

    #[gpui::test]
    fn duplicating_many_selected_rows_asks_first(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        for number in 0..=atelier_core::MANY_ROWS_TO_COPY {
            workspace
                .add_database_row(books, format!("Book {number}"))
                .unwrap();
        }
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        editor.update(cx, |editor, _| {
            let rows = editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .rows()
                .to_vec();
            editor.pane.last_clicked_row = Some((ViewsOwner::Database(books), rows[0]));
            editor.pane.selected_rows = rows;
        });
        cx.simulate_keystrokes("secondary-d");
        cx.run_until_parked();
        assert_eq!(
            order(&editor, books, cx).len(),
            atelier_core::MANY_ROWS_TO_COPY + 1,
            "nothing is copied before the answer"
        );
        assert!(
            !is_drawn("duplicate-without-rows", cx),
            "no database under the rows to leave empty"
        );
        click("duplicate-everything", cx);
        assert_eq!(
            order(&editor, books, cx).len(),
            2 * (atelier_core::MANY_ROWS_TO_COPY + 1)
        );
    }

    // --- Pasting into another database ---------------------------------

    /// "Films" (Alien, Heat) open, and "Books" (Dune, with an "Author"
    /// that Films doesn't have) beside it.
    fn films_and_books() -> (Workspace, DocumentId, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let films = workspace.create_database("Films");
        for title in ["Alien", "Heat"] {
            workspace.add_database_row(films, title).unwrap();
        }
        let books = workspace.create_database("Books");
        let dune = workspace.add_database_row(books, "Dune").unwrap();
        let author = workspace
            .add_property(books, "Author", atelier_core::PropertyType::Text)
            .unwrap();
        workspace
            .set_property_value(
                dune,
                author,
                atelier_core::PropertyValue::Text("Herbert".into()),
            )
            .unwrap();
        (workspace, films, books, dune)
    }

    /// Copies `rows` of `database` as the row menu's "Copy" does.
    fn copy_from(
        editor: &gpui::Entity<Editor>,
        database: DocumentId,
        rows: &[DocumentId],
        cx: &mut VisualTestContext,
    ) {
        editor.update(cx, |editor, cx| {
            editor.copy_rows_to_clipboard(database, rows, cx);
        });
    }

    #[gpui::test]
    fn rows_copied_from_another_database_are_pasted_after_the_row_clicked(cx: &mut TestAppContext) {
        let (workspace, films, books, dune) = films_and_books();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        copy_from(&editor, books, &[dune], cx);
        right_click("cell-0", cx);
        click("row-menu-paste", cx);
        assert_eq!(titles(&editor, films, cx), ["Alien", "Dune", "Heat"]);
        assert_eq!(titles(&editor, books, cx), ["Dune"], "the original stays");
    }

    #[gpui::test]
    fn one_undo_removes_rows_pasted_from_another_database(cx: &mut TestAppContext) {
        let (workspace, films, books, dune) = films_and_books();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        copy_from(&editor, books, &[dune], cx);
        right_click("cell-0", cx);
        click("row-menu-paste", cx);
        cx.simulate_keystrokes("secondary-z");
        cx.run_until_parked();
        assert_eq!(titles(&editor, films, cx), ["Alien", "Heat"]);
    }

    #[gpui::test]
    fn cmd_v_on_selected_rows_pastes_rows_of_another_database(cx: &mut TestAppContext) {
        let (workspace, films, books, dune) = films_and_books();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        copy_from(&editor, books, &[dune], cx);
        click("row-box-1", cx);
        cx.simulate_keystrokes("secondary-v");
        cx.run_until_parked();
        assert_eq!(titles(&editor, films, cx), ["Alien", "Heat", "Dune"]);
    }

    #[gpui::test]
    fn a_paste_names_the_properties_the_database_does_not_show(cx: &mut TestAppContext) {
        let (workspace, films, books, dune) = films_and_books();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        copy_from(&editor, books, &[dune], cx);
        right_click("cell-0", cx);
        click("row-menu-paste", cx);
        editor.read_with(cx, |editor, _| {
            let notice = editor.notice.as_ref().expect("a notice").to_string();
            assert!(notice.contains("Author"), "{notice}");
            assert!(notice.contains("hidden"), "{notice}");
        });
    }

    #[gpui::test]
    fn a_paste_without_unmatched_properties_shows_no_notice(cx: &mut TestAppContext) {
        let (mut workspace, films, books, dune) = films_and_books();
        workspace
            .add_property(films, "Author", atelier_core::PropertyType::Text)
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        copy_from(&editor, books, &[dune], cx);
        right_click("cell-0", cx);
        click("row-menu-paste", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.notice.is_none(), "{:?}", editor.notice);
        });
    }

    #[gpui::test]
    fn paste_is_greyed_out_in_a_locked_database(cx: &mut TestAppContext) {
        let (mut workspace, films, books, dune) = films_and_books();
        workspace.set_database_locked(films, true).unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        copy_from(&editor, books, &[dune], cx);
        right_click("cell-0", cx);
        assert!(is_drawn("row-menu-paste-disabled", cx));
        assert!(!is_drawn("row-menu-paste", cx));
    }

    #[test]
    fn the_notice_lists_the_properties_left_hidden() {
        assert_eq!(unmatched_properties_notice(&[]), None);
        assert_eq!(
            unmatched_properties_notice(&["Author".to_string()]).as_deref(),
            Some("Not matched: Author (kept hidden in the pasted rows)")
        );
        assert_eq!(
            unmatched_properties_notice(&["Author".to_string(), "Rating".to_string()]).as_deref(),
            Some("Not matched: Author, Rating (kept hidden in the pasted rows)")
        );
    }

    // --- Cmd+V with no row selected ------------------------------------

    #[gpui::test]
    fn cmd_v_with_no_row_selected_pastes_rows_at_the_end_of_the_open_database(
        cx: &mut TestAppContext,
    ) {
        let (workspace, films, books, dune) = films_and_books();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        copy_from(&editor, books, &[dune], cx);
        cx.simulate_keystrokes("secondary-v");
        cx.run_until_parked();
        assert_eq!(titles(&editor, films, cx), ["Alien", "Heat", "Dune"]);
        cx.simulate_keystrokes("secondary-z");
        cx.run_until_parked();
        assert_eq!(titles(&editor, films, cx), ["Alien", "Heat"], "one undo");
    }

    #[gpui::test]
    fn cmd_v_with_no_row_selected_pastes_copies_at_the_end_of_the_same_database(
        cx: &mut TestAppContext,
    ) {
        let (workspace, books, [dune, ..]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        copy_from(&editor, books, &[dune], cx);
        cx.simulate_keystrokes("secondary-v");
        cx.run_until_parked();
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Emma", "Sapiens", "Dune (copy)"]
        );
    }

    #[gpui::test]
    fn cmd_v_with_no_row_selected_pastes_nothing_into_a_locked_database(cx: &mut TestAppContext) {
        let (mut workspace, films, books, dune) = films_and_books();
        workspace.set_database_locked(films, true).unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, films, Caret::new(0, 0));
        copy_from(&editor, books, &[dune], cx);
        cx.simulate_keystrokes("secondary-v");
        cx.run_until_parked();
        assert_eq!(titles(&editor, films, cx), ["Alien", "Heat"]);
    }

    #[gpui::test]
    fn cmd_v_on_a_page_that_is_not_a_database_pastes_no_rows(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        let rows = order(&editor, books, cx);
        copy_from(&editor, books, &rows[..1], cx);
        cx.simulate_keystrokes("secondary-v");
        cx.run_until_parked();
        assert_eq!(order(&editor, books, cx), rows, "no row was added");
    }

    // --- A locked database --------------------------------------------

    #[gpui::test]
    fn duplicate_and_paste_still_copy_rows_in_a_locked_database(cx: &mut TestAppContext) {
        let (mut workspace, books, _) = books();
        workspace.set_database_locked(books, true).unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        right_click("cell-0", cx);
        click("row-menu-duplicate", cx);
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Dune (copy)", "Emma", "Sapiens"]
        );
        right_click("cell-0", cx);
        click("row-menu-copy", cx);
        right_click("cell-0", cx);
        click("row-menu-paste", cx);
        assert_eq!(
            titles(&editor, books, cx),
            ["Dune", "Dune (copy)", "Dune (copy)", "Emma", "Sapiens"]
        );
        editor.read_with(cx, |editor, _| {
            assert!(editor.notice.is_none(), "{:?}", editor.notice);
        });
    }
}
