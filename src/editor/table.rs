//! The table of a database page (ADR 0008): a header with the properties,
//! one line per row, and "+ New page" under them, drawn under the
//! database's title like Notion's table view.
//!
//! The header, each row and "+ New page" are items of the editor's
//! scrolling list (see `ListItem`), right after the title block: only the
//! rows on screen are built, so a database of thousands of rows scrolls as
//! smoothly as a short one.
//!
//! Cells are edited in place (see `cell_editing`): click a text or number
//! to type, a select to choose; a checkbox ticks at once. "+ New page" adds
//! a row and opens it; the "×" left of a row deletes it (Cmd+Z brings it
//! back). The same cells are shown at the top of each row's page
//! ([`Editor::render_page_properties`]). Clicking a column's header opens
//! its menu, and "+" at the end of the header adds a column (see
//! `property_menu`). The table scrolls sideways when it is wider than the
//! window (`Editor::table_scroll_x`).

use atelier_core::{
    DocumentId, EditKind, OptionColor, Property, PropertyId, PropertyType, PropertyValue,
    SelectOptionId,
};
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, Pixels, anchored, deferred, div, prelude::*,
    px,
};

use super::{Editor, displayed_icon, displayed_title};
use crate::theme;

/// Height of the header and of each row, as in Notion.
pub(super) const ROW_HEIGHT: f32 = 34.;

/// Width of the gutter left of each row, holding its delete button.
const GUTTER_WIDTH: f32 = 28.;

/// Used to give each cell its own element id (`row × MAX_COLUMNS + column`).
const MAX_COLUMNS: usize = 1000;

/// Element ids of the properties at the top of a row's page start here, far
/// from the table's cells.
const PAGE_PROPERTY_IDS: usize = usize::MAX / 2;

/// Width of the property names at the top of a row's page.
const PAGE_PROPERTY_NAME_WIDTH: f32 = 160.;

/// The icon shown before a property's name, by type: emoji for now, until
/// the app has its own icons. The `match` lists every type, with no `_`: a
/// new type won't compile until it gets its icon.
pub(super) fn property_icon(kind: &PropertyType) -> &'static str {
    match kind {
        PropertyType::Title => "🔤",
        PropertyType::Text => "📝",
        PropertyType::Number { .. } => "🔢",
        PropertyType::Select { .. } => "🔽",
        PropertyType::MultiSelect { .. } => "🏷️",
        PropertyType::Status { .. } => "🚦",
        PropertyType::Checkbox => "☑️",
        PropertyType::Url => "🔗",
        PropertyType::Email => "✉️",
        PropertyType::Phone => "📞",
        PropertyType::CreatedTime => "🕒",
        PropertyType::LastEditedTime => "🕘",
    }
}

/// Width of the "+" column at the end of the header, which adds a property.
const ADD_COLUMN_WIDTH: f32 = 40.;

/// The full width of the table: its gutter, its columns and the "+"
/// column. The editor uses it to stop the sideways scroll at the last
/// column.
pub(super) fn table_width(properties: &[Property]) -> Pixels {
    properties
        .iter()
        .map(|property| column_width(&property.kind))
        .fold(px(GUTTER_WIDTH + ADD_COLUMN_WIDTH), |width, column| {
            width + column
        })
}

/// How wide a column is, by type: short values get narrow columns.
fn column_width(kind: &PropertyType) -> Pixels {
    match kind {
        PropertyType::Title => px(280.),
        PropertyType::Checkbox => px(100.),
        PropertyType::Number { .. } => px(140.),
        _ => px(200.),
    }
}

/// The name and color of an option of a select, multi-select or status
/// property, `None` if the property has no such option.
fn find_option(kind: &PropertyType, option_id: SelectOptionId) -> Option<(&str, OptionColor)> {
    match kind {
        PropertyType::Select { options } | PropertyType::MultiSelect { options } => options
            .iter()
            .find(|option| option.id == option_id)
            .map(|option| (option.name.as_str(), option.color)),
        PropertyType::Status { options } => options
            .iter()
            .find(|status| status.option.id == option_id)
            .map(|status| (status.option.name.as_str(), status.option.color)),
        _ => None,
    }
}

impl Editor {
    /// The open database: the open page's id, if that page is a database.
    pub(super) fn open_database_id(&self) -> Option<DocumentId> {
        let page_id = self.history.current_page();
        self.workspace.database(page_id).map(|_| page_id)
    }

    // --- Actions --------------------------------------------------------------

    /// "+ New page": adds an empty row at the end and opens it, ready for
    /// its title.
    fn add_table_row(&mut self, cx: &mut Context<Self>) {
        let Some(database_id) = self.open_database_id() else {
            return;
        };
        self.start_undo_step(EditKind::Other);
        if let Ok(row_id) = self.workspace.add_database_row(database_id, "") {
            self.open_page(row_id, cx);
        }
    }

    /// Deletes a row, with its content and sub-pages (Cmd+Z brings it back).
    fn delete_table_row(&mut self, row_id: DocumentId, cx: &mut Context<Self>) {
        self.start_undo_step(EditKind::Other);
        self.workspace.delete_page(row_id);
        cx.notify();
    }

    /// Ticks or unticks a checkbox cell.
    fn toggle_checkbox_cell(
        &mut self,
        row_id: DocumentId,
        property: &Property,
        cx: &mut Context<Self>,
    ) {
        let is_checked = self
            .workspace
            .property_values(row_id)
            .and_then(|values| values.entry(property.id))
            .is_some_and(|entry| entry.value == PropertyValue::Checkbox(true));
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.set_property_value(
            row_id,
            property.id,
            PropertyValue::Checkbox(!is_checked),
        ) {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    // --- Drawing --------------------------------------------------------------

    /// The header: one cell per property, its icon and its name (a click
    /// opens the property's menu), then "+" to add a property.
    pub(super) fn render_table_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(database_id) = self.open_database_id() else {
            return div().into_any_element();
        };
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let menu = self.property_menu.as_ref();
        let menu_on = |property: Option<PropertyId>| {
            menu.is_some_and(|menu| menu.database == database_id && menu.property == property)
        };
        let cells: Vec<AnyElement> = database
            .properties()
            .iter()
            .enumerate()
            .map(|(column_index, property)| {
                let property_id = property.id;
                let has_menu = menu_on(Some(property_id));
                table_cell(&property.kind)
                    .id(("header-cell", column_index))
                    .gap(px(6.))
                    .text_color(theme::text_muted())
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::hover()))
                    .when(has_menu, |cell| cell.bg(theme::hover()))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .child(property_icon(&property.kind)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(property.name.clone()),
                    )
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.open_property_menu(database_id, property_id, cx);
                    }))
                    .when(has_menu, |cell| cell.child(self.render_menu_below(cx)))
                    .into_any_element()
            })
            .collect();
        let has_new_property_menu = menu_on(None);
        let add_column = div()
            .id("add-property")
            .w(px(ADD_COLUMN_WIDTH))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(18.))
            .text_color(theme::text_muted())
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .child("+")
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.open_new_property_menu(database_id, cx);
            }))
            .when(has_new_property_menu, |cell| {
                cell.child(self.render_menu_below(cx))
            });
        div()
            .mt(px(24.))
            .ml(px(-GUTTER_WIDTH))
            .flex()
            .flex_row()
            .text_size(px(14.))
            .child(div().w(px(GUTTER_WIDTH)).flex_none())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .border_t_1()
                    .border_b_1()
                    .border_color(theme::border())
                    .children(cells)
                    .child(add_column),
            )
            .into_any_element()
    }

    /// The property menu, floating under the header cell it belongs to.
    fn render_menu_below(&self, cx: &mut Context<Self>) -> AnyElement {
        deferred(
            anchored().snap_to_window_with_margin(px(8.)).child(
                div()
                    .pt(px(ROW_HEIGHT))
                    .child(self.render_property_menu(cx)),
            ),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// One row: a delete button in the gutter (shown on hover), then one
    /// cell per property.
    pub(super) fn render_table_row(
        &self,
        row_index: usize,
        row_id: DocumentId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(database) = self
            .open_database_id()
            .and_then(|database_id| self.workspace.database(database_id))
        else {
            return div().into_any_element();
        };
        let row_values = self.workspace.property_values(row_id);
        let cells: Vec<AnyElement> = database
            .properties()
            .iter()
            .enumerate()
            .map(|(column_index, property)| {
                let value =
                    row_values.and_then(|values| database.visible_value(values, property.id));
                let cell_number = row_index * MAX_COLUMNS + column_index;
                self.render_cell(
                    table_cell(&property.kind),
                    cell_number,
                    row_id,
                    property,
                    value,
                    cx,
                )
            })
            .collect();

        let delete_button = div()
            .id(("table-row-delete", row_index))
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .text_color(theme::text_muted().opacity(0.))
            .group_hover("table-row", |style| style.text_color(theme::text_muted()))
            .hover(|style| style.bg(theme::hover()).text_color(theme::danger()))
            .cursor(CursorStyle::PointingHand)
            .child("×")
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.delete_table_row(row_id, cx);
            }));

        div()
            .id(("table-row", row_index))
            .group("table-row")
            .ml(px(-GUTTER_WIDTH))
            .flex()
            .flex_row()
            .text_size(px(14.))
            .child(
                div()
                    .w(px(GUTTER_WIDTH))
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(delete_button),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .border_b_1()
                    .border_color(theme::border())
                    .children(cells)
                    .child(div().w(px(ADD_COLUMN_WIDTH)).flex_none()),
            )
            .into_any_element()
    }

    /// One cell of a row, drawn inside `cell` (a table cell, or the value
    /// area of a row page's property) according to its property's type.
    /// Clicking it starts editing it; the edited cell shows a text field or
    /// its options menu.
    fn render_cell(
        &self,
        cell: Div,
        cell_number: usize,
        row_id: DocumentId,
        property: &Property,
        value: Option<&PropertyValue>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let property_id = property.id;
        let is_edited = self.is_editing(row_id, property_id);
        if is_edited && property.is_edited_as_text() {
            return self.render_cell_text_field(cell, cx);
        }
        let cell = cell.id(("cell", cell_number));
        let cell = match (&property.kind, value) {
            (PropertyType::Title, _) => {
                let row_info = self.workspace.info(row_id);
                let title =
                    displayed_title(row_info.map_or("", |info| info.title.as_str())).to_string();
                return cell
                    .gap(px(6.))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::hover()))
                    .child(div().flex_none().child(displayed_icon(row_info)))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.close_fields(cx);
                        editor.open_page(row_id, cx);
                    }))
                    .into_any_element();
            }
            (PropertyType::Checkbox, value) => {
                let is_checked = value == Some(&PropertyValue::Checkbox(true));
                let checkbox_property = property.clone();
                return cell
                    .cursor(CursorStyle::PointingHand)
                    .child(checkbox(is_checked))
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.close_fields(cx);
                        editor.toggle_checkbox_cell(row_id, &checkbox_property, cx);
                    }))
                    .into_any_element();
            }
            // Computed from the page's dates, which aren't kept yet.
            (PropertyType::CreatedTime | PropertyType::LastEditedTime, _) => {
                return cell.into_any_element();
            }
            (PropertyType::Number { format }, Some(PropertyValue::Number(number))) => {
                cell.justify_end().child(format.display(*number))
            }
            (kind, Some(PropertyValue::Select(option_id) | PropertyValue::Status(option_id))) => {
                let is_status = matches!(kind, PropertyType::Status { .. });
                cell.children(
                    find_option(kind, *option_id)
                        .map(|(name, color)| option_pill(name, color, is_status)),
                )
            }
            (kind, Some(PropertyValue::MultiSelect(option_ids))) => {
                cell.gap(px(4.))
                    .children(option_ids.iter().filter_map(|&option_id| {
                        find_option(kind, option_id)
                            .map(|(name, color)| option_pill(name, color, false))
                    }))
            }
            (
                _,
                Some(
                    PropertyValue::Text(text)
                    | PropertyValue::Url(text)
                    | PropertyValue::Email(text)
                    | PropertyValue::Phone(text),
                ),
            ) => cell.child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(text.clone()),
            ),
            // An empty cell, or a value its column doesn't show.
            _ => cell,
        };
        cell.cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.start_cell_edit(row_id, property_id, cx);
            }))
            .when(is_edited, |cell| {
                cell.bg(theme::hover()).child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(8.))
                            .child(div().pt(px(ROW_HEIGHT)).child(self.render_options_menu(cx))),
                    )
                    .with_priority(1),
                )
            })
            .into_any_element()
    }

    /// The properties of a row, at the top of its page under the title: one
    /// line per property (its icon and name, then its value), edited like
    /// the table's cells. Empty for a page that isn't a row.
    pub(super) fn render_page_properties(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row_id = self.history.current_page();
        let database_id = self.workspace.info(row_id)?.parent?;
        let database = self.workspace.database(database_id)?;
        let row_values = self.workspace.property_values(row_id);
        let lines: Vec<AnyElement> = database
            .properties()
            .iter()
            .enumerate()
            // The title is the page's own title, just above.
            .filter(|(_, property)| property.kind != PropertyType::Title)
            .map(|(column_index, property)| {
                let value =
                    row_values.and_then(|values| database.visible_value(values, property.id));
                let value_area = div()
                    .flex_1()
                    .min_w_0()
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .flex_row()
                    .items_center()
                    .px(px(8.))
                    .rounded(px(4.))
                    .overflow_hidden();
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .text_size(px(14.))
                    .child(
                        div()
                            .w(px(PAGE_PROPERTY_NAME_WIDTH))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_color(theme::text_muted())
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .child(property_icon(&property.kind)),
                            )
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(property.name.clone()),
                            ),
                    )
                    .child(self.render_cell(
                        value_area,
                        PAGE_PROPERTY_IDS + column_index,
                        row_id,
                        property,
                        value,
                        cx,
                    ))
                    .into_any_element()
            })
            .collect();
        if lines.is_empty() {
            return None;
        }
        Some(
            div()
                .pt(px(8.))
                .pb(px(12.))
                .mb(px(8.))
                .border_b_1()
                .border_color(theme::border())
                .children(lines)
                .into_any_element(),
        )
    }

    /// "+ New page", under the last row.
    pub(super) fn render_new_table_row(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("table-new-row")
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .border_b_1()
            .border_color(theme::border())
            .text_size(px(14.))
            .text_color(theme::text_muted())
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .child("+")
            .child("New page")
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.add_table_row(cx);
            }))
            .into_any_element()
    }
}

/// An empty cell of the width of its column, with a border on its right.
fn table_cell(kind: &PropertyType) -> gpui::Div {
    div()
        .w(column_width(kind))
        .h(px(ROW_HEIGHT))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .px(px(8.))
        .overflow_hidden()
        .border_r_1()
        .border_color(theme::border())
}

/// A select or multi-select option, as a colored pill. A status shows a
/// dot before its name, as in Notion.
pub(super) fn option_pill(name: &str, color: OptionColor, is_status: bool) -> AnyElement {
    let (background, text_color) = theme::option_colors(color);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(6.))
        .rounded(px(if is_status { 10. } else { 3. }))
        .bg(background)
        .text_color(text_color)
        .text_size(px(13.))
        .line_height(px(20.))
        .whitespace_nowrap()
        .when(is_status, |pill| {
            pill.child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(text_color.opacity(0.7)),
            )
        })
        .child(name.to_string())
        .into_any_element()
}

/// A checkbox cell's box, ticked or not.
fn checkbox(is_checked: bool) -> AnyElement {
    div()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .text_size(px(12.))
        .when(is_checked, |checkbox| {
            checkbox
                .bg(theme::accent())
                .text_color(theme::background())
                .child("✓")
        })
        .when(!is_checked, |checkbox| {
            checkbox.border_1().border_color(theme::text_muted())
        })
        .into_any_element()
}
