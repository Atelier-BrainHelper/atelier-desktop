//! Resizing a database table's columns: the right edge of a header cell
//! can be dragged. The column follows the mouse, kept between the core's
//! `MIN_COLUMN_WIDTH` and `MAX_COLUMN_WIDTH`, and its width is saved in the
//! shown view when the button is released (one undo step). Escape puts it
//! back. Each view keeps its own widths (ADR 0008).

use atelier_core::{
    EditKind, MAX_COLUMN_WIDTH, MIN_COLUMN_WIDTH, Property, PropertyId, View, ViewId, ViewsOwner,
};
use gpui::{Context, MouseDownEvent, Pixels, px};

use super::Editor;
use super::table::default_column_width;

/// A column whose edge is being dragged.
pub(super) struct ColumnResize {
    owner: ViewsOwner,
    view: ViewId,
    property: PropertyId,
    /// Where the mouse was pressed, across the window.
    start_x: Pixels,
    /// The column's width when the drag started.
    start_width: Pixels,
    /// Its width now, shown while dragging.
    width: Pixels,
}

impl ColumnResize {
    /// Whether this is the column of `property`.
    pub(super) fn is_on(&self, property: PropertyId) -> bool {
        self.property == property
    }
}

impl Editor {
    /// How wide a column is drawn in a view: its width being dragged, the
    /// width the view keeps for it, or its type's default width.
    pub(super) fn column_width_in(&self, view: &View, property: &Property) -> Pixels {
        if let Some(resize) = &self.column_resize
            && resize.view == view.id
            && resize.property == property.id
        {
            return resize.width;
        }
        view.column_width(property.id)
            .map_or_else(|| default_column_width(&property.kind), px)
    }

    /// The widths of the shown columns of the open database's shown view,
    /// left to right.
    pub(super) fn shown_column_widths(&self, owner: ViewsOwner) -> Vec<Pixels> {
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return Vec::new();
        };
        let view = self.shown_view(owner, database);
        database
            .source()
            .shown_properties(view)
            .map(|property| self.column_width_in(view, property))
            .collect()
    }

    /// Mouse press on a column's edge: starts resizing it.
    pub(super) fn start_column_resize(
        &mut self,
        owner: ViewsOwner,
        view: ViewId,
        property: PropertyId,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        self.close_fields(cx);
        let Some((shown_view, definition)) = self.owner_view(owner, view).zip(
            self.workspace
                .database(owner.database())
                .and_then(|database| database.source().property(property)),
        ) else {
            return;
        };
        let start_width = self.column_width_in(shown_view, definition);
        self.column_resize = Some(ColumnResize {
            owner,
            view,
            property,
            start_x: event.position.x,
            start_width,
            width: start_width,
        });
        cx.notify();
    }

    /// The mouse moved with the button held: the column follows it, within
    /// the minimum and maximum widths.
    pub(super) fn update_column_resize(&mut self, mouse_x: Pixels, cx: &mut Context<Self>) {
        let Some(resize) = &mut self.column_resize else {
            return;
        };
        let wanted = resize.start_width + (mouse_x - resize.start_x);
        resize.width = wanted.clamp(px(MIN_COLUMN_WIDTH), px(MAX_COLUMN_WIDTH));
        cx.notify();
    }

    /// The button was released: saves the new width in the view, as one
    /// undo step. Returns `false` when no column was being resized.
    pub(super) fn finish_column_resize(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(resize) = self.column_resize.take() else {
            return false;
        };
        cx.notify();
        if resize.width == resize.start_width {
            return true;
        }
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.edit_views(resize.owner, |views| {
            views.set_column_width(resize.view, resize.property, f32::from(resize.width))
        }) {
            self.show_notice(error.to_string());
        }
        true
    }

    /// Escape while resizing: the column keeps its width. Returns `false`
    /// when no column was being resized.
    pub(super) fn cancel_column_resize(&mut self, cx: &mut Context<Self>) -> bool {
        if self.column_resize.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyType, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::editor::test_support::open_editor_on;
    use atelier_core::DocumentId;

    /// A "Books" database with an "Author" column and one row.
    fn books() -> (Workspace, DocumentId, PropertyId) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let author = workspace
            .add_property(books, "Author", PropertyType::Text)
            .unwrap();
        workspace.add_database_row(books, "Dune").unwrap();
        (workspace, books, author)
    }

    /// Drags the right edge of column `column` by `dx` pixels.
    fn drag_edge(column: &'static str, dx: f32, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let start = cx.debug_bounds(column).unwrap().center();
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            point(start.x + px(dx), start.y),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_up(
            point(start.x + px(dx), start.y),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.run_until_parked();
    }

    fn author_width(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        author: PropertyId,
        cx: &mut VisualTestContext,
    ) -> Option<f32> {
        editor.read_with(cx, |editor, _| {
            editor.workspace.database(books).unwrap().views()[0].column_width(author)
        })
    }

    #[gpui::test]
    fn dragging_a_header_edge_resizes_the_column(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        let before = cx.debug_bounds("header-cell-1").unwrap().size.width;
        drag_edge("column-resize-1", 60., cx);
        assert_eq!(
            author_width(&editor, books, author, cx),
            Some(f32::from(before) + 60.)
        );
        let after = cx.debug_bounds("header-cell-1").unwrap().size.width;
        assert_eq!(after, before + px(60.));
        editor.read_with(cx, |editor, _| assert!(editor.property_menu.is_none()));
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(author_width(&editor, books, author, cx), None);
    }

    #[gpui::test]
    fn a_column_stays_between_the_minimum_and_the_maximum(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        drag_edge("column-resize-1", -150., cx);
        assert_eq!(
            author_width(&editor, books, author, cx),
            Some(MIN_COLUMN_WIDTH)
        );
        // A wide window, so the mouse can go far right.
        cx.simulate_resize(gpui::size(px(3000.), px(900.)));
        drag_edge("column-resize-1", 1200., cx);
        assert_eq!(
            author_width(&editor, books, author, cx),
            Some(MAX_COLUMN_WIDTH)
        );
    }

    #[gpui::test]
    fn escape_cancels_a_resize(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.run_until_parked();
        let start = cx.debug_bounds("column-resize-1").unwrap().center();
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            point(start.x + px(50.), start.y),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_keystrokes("escape");
        cx.simulate_mouse_up(
            point(start.x + px(50.), start.y),
            MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(author_width(&editor, books, author, cx), None);
    }
}
