//! Reordering a database view's columns by dragging: a table's header
//! cell, or a property's line in the view menu's "Property visibility"
//! page (by its handle). Both change the same thing, the view's
//! `property_order`, so each shows the other's order (ADR 0051).
//!
//! A press on a header cell only becomes a drag once the mouse has moved a
//! few pixels: a plain click still opens the property's menu. While
//! dragging, a line shows where the column would land (before another
//! column, or last). Releasing saves the new order in the view as one undo
//! step; Escape puts everything back. The title stays first: it can't be
//! dragged, and nothing lands before it.
//!
//! The places are found among the cells (or lines) drawn in the last
//! frame, which record their bounds in [`ColumnDragBounds`].

use std::{cell::RefCell, rc::Rc};

use atelier_core::{EditKind, PropertyId, View, ViewId, ViewsEditor, ViewsOwner};
use gpui::{Bounds, Context, MouseDownEvent, Pixels, Point, px};

use super::Editor;

/// How far the mouse must move, in pixels, for a press to be a drag.
const DRAG_START_DISTANCE: f32 = 4.;

/// Where a dragged column is being dragged: its header cell (horizontal
/// places) or its line of the view menu (vertical places).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ColumnDragSurface {
    /// A table's header: the columns are side by side.
    Header,
    /// The view menu's list: the properties are one under the other.
    Menu,
}

/// The cells and lines drawn in the last frame, which a dragged column can
/// land between.
pub(super) type ColumnDragBounds =
    Rc<RefCell<Vec<(ColumnDragSurface, ViewsOwner, PropertyId, Bounds<Pixels>)>>>;

/// Where a dragged column would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DropPlace {
    /// Just before this property's column.
    Before(PropertyId),
    /// After the last column.
    Last,
}

/// A column pressed to be dragged.
pub(super) struct ColumnDrag {
    surface: ColumnDragSurface,
    owner: ViewsOwner,
    view: ViewId,
    property: PropertyId,
    start_position: Point<Pixels>,
    /// Whether the mouse moved far enough: a drag, not a click.
    moved: bool,
    /// Where the column would land if released now.
    place: Option<DropPlace>,
}

impl Editor {
    /// Mouse press on a header cell or a menu handle: a drag if the mouse
    /// moves. Nothing in a read-only workspace, or for the title.
    pub(super) fn start_column_drag(
        &mut self,
        surface: ColumnDragSurface,
        owner: ViewsOwner,
        view: ViewId,
        property: PropertyId,
        event: &MouseDownEvent,
    ) {
        if self.is_view_frozen(owner.database()) {
            return;
        }
        let is_title = self
            .workspace
            .database(owner.database())
            .is_none_or(|database| database.source().title_property().id == property);
        if is_title {
            return;
        }
        self.pane.column_drag = Some(ColumnDrag {
            surface,
            owner,
            view,
            property,
            start_position: event.position,
            moved: false,
            place: None,
        });
    }

    /// Whether the press that is ending became a drag, so it isn't a click.
    pub(super) fn press_became_column_drag(&self) -> bool {
        self.pane
            .column_drag
            .as_ref()
            .is_some_and(|drag| drag.moved)
    }

    /// Whether this column of `owner`'s view is being dragged (it fades).
    pub(super) fn is_column_dragged(&self, owner: ViewsOwner, property: PropertyId) -> bool {
        self.pane
            .column_drag
            .as_ref()
            .is_some_and(|drag| drag.moved && drag.owner == owner && drag.property == property)
    }

    /// Where the dragged column of `owner` would land, if one is dragged
    /// on `surface`.
    pub(super) fn column_drop_place(
        &self,
        surface: ColumnDragSurface,
        owner: ViewsOwner,
    ) -> Option<DropPlace> {
        let drag = self.pane.column_drag.as_ref()?;
        (drag.moved && drag.surface == surface && drag.owner == owner)
            .then_some(drag.place)
            .flatten()
    }

    /// The mouse moved with the button held: updates where the column
    /// would land.
    pub(super) fn update_column_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.pane.column_drag else {
            return;
        };
        let place = self.column_place_at(drag.surface, drag.owner, drag.property, position);
        let Some(drag) = &mut self.pane.column_drag else {
            return;
        };
        let distance = position - drag.start_position;
        if distance.x.abs() > px(DRAG_START_DISTANCE) || distance.y.abs() > px(DRAG_START_DISTANCE)
        {
            drag.moved = true;
        }
        if drag.moved {
            crate::haptics::tick_on_new_drop_target(&drag.place, &place, cx);
            drag.place = place;
        }
        cx.notify();
    }

    /// The place meant by the mouse at `position`: before the first other
    /// column (never the title) whose middle is after it, along the
    /// surface's axis, or last.
    fn column_place_at(
        &self,
        surface: ColumnDragSurface,
        owner: ViewsOwner,
        dragged: PropertyId,
        position: Point<Pixels>,
    ) -> Option<DropPlace> {
        let title = self
            .workspace
            .database(owner.database())?
            .source()
            .title_property()
            .id;
        let drawn = self.pane.column_drag_bounds.borrow();
        let mut candidates = drawn
            .iter()
            .filter(|(each_surface, each_owner, property, _)| {
                *each_surface == surface
                    && *each_owner == owner
                    && *property != title
                    && *property != dragged
            })
            .peekable();
        candidates.peek()?;
        let found = candidates.find(|(_, _, _, bounds)| match surface {
            ColumnDragSurface::Header => position.x < bounds.center().x,
            ColumnDragSurface::Menu => position.y < bounds.center().y,
        });
        Some(match found {
            Some(&(_, _, property, _)) => DropPlace::Before(property),
            None => DropPlace::Last,
        })
    }

    /// The button was released: saves the new order in the view, as one
    /// undo step (nothing when the column stays where it was). Returns
    /// `false` when no column was pressed.
    pub(super) fn finish_column_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.pane.column_drag.take() else {
            return false;
        };
        cx.notify();
        let Some(place) = drag.place.filter(|_| drag.moved) else {
            return true;
        };
        let before = match place {
            DropPlace::Before(property) => Some(property),
            DropPlace::Last => None,
        };
        if !self.would_reorder(&drag, before) {
            return true;
        }
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.edit_views(drag.owner, |views| {
            views.move_property(drag.view, drag.property, before)
        }) {
            self.show_notice(error.to_string());
        }
        true
    }

    /// Whether dropping `drag`'s column before `before` changes the view's
    /// order: tried on a copy of the view.
    fn would_reorder(&self, drag: &ColumnDrag, before: Option<PropertyId>) -> bool {
        let Some((database, view)) = self
            .workspace
            .database(drag.owner.database())
            .zip(self.owner_view(drag.owner, drag.view))
        else {
            return false;
        };
        let order_of = |view: &View| -> Vec<PropertyId> {
            database
                .source()
                .ordered_properties(view)
                .map(|property| property.id)
                .collect()
        };
        let mut moved_views = vec![view.clone()];
        let moved = ViewsEditor::new(database.source(), &mut moved_views)
            .move_property(drag.view, drag.property, before)
            .is_ok();
        moved && order_of(view) != order_of(&moved_views[0])
    }

    /// Escape while dragging: the column stays where it was. Returns
    /// `false` when no column was being dragged (a plain press is no drag).
    pub(super) fn cancel_column_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.pane.column_drag.take() else {
            return false;
        };
        cx.notify();
        drag.moved
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, DocumentId, PropertyType, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::editor::test_support::{is_drawn, open_editor_on};

    /// A "Books" database with "Author" and "Year" columns and one row.
    fn books() -> (Workspace, DocumentId, [PropertyId; 3]) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let author = workspace
            .add_property(books, "Author", PropertyType::Text)
            .unwrap();
        let year = workspace
            .add_property(books, "Year", PropertyType::Text)
            .unwrap();
        workspace.add_database_row(books, "Dune").unwrap();
        let title = workspace
            .database(books)
            .unwrap()
            .source()
            .title_property()
            .id;
        (workspace, books, [title, author, year])
    }

    /// The columns of the first view, left to right.
    fn columns(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Vec<PropertyId> {
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            database
                .source()
                .shown_properties(&database.views()[0])
                .map(|property| property.id)
                .collect()
        })
    }

    /// Presses the middle of header cell `from`, moves to `to_x` (across
    /// the window) and releases there, unless `release` is false.
    fn drag_header(from: &'static str, to_x: Pixels, release: bool, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let start = cx.debug_bounds(from).unwrap().center();
        let end = point(to_x, start.y);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        if release {
            cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        }
        cx.run_until_parked();
    }

    /// A little left of the middle of a header cell: before it.
    fn left_of_middle(cell: &'static str, cx: &mut VisualTestContext) -> Pixels {
        cx.debug_bounds(cell).unwrap().center().x - px(10.)
    }

    #[gpui::test]
    fn dragging_a_header_before_another_moves_the_column(cx: &mut TestAppContext) {
        let (workspace, books, [title, author, year]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        let target = left_of_middle("header-cell-1", cx);
        drag_header("header-cell-2", target, true, cx);
        assert_eq!(columns(&editor, books, cx), [title, year, author]);
        assert!(!is_drawn("property-menu", cx), "a drag is not a click");
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            columns(&editor, books, cx),
            [title, author, year],
            "one undo step"
        );
    }

    #[gpui::test]
    fn dragging_a_header_past_the_last_column_sends_it_last(cx: &mut TestAppContext) {
        let (workspace, books, [title, author, year]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        let target = cx.debug_bounds("header-cell-2").unwrap().right() + px(20.);
        drag_header("header-cell-1", target, true, cx);
        assert_eq!(columns(&editor, books, cx), [title, year, author]);
    }

    #[gpui::test]
    fn a_dragged_column_shows_where_it_lands_until_released(cx: &mut TestAppContext) {
        let (workspace, books, [title, author, year]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        let target = left_of_middle("header-cell-1", cx);
        drag_header("header-cell-2", target, false, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.column_drop_place(ColumnDragSurface::Header, ViewsOwner::Database(books)),
                Some(DropPlace::Before(author))
            );
            assert!(editor.is_column_dragged(ViewsOwner::Database(books), year));
        });
        assert_eq!(
            columns(&editor, books, cx),
            [title, author, year],
            "nothing is saved before the release"
        );
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert!(editor.pane.column_drag.is_none()));
        assert_eq!(columns(&editor, books, cx), [title, author, year]);
    }

    #[gpui::test]
    fn the_title_header_cannot_be_dragged_nor_passed(cx: &mut TestAppContext) {
        let (workspace, books, [title, author, year]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        let to_the_right = cx.debug_bounds("header-cell-2").unwrap().right();
        drag_header("header-cell-0", to_the_right, true, cx);
        assert_eq!(columns(&editor, books, cx), [title, author, year]);
        // Dropped on the title's side, a column lands right after it.
        let on_the_title = cx.debug_bounds("header-cell-0").unwrap().left() + px(5.);
        drag_header("header-cell-2", on_the_title, true, cx);
        assert_eq!(columns(&editor, books, cx), [title, year, author]);
    }

    #[gpui::test]
    fn a_column_dropped_where_it_was_saves_nothing(cx: &mut TestAppContext) {
        let (workspace, books, [title, author, year]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        let own_place = cx.debug_bounds("header-cell-1").unwrap().center().x + px(30.);
        drag_header("header-cell-1", own_place, true, cx);
        assert_eq!(columns(&editor, books, cx), [title, author, year]);
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert!(database.views()[0].property_order.is_empty());
        });
    }

    /// Opens the view menu on its "Property visibility" page.
    fn open_property_visibility(cx: &mut VisualTestContext) {
        crate::editor::test_support::click("view-settings", cx);
        crate::editor::test_support::click("view-property-visibility", cx);
    }

    #[gpui::test]
    fn dragging_a_menu_handle_reorders_the_table_columns(cx: &mut TestAppContext) {
        let (workspace, books, [title, author, year]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        open_property_visibility(cx);
        let handle = cx.debug_bounds("view-property-handle-2").unwrap().center();
        let above_author = point(
            handle.x,
            cx.debug_bounds("view-visibility-1").unwrap().top() + px(2.),
        );
        cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(above_author, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.column_drop_place(ColumnDragSurface::Menu, ViewsOwner::Database(books)),
                Some(DropPlace::Before(author))
            );
        });
        cx.simulate_mouse_up(above_author, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(columns(&editor, books, cx), [title, year, author]);
        assert!(is_drawn("view-menu", cx), "the menu stays open");
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(columns(&editor, books, cx), [title, author, year]);
    }

    #[gpui::test]
    fn a_menu_drag_is_not_a_click_on_the_visibility_line(cx: &mut TestAppContext) {
        let (workspace, books, [title, author, year]) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        open_property_visibility(cx);
        let handle = cx.debug_bounds("view-property-handle-1").unwrap().center();
        let below_year = point(
            handle.x,
            cx.debug_bounds("view-visibility-2").unwrap().bottom() - px(2.),
        );
        cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(below_year, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(below_year, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(columns(&editor, books, cx), [title, year, author]);
    }
}
