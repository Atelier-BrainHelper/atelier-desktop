//! Locking a database (ADR 0052): the lock button at the top right of a
//! database's page, and the helpers the views use to grey out what a
//! locked database refuses.
//!
//! The core owns the rule (`Workspace::set_database_locked`, and the
//! `DatabaseLocked` error of every refused change). Here the app only
//! asks the question, so a control that would be refused is not offered.

use atelier_core::DocumentId;
use gpui::{AnyElement, Context, CursorStyle, MouseButton, prelude::*, px, svg};

use super::{EditKind, Editor, theme, tooltip};

impl Editor {
    /// Whether `database_id` is a locked database: its views, properties
    /// and cells can't be changed from the views.
    pub(super) fn is_database_locked(&self, database_id: DocumentId) -> bool {
        self.workspace
            .database(database_id)
            .is_some_and(|database| database.is_locked())
    }

    /// Whether the views of `database_id` must not be changed: the
    /// workspace is read-only, or the database is locked. Used for what
    /// changes a view or the database's structure (not the rows).
    pub(super) fn is_view_frozen(&self, database_id: DocumentId) -> bool {
        self.is_read_only() || self.is_database_locked(database_id)
    }

    /// Locks the database, or unlocks it, as one undo step.
    pub(super) fn toggle_database_lock(&mut self, database_id: DocumentId, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        let locked = !self.is_database_locked(database_id);
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.set_database_locked(database_id, locked) {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    /// The lock button of the top bar: only when the open document is a
    /// database. A closed lock means locked; a click toggles it.
    pub(super) fn render_lock_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let database_id = self.history.current_document();
        self.workspace.database(database_id)?;
        let locked = self.is_database_locked(database_id);
        let (icon, tooltip_text) = if locked {
            ("icons/lock.svg", "Unlock database")
        } else {
            ("icons/lock-open.svg", "Lock database")
        };
        let palette = theme::palette(cx);
        let icon_colour = if locked {
            palette.text
        } else {
            palette.text_muted
        };
        let button = gpui::div()
            .id("lock-database-button")
            .debug_selector(|| "lock-database-button".to_string())
            .tooltip(tooltip::plain(tooltip_text))
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            // The bar behind moves the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(svg().path(icon).size(px(16.)).text_color(icon_colour))
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.toggle_database_lock(database_id, cx);
            }));
        Some(button.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, DocumentId, PropertyType, Workspace};
    use gpui::TestAppContext;

    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// A "Books" database with an "Author" column and one row.
    fn books() -> (Workspace, DocumentId) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        workspace
            .add_property(books, "Author", PropertyType::Text)
            .unwrap();
        workspace.add_database_row(books, "Dune").unwrap();
        (workspace, books)
    }

    #[gpui::test]
    fn the_lock_button_of_a_database_page_locks_and_unlocks(cx: &mut TestAppContext) {
        let (workspace, books) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("lock-database-button", cx);
        assert!(editor.read_with(cx, |editor, _| editor.is_database_locked(books)));
        click("lock-database-button", cx);
        assert!(!editor.read_with(cx, |editor, _| editor.is_database_locked(books)));
    }

    #[gpui::test]
    fn an_ordinary_page_has_no_lock_button(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        assert!(!is_drawn("lock-database-button", cx));
    }

    #[gpui::test]
    fn the_view_menu_locks_the_database_and_then_offers_only_to_unlock(cx: &mut TestAppContext) {
        let (workspace, books) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-settings", cx);
        assert!(is_drawn("view-layout-type", cx));
        click("lock-database", cx);
        assert!(editor.read_with(cx, |editor, _| editor.is_database_locked(books)));
        click("view-settings", cx);
        assert!(is_drawn("lock-database", cx), "the way back stays");
        assert!(!is_drawn("view-layout-type", cx));
        assert!(!is_drawn("delete-view-disabled", cx));
        click("lock-database", cx);
        assert!(!editor.read_with(cx, |editor, _| editor.is_database_locked(books)));
    }

    #[gpui::test]
    fn a_locked_table_offers_no_way_to_change_views_or_values(cx: &mut TestAppContext) {
        let (mut workspace, books) = books();
        workspace.set_database_locked(books, true).unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        assert!(!is_drawn("add-view", cx));
        assert!(is_drawn("new-row-button", cx), "pages can still be added");
        // The "Author" cell of the only row: a click edits nothing.
        click("cell-1", cx);
        assert!(editor.read_with(cx, |editor, _| editor.cell_editor.is_none()));
    }

    #[gpui::test]
    fn undo_brings_the_lock_back_off(cx: &mut TestAppContext) {
        let (workspace, books) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("lock-database-button", cx);
        cx.simulate_keystrokes("secondary-z");
        assert!(!editor.read_with(cx, |editor, _| editor.is_database_locked(books)));
    }
}
