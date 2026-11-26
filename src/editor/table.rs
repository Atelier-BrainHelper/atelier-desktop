//! The table of a database page (ADR 0008): the tabs of its views, a
//! header with the properties, one line per row, and "+ New page" under
//! them, drawn under the database's title.
//!
//! Each view shows the properties it doesn't hide. The editor remembers
//! which view is shown for each database (`Editor::shown_views`); "+" after
//! the tabs adds a view, "New" at the right adds a row.
//!
//! The view tabs, the header, each row and "+ New page" are items of the editor's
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
    Database, DocumentId, EditKind, OptionColor, Property, PropertyId, PropertyType, PropertyValue,
    SelectOptionId, View, ViewId, ViewLayout,
};
use gpui::{
    Anchor, AnyElement, Context, CursorStyle, Div, FontWeight, MouseButton, MouseDownEvent, Pixels,
    SharedString, anchored, deferred, div, prelude::*, px, svg,
};

use super::icon_picker::chosen_icon;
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

/// The icon shown before a property's name, by type (a Lucide icon of
/// `assets/icons/`). The `match` lists every type, with no `_`: a new type
/// won't compile until it gets its icon.
pub(super) fn property_icon_path(kind: &PropertyType) -> &'static str {
    match kind {
        PropertyType::Title => "icons/type.svg",
        PropertyType::Text => "icons/align-left.svg",
        PropertyType::Number { .. } => "icons/hash.svg",
        PropertyType::Select { .. } => "icons/circle-chevron-down.svg",
        PropertyType::MultiSelect { .. } => "icons/list.svg",
        PropertyType::Status { .. } => "icons/circle-dot.svg",
        PropertyType::Checkbox => "icons/square-check.svg",
        PropertyType::Url => "icons/link.svg",
        PropertyType::Email => "icons/at-sign.svg",
        PropertyType::Phone => "icons/phone.svg",
        PropertyType::CreatedTime => "icons/clock.svg",
        PropertyType::LastEditedTime => "icons/history.svg",
    }
}

/// A property type's icon, in the muted color of the header.
pub(super) fn property_icon(kind: &PropertyType) -> AnyElement {
    ui_icon(property_icon_path(kind), PROPERTY_ICON_SIZE)
        .text_color(theme::text_muted())
        .into_any_element()
}

/// A property's icon: the one chosen for it, or else its type's icon.
pub(super) fn property_icon_of(property: &Property, size: f32) -> AnyElement {
    match property.icon.as_ref().and_then(chosen_icon) {
        Some(icon) => div()
            .flex_none()
            .text_size(px(size))
            .child(icon)
            .into_any_element(),
        None => ui_icon(property_icon_path(&property.kind), size)
            .text_color(theme::text_muted())
            .into_any_element(),
    }
}

/// A view's icon: the one chosen for it, or else its layout's icon.
pub(super) fn view_icon(view: &View, size: f32) -> AnyElement {
    match view.icon.as_ref().and_then(chosen_icon) {
        Some(icon) => div()
            .flex_none()
            .text_size(px(size))
            .child(icon)
            .into_any_element(),
        None => ui_icon(layout_icon_path(view.layout), size)
            .text_color(theme::text())
            .into_any_element(),
    }
}

/// Size of a property's icon, in the header and at the top of a row's page.
const PROPERTY_ICON_SIZE: f32 = 15.;

/// An icon of `assets/icons/`, at `size`, colored by `text_color` later.
fn ui_icon(icon_path: &'static str, size: f32) -> gpui::Svg {
    svg().path(icon_path).size(px(size)).flex_none()
}

/// The icon of a view's tab, by layout.
pub(super) fn layout_icon_path(layout: ViewLayout) -> &'static str {
    match layout {
        ViewLayout::Table => "icons/table.svg",
    }
}

/// Height of the view tabs and of the buttons on their right.
const VIEW_TAB_HEIGHT: f32 = 30.;

/// Name of a view added with "+" after the tabs.
const NEW_VIEW_NAME: &str = "Table";

/// Width of the "+" column at the end of the header, which adds a property.
const ADD_COLUMN_WIDTH: f32 = 40.;

/// The full width of the table: its gutter, its shown columns and the "+"
/// column. The editor uses it to stop the sideways scroll at the last
/// column.
pub(super) fn table_width<'database>(
    shown_properties: impl IntoIterator<Item = &'database Property>,
) -> Pixels {
    shown_properties
        .into_iter()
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

    /// The view shown for a database: the one chosen last, or its first
    /// view if none was chosen or the chosen one was removed.
    pub(super) fn shown_view<'database>(
        &self,
        database_id: DocumentId,
        database: &'database Database,
    ) -> &'database View {
        self.shown_views
            .get(&database_id)
            .and_then(|&view_id| database.view(view_id))
            .unwrap_or(&database.views()[0])
    }

    // --- Actions --------------------------------------------------------------

    /// Shows another view of the open database, from its first column.
    pub(super) fn show_view(&mut self, view_id: ViewId, cx: &mut Context<Self>) {
        let Some(database_id) = self.open_database_id() else {
            return;
        };
        self.close_fields(cx);
        self.shown_views.insert(database_id, view_id);
        self.table_scroll_x = px(0.);
        cx.notify();
    }

    /// "+" after the tabs: adds a table view showing every property, and
    /// shows it.
    fn add_view(&mut self, cx: &mut Context<Self>) {
        let Some(database_id) = self.open_database_id() else {
            return;
        };
        self.start_undo_step(EditKind::Other);
        match self.workspace.edit_database(database_id, |database, _| {
            Ok(database.add_view(NEW_VIEW_NAME, ViewLayout::Table))
        }) {
            Ok(view_id) => self.show_view(view_id, cx),
            Err(error) => self.show_notice(error.to_string()),
        }
    }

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

    /// Moves a row to the trash, with its content and sub-pages: it can be
    /// restored into the database from there.
    pub(super) fn delete_table_row(&mut self, row_id: DocumentId, cx: &mut Context<Self>) {
        self.move_page_to_trash(row_id, cx);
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

    /// The tabs of the open database's views (the shown one highlighted),
    /// "+" to add a view, then, at the right, the settings button and
    /// "New", which adds a row.
    pub(super) fn render_view_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(database_id) = self.open_database_id() else {
            return div().into_any_element();
        };
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let shown_view_id = self.shown_view(database_id, database).id;
        let tabs: Vec<AnyElement> = database
            .views()
            .iter()
            .enumerate()
            .map(|(tab_index, view)| {
                let view_id = view.id;
                let is_shown = view_id == shown_view_id;
                div()
                    .id(("view-tab", tab_index))
                    .debug_selector(move || format!("view-tab-{tab_index}"))
                    .h(px(VIEW_TAB_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text())
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::hover()))
                    .when(is_shown, |tab| tab.bg(theme::hover()))
                    .child(view_icon(view, 16.))
                    .child(
                        div()
                            .whitespace_nowrap()
                            .child(SharedString::from(view.name.clone())),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&editor.focus_handle, cx);
                            editor.open_view_tab_menu(database_id, view_id, event.position, cx);
                        }),
                    )
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.show_view(view_id, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let add_view_button = square_button("add-view", "icons/plus.svg", 16.)
            .debug_selector(|| "add-view".into())
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.add_view(cx);
            }));
        // Opens the view menu. The property menu opened from its "Edit
        // properties" is drawn here too, in its place.
        let property_menu_here = self
            .property_menu
            .as_ref()
            .is_some_and(|menu| menu.database == database_id && menu.opened_from_view_menu);
        let view_menu_here = self
            .view_menu
            .as_ref()
            .is_some_and(|menu| menu.database == database_id);
        let floating_menu = if property_menu_here {
            Some(self.render_property_menu(cx))
        } else if view_menu_here {
            self.render_view_menu(cx)
        } else {
            None
        };
        let settings_button = square_button("view-settings", "icons/sliders-horizontal.svg", 18.)
            .debug_selector(|| "view-settings".into())
            .relative()
            .when(floating_menu.is_some(), |button| button.bg(theme::hover()))
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.toggle_view_menu(database_id, cx);
            }))
            .children(floating_menu.map(|floating_menu| {
                // The menu's right edge lines up with the button's.
                div().absolute().top(px(VIEW_TAB_HEIGHT)).right_0().child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopRight)
                            .snap_to_window_with_margin(px(8.))
                            .child(floating_menu),
                    )
                    .with_priority(1),
                )
            }));
        let new_row_button = div()
            .id("new-row-button")
            .debug_selector(|| "new-row-button".into())
            .h(px(VIEW_TAB_HEIGHT))
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(10.))
            .pr(px(12.))
            .rounded(px(8.))
            .bg(theme::new_row_button())
            .text_color(theme::new_row_button_text())
            .font_weight(FontWeight::SEMIBOLD)
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.opacity(0.9))
            .child(ui_icon("icons/plus.svg", 16.).text_color(theme::new_row_button_text()))
            .child("New")
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.add_table_row(cx);
            }));
        div()
            .mt(px(24.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .text_size(px(14.))
            .children(tabs)
            .children(self.render_view_tab_menu(cx))
            .child(add_view_button)
            .child(div().flex_1())
            .child(settings_button)
            .child(div().w(px(8.)))
            .child(new_row_button)
            .into_any_element()
    }

    /// The header: one cell per shown property, its icon and its name (a
    /// click opens the property's menu), then "+" to add a property.
    pub(super) fn render_table_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(database_id) = self.open_database_id() else {
            return div().into_any_element();
        };
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let menu = self.property_menu.as_ref();
        let menu_on = |property: Option<PropertyId>| {
            menu.is_some_and(|menu| {
                menu.database == database_id
                    && menu.property == property
                    && !menu.opened_from_view_menu
            })
        };
        let cells: Vec<AnyElement> = database
            .shown_properties(self.shown_view(database_id, database))
            .enumerate()
            .map(|(column_index, property)| {
                let property_id = property.id;
                let has_menu = menu_on(Some(property_id));
                table_cell(&property.kind)
                    .id(("header-cell", column_index))
                    .relative()
                    .debug_selector(move || format!("header-cell-{column_index}"))
                    .gap(px(6.))
                    .text_color(theme::text_muted())
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::hover()))
                    .when(has_menu, |cell| cell.bg(theme::hover()))
                    .child(property_icon_of(property, PROPERTY_ICON_SIZE))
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
            .relative()
            .w(px(ADD_COLUMN_WIDTH))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .child(ui_icon("icons/plus.svg", 18.).text_color(theme::text_muted()))
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.open_new_property_menu(database_id, cx);
            }))
            .when(has_new_property_menu, |cell| {
                cell.child(self.render_menu_below(cx))
            });
        div()
            .mt(px(8.))
            .ml(px(-GUTTER_WIDTH))
            .flex()
            .flex_row()
            .text_size(px(14.))
            .font_weight(theme::UI_MEDIUM_WEIGHT)
            .child(div().w(px(GUTTER_WIDTH)).flex_none())
            .child(
                // Grows to the window's right edge, so its line runs under
                // the whole width, as the rows' do.
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .border_b_1()
                    .border_color(theme::border())
                    .children(cells)
                    .child(add_column),
            )
            .into_any_element()
    }

    /// The property menu, floating under the header cell it belongs to.
    fn render_menu_below(&self, cx: &mut Context<Self>) -> AnyElement {
        // An absolute box at the cell's bottom-left: the anchor then sits
        // there, wherever the cell's own layout would have put it (its
        // content is centered vertically).
        div()
            .absolute()
            .top(px(ROW_HEIGHT))
            .left_0()
            .child(
                deferred(
                    anchored()
                        .snap_to_window_with_margin(px(8.))
                        .child(self.render_property_menu(cx)),
                )
                .with_priority(1),
            )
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
        let Some(database_id) = self.open_database_id() else {
            return div().into_any_element();
        };
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let row_values = self.workspace.property_values(row_id);
        let cells: Vec<AnyElement> = database
            .shown_properties(self.shown_view(database_id, database))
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
                    .flex_1()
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
        let cell = cell
            .id(("cell", cell_number))
            .debug_selector(move || format!("cell-{cell_number}"));
        let cell = match (&property.kind, value) {
            (PropertyType::Title, _) => {
                let row_info = self.workspace.info(row_id);
                let title =
                    displayed_title(row_info.map_or("", |info| info.title.as_str())).to_string();
                return cell
                    .gap(px(6.))
                    .font_weight(FontWeight::SEMIBOLD)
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
            (_, Some(PropertyValue::Url(address))) => cell.child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .underline()
                    .child(address.clone()),
            ),
            (
                _,
                Some(
                    PropertyValue::Text(text)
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
                // Anchored at the cell's bottom-left through an absolute
                // box: the cell centers its content vertically, and the
                // anchor would follow (see `render_menu_below`).
                cell.relative().bg(theme::hover()).child(
                    div().absolute().top(px(ROW_HEIGHT)).left_0().child(
                        deferred(
                            anchored()
                                .snap_to_window_with_margin(px(8.))
                                .child(self.render_options_menu(cx)),
                        )
                        .with_priority(1),
                    ),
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
                            .child(property_icon_of(property, PROPERTY_ICON_SIZE))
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
            .child(ui_icon("icons/plus.svg", 16.).text_color(theme::text_muted()))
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
        .px(px(8.))
        .rounded(px(6.))
        .bg(background)
        .text_color(text_color)
        .text_size(px(14.))
        .line_height(px(24.))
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

/// A square button holding an icon, muted until hovered: "+" after the view
/// tabs, the view settings.
fn square_button(
    element_id: &'static str,
    icon_path: &'static str,
    icon_size: f32,
) -> gpui::Stateful<Div> {
    div()
        .id(element_id)
        .size(px(VIEW_TAB_HEIGHT))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::hover()))
        .child(ui_icon(icon_path, icon_size).text_color(theme::text_muted()))
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyType, ViewLayout, Workspace};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    /// A "Books" database with an "Author" column and one row, and a second
    /// view, "Short", that hides "Author".
    fn books() -> (Workspace, DocumentId, ViewId, ViewId) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let author = workspace
            .add_property(books, "Author", PropertyType::Text)
            .unwrap();
        workspace.add_database_row(books, "Dune").unwrap();
        let first_view = workspace.database(books).unwrap().views()[0].id;
        let short_view = workspace
            .edit_database(books, |database, _| {
                let short_view = database.add_view("Short", ViewLayout::Table);
                database.set_property_hidden(short_view, author, true)?;
                Ok(short_view)
            })
            .unwrap();
        (workspace, books, first_view, short_view)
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

    #[gpui::test]
    fn a_database_shows_its_first_view_with_every_column(cx: &mut TestAppContext) {
        let (workspace, books, first_view, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        assert!(is_drawn("view-tab-0", cx) && is_drawn("view-tab-1", cx));
        assert!(is_drawn("header-cell-1", cx), "the author column");
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(editor.shown_view(books, database).id, first_view);
        });
    }

    #[gpui::test]
    fn clicking_a_tab_shows_that_view_without_its_hidden_columns(cx: &mut TestAppContext) {
        let (workspace, books, _, short_view) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-tab-1", cx);
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(editor.shown_view(books, database).id, short_view);
        });
        assert!(is_drawn("header-cell-0", cx), "the title column");
        assert!(
            !is_drawn("header-cell-1", cx),
            "author is hidden in this view"
        );
    }

    #[gpui::test]
    fn plus_after_the_tabs_adds_a_view_and_undo_removes_it(cx: &mut TestAppContext) {
        let (workspace, books, first_view, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("add-view", cx);
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(database.views().len(), 3);
            assert_eq!(
                editor.shown_view(books, database).id,
                database.views()[2].id
            );
        });
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(database.views().len(), 2);
            assert_eq!(
                editor.shown_view(books, database).id,
                first_view,
                "the removed view falls back to the first one"
            );
        });
    }

    #[gpui::test]
    fn the_new_button_adds_a_row_and_opens_it(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("new-row-button", cx);
        editor.read_with(cx, |editor, _| {
            let rows = editor.workspace.database(books).unwrap().rows().to_vec();
            assert_eq!(rows.len(), 2);
            assert_eq!(editor.history.current_page(), rows[1]);
        });
    }

    #[gpui::test]
    fn the_options_menu_opens_under_its_cell(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        workspace
            .add_property(books, "Status", PropertyType::status_with_default_options())
            .unwrap();
        workspace.add_database_row(books, "Dune").unwrap();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(900.)));
        // Row 0, column 1: the status cell of "Dune".
        click("cell-1", cx);
        cx.run_until_parked();
        let cell = cx.debug_bounds("cell-1").unwrap();
        let menu = cx.debug_bounds("options-menu").unwrap();
        assert!(menu.top() >= cell.bottom(), "{menu:?} is under {cell:?}");
    }
}
