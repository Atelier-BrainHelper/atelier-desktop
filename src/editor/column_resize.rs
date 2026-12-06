//! Resizing a database table's columns: the right edge of a header cell
//! can be dragged. The column follows the mouse, kept between the core's
//! `MIN_COLUMN_WIDTH` and `MAX_COLUMN_WIDTH`, and its width is saved in the
//! shown view when the button is released (one undo step). Escape puts it
//! back. Each view keeps its own widths (ADR 0008).
//!
//! A double click on the edge fits the column to its content: the widest
//! of its header and of its cells in the rows the view shows (filtered,
//! not only those on screen), plus a little room, within the same limits.
//! Each value is measured as the table draws it (a title with its icon,
//! pills for options, a date's label…), with the sizes `table` draws with.

use atelier_core::{
    CalendarDate, DocumentId, EditKind, MAX_COLUMN_WIDTH, MIN_COLUMN_WIDTH, Property, PropertyId,
    PropertyType, PropertyValue, View, ViewId, ViewsOwner,
};
use gpui::{Context, FontWeight, Hsla, MouseDownEvent, Pixels, TextRun, Window, font, px};

use super::table::{
    CELL_PADDING_X, CHECKBOX_SIZE, HEADER_ICON_GAP, MULTI_SELECT_PILL_GAP, PILL_DOT_GAP,
    PILL_DOT_SIZE, PILL_PADDING_X, PROPERTY_ICON_SIZE, TABLE_TEXT_SIZE, TITLE_ICON_GAP,
    default_column_width, find_option,
};
use super::{Editor, displayed_title};
use crate::theme;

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
        if let Some(resize) = &self.pane.column_resize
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
        if self.is_view_frozen(owner.database()) {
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
        self.pane.column_resize = Some(ColumnResize {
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
        let Some(resize) = &mut self.pane.column_resize else {
            return;
        };
        let wanted = resize.start_width + (mouse_x - resize.start_x);
        resize.width = wanted.clamp(px(MIN_COLUMN_WIDTH), px(MAX_COLUMN_WIDTH));
        cx.notify();
    }

    /// The button was released: saves the new width in the view, as one
    /// undo step. Returns `false` when no column was being resized.
    pub(super) fn finish_column_resize(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(resize) = self.pane.column_resize.take() else {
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

    /// Double click on a column's edge: fits the column to the widest of
    /// its header and its shown cells, plus a little room, and saves the
    /// width in the view (one undo step).
    pub(super) fn fit_column_to_content(
        &mut self,
        owner: ViewsOwner,
        view: ViewId,
        property: PropertyId,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        self.close_fields(cx);
        let Some(definition) = self
            .workspace
            .database(owner.database())
            .and_then(|database| database.source().property(property))
            .cloned()
        else {
            return;
        };
        let header_width = px(PROPERTY_ICON_SIZE + HEADER_ICON_GAP)
            + text_width(&definition.name, FontWeight::NORMAL, window);
        let widest_content = self
            .shown_rows(owner)
            .into_iter()
            .map(|row| self.cell_content_width(owner.database(), row, &definition, window))
            .fold(header_width, Pixels::max);
        // Cell padding on both sides, its 1 px right border, then the room.
        let fitted = (widest_content + px(2. * CELL_PADDING_X + 1. + theme::COLUMN_FIT_ROOM))
            .ceil()
            .clamp(px(MIN_COLUMN_WIDTH), px(MAX_COLUMN_WIDTH));
        let current = self
            .owner_view(owner, view)
            .map(|shown_view| self.column_width_in(shown_view, &definition));
        if current == Some(fitted) {
            return;
        }
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.edit_views(owner, |views| {
            views.set_column_width(view, property, f32::from(fitted))
        }) {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    /// How wide a row's cell of `property` (of database `database_id`) is
    /// drawn without being cut: the content only, without the cell's
    /// padding.
    fn cell_content_width(
        &self,
        database_id: DocumentId,
        row: DocumentId,
        property: &Property,
        window: &Window,
    ) -> Pixels {
        let measure = |text: &str| text_width(text, FontWeight::NORMAL, window);
        let pill = |name: &str, is_status: bool| {
            let dot = if is_status {
                PILL_DOT_SIZE + PILL_DOT_GAP
            } else {
                0.
            };
            px(2. * PILL_PADDING_X + dot) + measure(name)
        };
        if property.kind == PropertyType::Title {
            let info = self.workspace.info(row);
            let title = displayed_title(info.map_or("", |info| info.title.as_str()));
            // The row's icon is drawn at the text's size.
            return px(TABLE_TEXT_SIZE + TITLE_ICON_GAP)
                + text_width(title, FontWeight::SEMIBOLD, window);
        }
        if property.kind == PropertyType::Checkbox {
            return px(CHECKBOX_SIZE);
        }
        let Some(database) = self.workspace.database(database_id) else {
            return px(0.);
        };
        let value = self
            .workspace
            .property_values(row)
            .and_then(|values| database.source().visible_value(values, property.id));
        match (&property.kind, value) {
            (PropertyType::Number { format }, Some(PropertyValue::Number(number))) => {
                measure(&format.display(*number))
            }
            (kind, Some(PropertyValue::Select(option_id) | PropertyValue::Status(option_id))) => {
                let is_status = matches!(kind, PropertyType::Status { .. });
                find_option(kind, *option_id).map_or(px(0.), |(name, _)| pill(name, is_status))
            }
            (kind, Some(PropertyValue::MultiSelect(option_ids))) => {
                let pills: Vec<Pixels> = option_ids
                    .iter()
                    .filter_map(|&option_id| find_option(kind, option_id))
                    .map(|(name, _)| pill(name, false))
                    .collect();
                let gaps = px(MULTI_SELECT_PILL_GAP) * pills.len().saturating_sub(1) as f32;
                pills.into_iter().fold(gaps, |total, width| total + width)
            }
            (
                _,
                Some(
                    PropertyValue::Text(text)
                    | PropertyValue::Url(text)
                    | PropertyValue::Email(text)
                    | PropertyValue::Phone(text),
                ),
            ) => measure(text),
            (_, Some(date @ PropertyValue::Date { .. })) => {
                measure(&date.date_label(CalendarDate::today()).unwrap_or_default())
            }
            // Empty, or not drawn (created and edited times).
            _ => px(0.),
        }
    }

    /// Escape while resizing: the column keeps its width. Returns `false`
    /// when no column was being resized.
    pub(super) fn cancel_column_resize(&mut self, cx: &mut Context<Self>) -> bool {
        if self.pane.column_resize.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }
}

/// How wide `text` is drawn on one line in a table, at `weight`.
fn text_width(text: &str, weight: FontWeight, window: &Window) -> Pixels {
    if text.is_empty() {
        return px(0.);
    }
    let mut table_font = font(theme::UI_FONT_FAMILY);
    table_font.weight = weight;
    let run = TextRun {
        len: text.len(),
        font: table_font,
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.to_string().into(), px(TABLE_TEXT_SIZE), &[run], None)
        .width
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

    /// Double-clicks the right edge of column `column`, as the mouse does:
    /// a first click, then a second press counted as the second click.
    fn double_click_edge(column: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let at = cx.debug_bounds(column).unwrap().center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.simulate_event(gpui::MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
        });
        cx.run_until_parked();
    }

    /// Gives the first row ("Dune") this author.
    fn set_author(
        editor: &gpui::Entity<Editor>,
        author: PropertyId,
        name: &str,
        cx: &mut VisualTestContext,
    ) {
        editor.update(cx, |editor, cx| {
            let dune = editor.shown_rows(ViewsOwner::Database(editor.pane.shown_page))[0];
            editor
                .workspace
                .set_property_value(dune, author, atelier_core::PropertyValue::Text(name.into()))
                .unwrap();
            cx.notify();
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_double_click_on_an_edge_fits_the_column_to_its_longest_value(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        set_author(&editor, author, "Frank Herbert", cx);
        double_click_edge("column-resize-1", cx);
        let fitted = author_width(&editor, books, author, cx).expect("a width is saved");
        set_author(&editor, author, "Frank Herbert and Brian Herbert", cx);
        double_click_edge("column-resize-1", cx);
        let wider = author_width(&editor, books, author, cx).unwrap();
        assert!(wider > fitted, "{wider} fits a longer name than {fitted}");
        let drawn = cx.debug_bounds("header-cell-1").unwrap().size.width;
        assert_eq!(drawn, px(wider));
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            author_width(&editor, books, author, cx),
            Some(fitted),
            "one undo step"
        );
    }

    #[gpui::test]
    fn a_fitted_column_is_never_narrower_than_its_header(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        double_click_edge("column-resize-1", cx);
        let empty_fit = author_width(&editor, books, author, cx).unwrap();
        editor.update(cx, |editor, cx| {
            editor
                .workspace
                .edit_database(books, |database, rows| {
                    database.source_mut().rename_property(
                        author,
                        "Author, translator and illustrator".to_string(),
                        rows.iter_mut(),
                    )
                })
                .unwrap();
            cx.notify();
        });
        double_click_edge("column-resize-1", cx);
        let long_name_fit = author_width(&editor, books, author, cx).unwrap();
        assert!(empty_fit >= MIN_COLUMN_WIDTH);
        assert!(long_name_fit > empty_fit);
    }

    #[gpui::test]
    fn a_fitted_column_stays_under_the_maximum(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        set_author(&editor, author, &"Herbert ".repeat(200), cx);
        double_click_edge("column-resize-1", cx);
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
