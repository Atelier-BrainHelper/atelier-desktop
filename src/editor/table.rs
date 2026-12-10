//! The table of a database page (ADR 0008): the tabs of its views, a
//! header with the properties, one line per row, and "+ New page" under
//! them, drawn under the database's title.
//!
//! Each view shows the properties it doesn't hide. The editor remembers
//! which view is shown for each database (`Editor::shown_views`); "+" after
//! the tabs opens the menu that adds a view (see `view_menu`), "New" at the
//! right adds a row.
//!
//! The view tabs, the header, each row and "+ New page" are items of the editor's
//! scrolling list (see `ListItem`), right after the title block: only the
//! rows on screen are built, so a database of thousands of rows scrolls as
//! smoothly as a short one.
//!
//! Cells are edited in place (see `cell_editing`): click a text or number
//! to type, a select to choose; a checkbox ticks at once. "+ New page" adds
//! a row and edits its title right there; "New" at the top adds one and
//! opens it. Left of each row, a ⋮⋮ handle drags it and a box selects it
//! (see `row_selection`). The same cells are shown at the top of each row's page
//! ([`Editor::render_page_properties`]). Clicking a column's header opens
//! its menu, and "+" at the end of the header adds a column (see
//! `property_menu`). The table scrolls sideways when it is wider than the
//! window (`Editor::table_scroll_x`).
//!
//! Everything here is drawn for a given database (the open page, or later
//! a database shown inside a page), never for "the open page" implicitly.

use atelier_core::{
    CalendarDate, Database, DocumentId, EditKind, OptionColor, Property, PropertyId, PropertyType,
    PropertyValue, SelectOptionId, View, ViewId, ViewLayout, ViewsOwner,
};
use gpui::{
    Anchor, AnyElement, ClickEvent, Context, CursorStyle, Div, FontWeight, MouseButton,
    MouseDownEvent, Pixels, SharedString, anchored, canvas, deferred, div, prelude::*, px,
    relative, svg,
};

use super::column_drag::{ColumnDragSurface, DropPlace};
use super::icon_picker::chosen_icon;
use super::{Editor, displayed_title};
use crate::theme;

/// Height of the header and of each row.
pub(super) const ROW_HEIGHT: f32 = 34.;
/// From one table row's top to the next one's: its cells and the line
/// under them. Every row is this tall, so a view block can tell which of
/// its rows are on screen without measuring them.
pub(super) const ROW_PITCH: f32 = ROW_HEIGHT + 1.;

/// Width of the gutter left of each row, holding its drag handle and its
/// selection box.
pub(super) const GUTTER_WIDTH: f32 = 48.;

/// Where a cell is drawn: what `render_cell` needs besides its property
/// and value.
#[derive(Clone, Copy)]
pub(super) struct CellPlace {
    /// Its element id (`row × MAX_COLUMNS + column` in a table).
    pub(super) number: usize,
    /// The table's views; `None` on the row's own page, where a cell has
    /// no table (no Shift ranges).
    pub(super) owner: Option<ViewsOwner>,
    /// The row the cell belongs to.
    pub(super) row: DocumentId,
}

/// Side of the selection box left of a row, and of the header's.
const ROW_BOX_SIZE: f32 = 16.;

// The sizes inside a table's cells. Fitting a column to its content
// (`column_resize`) measures with them, so drawing and measuring agree.

/// Size of a table's text.
pub(super) const TABLE_TEXT_SIZE: f32 = 14.;
/// Space between a cell's edges and its content, left and right.
pub(super) const CELL_PADDING_X: f32 = 8.;
/// Space between a header's property icon and its name.
pub(super) const HEADER_ICON_GAP: f32 = 6.;
/// Space between a row's icon and its title, in the title cell.
pub(super) const TITLE_ICON_GAP: f32 = 6.;
/// Space between an option pill's edges and its name, left and right.
pub(super) const PILL_PADDING_X: f32 = 8.;
/// Side of a status pill's dot, and the space after it.
pub(super) const PILL_DOT_SIZE: f32 = 7.;
pub(super) const PILL_DOT_GAP: f32 = 5.;
/// Space between the pills of a multi-select cell.
pub(super) const MULTI_SELECT_PILL_GAP: f32 = 4.;
/// Side of a checkbox.
pub(super) const CHECKBOX_SIZE: f32 = 16.;

/// Used to give each cell its own element id (`row × MAX_COLUMNS + column`).
pub(super) const MAX_COLUMNS: usize = 1000;

/// Element ids of the properties at the top of a row's page start here, far
/// from the table's cells.
const PAGE_PROPERTY_IDS: usize = usize::MAX / 2;

/// Width of the property names at the top of a row's page.
const PAGE_PROPERTY_NAME_WIDTH: f32 = 160.;
/// Space above and below a value at the top of a row's page, between its
/// lines of options when they wrap.
const PAGE_PROPERTY_VALUE_PADDING_Y: f32 = 5.;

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
        PropertyType::Date => "icons/calendar.svg",
    }
}

/// A property's icon: the one chosen for it, or else its type's icon.
pub(super) fn property_icon_of(property: &Property, size: f32, cx: &gpui::App) -> AnyElement {
    match property.icon.as_ref().and_then(chosen_icon) {
        Some(icon) => div()
            .flex_none()
            .text_size(px(size))
            .child(icon)
            .into_any_element(),
        None => ui_icon(property_icon_path(&property.kind), size)
            .text_color(theme::palette(cx).text_muted)
            .into_any_element(),
    }
}

/// A view's icon: the one chosen for it, or else its layout's icon.
pub(super) fn view_icon(view: &View, size: f32, cx: &gpui::App) -> AnyElement {
    match view.icon.as_ref().and_then(chosen_icon) {
        Some(icon) => div()
            .flex_none()
            .text_size(px(size))
            .child(icon)
            .into_any_element(),
        None => ui_icon(layout_icon_path(view.layout), size)
            .text_color(theme::palette(cx).text)
            .into_any_element(),
    }
}

/// Size of a property's icon, in the header and at the top of a row's page.
pub(super) const PROPERTY_ICON_SIZE: f32 = 15.;

/// An icon of `assets/icons/`, at `size`, colored by `text_color` later.
pub(super) fn ui_icon(icon_path: &'static str, size: f32) -> gpui::Svg {
    svg().path(icon_path).size(px(size)).flex_none()
}

/// The icon of a view's tab, by layout.
pub(super) fn layout_icon_path(layout: ViewLayout) -> &'static str {
    match layout {
        ViewLayout::Table => "icons/table.svg",
        ViewLayout::Gallery => "icons/layout-grid.svg",
        ViewLayout::Board { .. } => "icons/square-kanban.svg",
    }
}

/// Height of the view tabs and of the buttons on their right.
const VIEW_TAB_HEIGHT: f32 = 30.;

/// Width of the "+" column at the end of the header, which adds a property.
const ADD_COLUMN_WIDTH: f32 = 40.;

/// The full width of the table: its gutter, its shown columns and the "+"
/// column. The editor uses it to stop the sideways scroll at the last
/// column.
pub(super) fn table_width(column_widths: impl IntoIterator<Item = Pixels>) -> Pixels {
    column_widths
        .into_iter()
        .fold(px(GUTTER_WIDTH + ADD_COLUMN_WIDTH), |width, column| {
            width + column
        })
}

/// How wide a column is until it is resized, by type: short values get
/// narrow columns.
pub(super) fn default_column_width(kind: &PropertyType) -> Pixels {
    match kind {
        PropertyType::Title => px(280.),
        PropertyType::Checkbox => px(100.),
        PropertyType::Number { .. } => px(140.),
        _ => px(200.),
    }
}

impl Editor {
    /// The colour of a date value with a reminder: accent while it is to
    /// come, red once it has rung. `None` without a reminder.
    fn reminder_color(&self, value: &PropertyValue, cx: &gpui::App) -> Option<gpui::Hsla> {
        let default_time = self.workspace.settings().default_reminder_time;
        let rings_at = value.date()?.rings_at(default_time)?;
        let palette = theme::palette(cx);
        Some(if rings_at <= CalendarDate::now() {
            palette.danger
        } else {
            palette.accent
        })
    }
}

/// The name and color of an option of a select, multi-select or status
/// property, `None` if the property has no such option.
pub(super) fn find_option(
    kind: &PropertyType,
    option_id: SelectOptionId,
) -> Option<(&str, OptionColor)> {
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
        let page_id = self.pane.shown_page;
        self.workspace.database(page_id).map(|_| page_id)
    }

    /// The view shown for a database or a view block: the one chosen last,
    /// or its first view if none was chosen or the chosen one was removed.
    /// A view block shows its own views (ADR 0023); `database` is only used
    /// if the block can't be found (its page isn't loaded).
    pub(super) fn shown_view<'shown>(
        &'shown self,
        owner: ViewsOwner,
        database: &'shown Database,
    ) -> &'shown View {
        let views = self.workspace.views(owner).unwrap_or(database.views());
        self.shown_views
            .get(&owner)
            .and_then(|&view_id| views.iter().find(|view| view.id == view_id))
            .or(views.first())
            .unwrap_or(&database.views()[0])
    }

    /// A view of a database or of a view block, by its id.
    pub(super) fn owner_view(&self, owner: ViewsOwner, view: ViewId) -> Option<&View> {
        self.workspace
            .views(owner)?
            .iter()
            .find(|candidate| candidate.id == view)
    }

    // --- Actions --------------------------------------------------------------

    /// How far a database's table is scrolled sideways.
    pub(super) fn table_scroll_x(&self, owner: ViewsOwner) -> Pixels {
        self.pane
            .table_scroll_x
            .get(&owner)
            .copied()
            .unwrap_or(px(0.))
    }

    /// Shows another view of a database, from its first column.
    pub(super) fn show_view(&mut self, owner: ViewsOwner, view_id: ViewId, cx: &mut Context<Self>) {
        self.close_fields(cx);
        self.shown_views.insert(owner, view_id);
        self.pane.table_scroll_x.remove(&owner);
        cx.notify();
    }

    /// "+ New page" under the rows: adds an empty row at the end and edits
    /// its title right there, in the table (the page doesn't open).
    pub(super) fn add_table_row_in_place(&mut self, owner: ViewsOwner, cx: &mut Context<Self>) {
        let database_id = owner.database();
        self.close_fields(cx);
        self.start_undo_step(EditKind::Other);
        let Ok(row_id) = self.workspace.add_database_row(database_id, "") else {
            return;
        };
        self.give_new_row_its_filter_values(owner, row_id);
        self.keep_new_row_in_view_block(owner, row_id);
        let title = self
            .workspace
            .database(database_id)
            .map(|database| database.source().title_property().id);
        if let Some(title) = title {
            self.start_cell_edit(row_id, title, cx);
        }
        cx.notify();
    }

    /// "New" right of the view tabs: adds an empty row at the end and opens
    /// it in the side panel, ready for its title.
    pub(super) fn add_table_row(&mut self, owner: ViewsOwner, cx: &mut Context<Self>) {
        let database_id = owner.database();
        self.start_undo_step(EditKind::Other);
        if let Ok(row_id) = self.workspace.add_database_row(database_id, "") {
            self.give_new_row_its_filter_values(owner, row_id);
            self.keep_new_row_in_view_block(owner, row_id);
            self.open_row_from(Some(owner), row_id, cx);
        }
    }

    /// Gives a row just added the values the shown view's filters ask for
    /// (see `Database::values_for_new_row`), so the view doesn't hide it
    /// right away. Part of the row's undo step.
    pub(super) fn give_new_row_its_filter_values(&mut self, owner: ViewsOwner, row_id: DocumentId) {
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return;
        };
        let values = database
            .source()
            .values_for_new_row(self.shown_view(owner, database), CalendarDate::today());
        for (property, value) in values {
            if let Err(error) = self.workspace.set_property_value(row_id, property, value) {
                self.show_notice(error.to_string());
            }
        }
    }

    // --- Drawing --------------------------------------------------------------

    /// The tabs of a database's views (the shown one highlighted), "+" to
    /// add a view, then, at the right, the settings button and "New", which
    /// adds a row.
    pub(super) fn render_view_tabs(&self, owner: ViewsOwner, cx: &mut Context<Self>) -> AnyElement {
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let shown_view = self.shown_view(owner, database);
        let shown_view_id = shown_view.id;
        // The view's filters and sorts, as chips under the tabs.
        let mut setting_chips = self.render_filter_chips(owner, database, shown_view, cx);
        setting_chips.extend(self.render_sort_chips(owner, database, shown_view, cx));
        let tabs: Vec<AnyElement> = self
            .workspace
            .views(owner)
            .unwrap_or(database.views())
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
                    .text_color(theme::palette(cx).text)
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .when(is_shown, |tab| tab.bg(theme::palette(cx).hover))
                    .child(view_icon(view, 16., cx))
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
                            editor.open_view_tab_menu(owner, view_id, event.position, cx);
                        }),
                    )
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.show_view(owner, view_id, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let new_view_menu = self
            .is_new_view_menu_open(owner)
            .then(|| self.render_view_menu(cx))
            .flatten();
        let add_view_button = square_button("add-view", "icons/plus.svg", 16., cx)
            .debug_selector(|| "add-view".into())
            .relative()
            .when(new_view_menu.is_some(), |button| {
                button.bg(theme::palette(cx).hover)
            })
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.toggle_new_view_menu(owner, cx);
            }))
            .children(new_view_menu.map(|new_view_menu| {
                // The menu opens under "+", its left edge on the button's.
                div().absolute().top(px(VIEW_TAB_HEIGHT)).left_0().child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .snap_to_window_with_margin(px(8.))
                            .child(new_view_menu),
                    )
                    .with_priority(1),
                )
            }));
        // Opens the view menu. The property menu opened from its "Edit
        // properties" is drawn here too, in its place.
        let property_menu_here = self
            .property_menu
            .as_ref()
            .is_some_and(|menu| menu.owner == owner && menu.opened_from_view_menu);
        let view_menu_here = self
            .view_menu
            .as_ref()
            .is_some_and(|menu| menu.owner == owner)
            && !self.is_new_view_menu_open(owner);
        let floating_menu = if property_menu_here {
            Some(self.render_property_menu(cx))
        } else if view_menu_here {
            self.render_view_menu(cx)
        } else {
            None
        };
        let settings_button =
            square_button("view-settings", "icons/sliders-horizontal.svg", 18., cx)
                .debug_selector(|| "view-settings".into())
                .relative()
                .when(floating_menu.is_some(), |button| {
                    button.bg(theme::palette(cx).hover)
                })
                .on_click(cx.listener(move |editor, _, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.toggle_view_menu(owner, cx);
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
            .bg(theme::palette(cx).cta)
            .text_color(theme::palette(cx).cta_text)
            .font_weight(FontWeight::SEMIBOLD)
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.opacity(0.9))
            .child(ui_icon("icons/plus.svg", 16.).text_color(theme::palette(cx).cta_text))
            .child("New")
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.add_table_row(owner, cx);
            }));
        let selected_count = self.selected_rows_in(database_id).len();
        // A read-only workspace keeps its views, rows and properties as
        // they are.
        let read_only = self.is_read_only();
        let frozen = self.is_view_frozen(database_id);
        let bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .text_size(px(14.))
            .when(selected_count == 0, |bar| {
                bar.children(tabs)
                    .children(self.render_view_tab_menu(cx))
                    .when(!frozen, |bar| bar.child(add_view_button))
            })
            .when(selected_count > 0, |bar| {
                bar.child(self.render_selection_actions(selected_count, cx))
            })
            .child(div().flex_1())
            .when(!read_only, |bar| {
                bar.child(settings_button)
                    .child(div().w(px(8.)))
                    .child(new_row_button)
            });
        let chips_row = (!setting_chips.is_empty()).then(|| {
            div()
                .mt(px(8.))
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(setting_chips)
        });
        div()
            .mt(px(24.))
            .flex()
            .flex_col()
            .child(bar)
            .children(chips_row)
            .into_any_element()
    }

    /// The header: one cell per shown property, its icon and its name (a
    /// click opens the property's menu), then "+" to add a property.
    pub(super) fn render_table_header(
        &self,
        owner: ViewsOwner,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let menu = self.property_menu.as_ref();
        let menu_on = |property: Option<PropertyId>| {
            menu.is_some_and(|menu| {
                menu.owner == owner && menu.property == property && !menu.opened_from_view_menu
            })
        };
        let shown_view = self.shown_view(owner, database);
        let view_id = shown_view.id;
        let shown_columns: Vec<&Property> =
            database.source().shown_properties(shown_view).collect();
        let last_column = shown_columns.len().saturating_sub(1);
        let drop_place = self.column_drop_place(ColumnDragSurface::Header, owner);
        let column_bounds = self.pane.column_drag_bounds.clone();
        let cells: Vec<AnyElement> = shown_columns
            .into_iter()
            .enumerate()
            .map(|(column_index, property)| {
                let property_id = property.id;
                // The line showing where a dragged column would land: at
                // this cell's left edge, or its right one for the last.
                let drop_line_left = drop_place == Some(DropPlace::Before(property_id));
                let drop_line_right =
                    drop_place == Some(DropPlace::Last) && column_index == last_column;
                let drop_line = |at_left: bool| {
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .when(at_left, |line| line.left(px(-1.5)))
                        .when(!at_left, |line| line.right(px(-1.5)))
                        .w(px(theme::COLUMN_DROP_LINE_WIDTH))
                        .rounded(px(2.))
                        .bg(theme::palette(cx).accent)
                };
                let cell_bounds = column_bounds.clone();
                let has_menu = menu_on(Some(property_id));
                let is_resized = self
                    .pane
                    .column_resize
                    .as_ref()
                    .is_some_and(|resize| resize.is_on(property_id));
                // The right edge: dragging it resizes the column.
                let resize_edge = div()
                    .id(("column-resize", column_index))
                    .debug_selector(move || format!("column-resize-{column_index}"))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(px(6.))
                    .cursor(CursorStyle::ResizeLeftRight)
                    .child(
                        div()
                            .ml_auto()
                            .w(px(2.))
                            .h_full()
                            .when(is_resized, |line| line.bg(theme::palette(cx).accent))
                            .hover(|line| line.bg(theme::palette(cx).accent)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&editor.focus_handle, cx);
                            if event.click_count == 2 {
                                editor.fit_column_to_content(
                                    owner,
                                    view_id,
                                    property_id,
                                    window,
                                    cx,
                                );
                            } else {
                                editor.start_column_resize(owner, view_id, property_id, event, cx);
                            }
                        }),
                    );
                let column_width = self.column_width_in(shown_view, property);
                table_cell(column_width, cx)
                    .id(("header-cell", column_index))
                    .relative()
                    .debug_selector(move || format!("header-cell-{column_index}"))
                    .gap(px(HEADER_ICON_GAP))
                    .text_color(theme::palette(cx).text_muted)
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .when(has_menu, |cell| cell.bg(theme::palette(cx).hover))
                    .child(property_icon_of(property, PROPERTY_ICON_SIZE, cx))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(property.name.clone()),
                    )
                    .when(self.is_column_dragged(owner, property_id), |cell| {
                        cell.opacity(0.4)
                    })
                    .when(drop_line_left, |cell| cell.child(drop_line(true)))
                    .when(drop_line_right, |cell| cell.child(drop_line(false)))
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                cell_bounds.borrow_mut().push((
                                    ColumnDragSurface::Header,
                                    owner,
                                    property_id,
                                    bounds,
                                ))
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    // A press can become a drag of the column.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, event: &MouseDownEvent, _, _| {
                            editor.start_column_drag(
                                ColumnDragSurface::Header,
                                owner,
                                view_id,
                                property_id,
                                event,
                            );
                        }),
                    )
                    .on_click(cx.listener(move |editor, click, window, cx| {
                        if editor.press_became_column_drag() {
                            return;
                        }
                        window.focus(&editor.focus_handle, cx);
                        if editor.click_closed_its_property_menu(owner, Some(property_id), click) {
                            return;
                        }
                        editor.open_property_menu(owner, property_id, cx);
                    }))
                    // A right-click opens the property's menu too.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |editor, _, window, cx| {
                            cx.stop_propagation();
                            window.focus(&editor.focus_handle, cx);
                            editor.open_property_menu(owner, property_id, cx);
                        }),
                    )
                    .when(has_menu, |cell| {
                        cell.child(self.render_menu_below(column_width, cx))
                    })
                    .when(!self.is_view_frozen(database_id), |cell| {
                        cell.child(resize_edge)
                    })
                    .into_any_element()
            })
            .collect();
        let has_new_property_menu = menu_on(None);
        let add_column = div()
            .id("add-property")
            .debug_selector(|| "add-property".to_string())
            .relative()
            .w(px(ADD_COLUMN_WIDTH))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(ui_icon("icons/plus.svg", 18.).text_color(theme::palette(cx).text_muted))
            .on_click(cx.listener(move |editor, click, window, cx| {
                window.focus(&editor.focus_handle, cx);
                if editor.click_closed_its_property_menu(owner, None, click) {
                    return;
                }
                editor.open_new_property_menu(owner, cx);
            }))
            .when(has_new_property_menu, |cell| {
                cell.child(self.render_menu_below(px(ADD_COLUMN_WIDTH), cx))
            });
        div()
            .mt(px(8.))
            .ml(px(-GUTTER_WIDTH))
            .flex()
            .flex_row()
            .text_size(px(TABLE_TEXT_SIZE))
            .font_weight(theme::UI_MEDIUM_WEIGHT)
            .group("table-header")
            .child(
                div()
                    .w(px(GUTTER_WIDTH))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(self.render_select_all_box(owner, cx)),
            )
            .child(
                // Grows to the window's right edge, so its line runs under
                // the whole width, as the rows' do.
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .border_b_1()
                    .border_color(theme::palette(cx).stroke)
                    .children(cells)
                    .when(!self.is_view_frozen(database_id), |header| {
                        header.child(add_column)
                    }),
            )
            .into_any_element()
    }

    /// The property menu, floating centred under the header cell it
    /// belongs to (`cell_width` wide), a little below it. Near the window's edges it slides
    /// back inside.
    fn render_menu_below(&self, cell_width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        // An absolute box under the cell, shifted so that the menu's middle
        // meets the cell's: the anchor then sits there, wherever the cell's
        // own layout would have put it (its content is centered vertically).
        let centring_shift = (cell_width - px(theme::MENU_WIDTH)) / 2.;
        div()
            .absolute()
            .top(px(ROW_HEIGHT + theme::HEADER_MENU_GAP))
            .left(centring_shift)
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
        owner: ViewsOwner,
        row_index: usize,
        row_id: DocumentId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let row_values = self.workspace.property_values(row_id);
        let shown_view = self.shown_view(owner, database);
        let cells: Vec<AnyElement> = database
            .source()
            .shown_properties(shown_view)
            .enumerate()
            .map(|(column_index, property)| {
                let value = row_values
                    .and_then(|values| database.source().visible_value(values, property.id));
                let cell_number = row_index * MAX_COLUMNS + column_index;
                let property_id = property.id;
                // A press on a cell can start dragging its row, except in the
                // edited cell, where it places the caret or selects text.
                let cell = table_cell(self.column_width_in(shown_view, property), cx).when(
                    !self.is_editing(row_id, property_id),
                    |cell| {
                        cell.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                                editor.press_row_cell(owner, row_id, event, cx);
                            }),
                        )
                    },
                );
                let place = CellPlace {
                    number: cell_number,
                    owner: Some(owner),
                    row: row_id,
                };
                self.render_cell(cell, place, property, value, cx)
            })
            .collect();

        let is_selected = self.is_row_selected(row_id);
        let any_selected = !self.pane.selected_rows.is_empty();
        // Shift held over a box: the rows a click would add, lightly.
        let is_previewed = !is_selected && self.is_row_previewed(row_id);
        // A read-only workspace keeps its order: no handle to drag the rows.
        // A sorted view has one: moving a row removes the sort.
        let handle_slot = div().w(px(18.)).h(px(24.)).flex_none();
        let handle = if self.is_view_frozen(owner.database()) {
            handle_slot.into_any_element()
        } else {
            div()
                .id(("row-handle", row_index))
                .debug_selector(move || format!("row-handle-{row_index}"))
                .w(px(18.))
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .opacity(0.)
                .group_hover("table-row", |style| style.opacity(1.))
                .hover(|style| style.bg(theme::palette(cx).hover))
                .cursor(CursorStyle::OpenHand)
                .child(
                    svg()
                        .path("icons/drag-handle.svg")
                        .w(px(theme::DRAG_HANDLE_DOTS_WIDTH))
                        .h(px(theme::DRAG_HANDLE_DOTS_HEIGHT))
                        .text_color(theme::palette(cx).icon),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&editor.focus_handle, cx);
                        editor.start_row_drag(owner, row_id, event, cx);
                    }),
                )
                // A click without a drag opens the row menu.
                .on_click(cx.listener(move |editor, click: &gpui::ClickEvent, _, cx| {
                    if editor.press_became_row_drag() {
                        return;
                    }
                    editor.open_row_menu(owner, row_id, click.position(), cx);
                }))
                .into_any_element()
        };
        let selection_box = div()
            .id(("row-box", row_index))
            .debug_selector(move || format!("row-box-{row_index}"))
            .size(px(ROW_BOX_SIZE + 6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .when(
                !is_selected && !any_selected && !is_previewed,
                |selection_box| {
                    selection_box
                        .opacity(0.)
                        .group_hover("table-row", |style| style.opacity(1.))
                },
            )
            .child(
                div()
                    .when(is_previewed, |preview| preview.opacity(0.5))
                    .child(checkbox(is_selected || is_previewed, cx)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(move |editor, hovered: &bool, _, cx| {
                editor.hover_row_box(owner, row_id, *hovered, cx);
            }))
            .on_click(cx.listener(move |editor, click: &ClickEvent, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.click_row_box(owner, row_id, click.modifiers().shift, cx);
            }));

        // The line showing where dragged rows would land: above this row,
        // or below it when it is the last one.
        let (drop_line_above, drop_line_below) = self.row_drop_lines(owner, row_index);
        let drop_line = |at_top: bool| {
            div()
                .absolute()
                .when(at_top, |line| line.top(px(-1.5)))
                .when(!at_top, |line| line.bottom(px(-1.5)))
                .left(px(GUTTER_WIDTH))
                .right_0()
                .h(px(3.))
                .rounded(px(2.))
                .bg(theme::palette(cx).accent)
        };
        let row_bounds = self.pane.table_row_bounds.clone();

        div()
            .id(("table-row", row_index))
            .group("table-row")
            .relative()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&editor.focus_handle, cx);
                    editor.open_row_menu(owner, row_id, event.position, cx);
                }),
            )
            .ml(px(-GUTTER_WIDTH))
            .flex()
            .flex_row()
            .text_size(px(TABLE_TEXT_SIZE))
            .when(self.is_row_dragged(row_id), |row| row.opacity(0.4))
            .child(
                div()
                    .w(px(GUTTER_WIDTH))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(handle)
                    .child(selection_box),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .border_b_1()
                    .border_color(theme::palette(cx).stroke)
                    .when(is_selected, |cells| {
                        cells.bg(theme::palette(cx).accent_wash())
                    })
                    .when(is_previewed, |cells| {
                        cells.bg(theme::palette(cx).accent_preview_wash())
                    })
                    .children(cells)
                    .child(div().w(px(ADD_COLUMN_WIDTH)).flex_none()),
            )
            .when(drop_line_above, |row| row.child(drop_line(true)))
            .when(drop_line_below, |row| row.child(drop_line(false)))
            .child(
                canvas(
                    move |bounds, _, _| row_bounds.borrow_mut().push((row_id, bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }

    /// One cell of a row, drawn inside `cell` (a table cell, the value
    /// area of a row page's property, or a card's edited value) according
    /// to its property's type. Clicking it starts editing it; the edited
    /// cell shows a text field or its options menu.
    pub(super) fn render_cell(
        &self,
        cell: Div,
        place: CellPlace,
        property: &Property,
        value: Option<&PropertyValue>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let CellPlace {
            number: cell_number,
            owner,
            row: row_id,
        } = place;
        let property_id = property.id;
        // A locked database's values can't be changed from its views.
        let frozen = owner.is_some_and(|owner| self.is_database_locked(owner.database()));
        let is_edited = self.is_editing(row_id, property_id);
        let is_typed = property.kind == PropertyType::Title
            || (property.is_edited_as_text() && property.kind != PropertyType::Date);
        if is_edited && is_typed {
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
                    .gap(px(TITLE_ICON_GAP))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .child(
                        self.render_row_icon(row_id, ("row-icon", cell_number), cx)
                            .debug_selector(move || format!("row-icon-{cell_number}")),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        if editor.press_became_row_drag() {
                            return;
                        }
                        window.focus(&editor.focus_handle, cx);
                        editor.close_fields(cx);
                        editor.open_row_from(owner, row_id, cx);
                    }))
                    .into_any_element();
            }
            (PropertyType::Checkbox, value) => {
                let is_checked = value == Some(&PropertyValue::Checkbox(true));
                return cell
                    .child(checkbox(is_checked, cx))
                    .when(!frozen, |cell| {
                        cell.cursor(CursorStyle::PointingHand).on_click(cx.listener(
                            move |editor, click: &ClickEvent, window, cx| {
                                if editor.press_became_row_drag() {
                                    return;
                                }
                                window.focus(&editor.focus_handle, cx);
                                editor.close_fields(cx);
                                let extend = click.modifiers().shift;
                                editor.click_checkbox_cell(owner, row_id, property_id, extend, cx);
                            },
                        ))
                    })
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
                        .map(|(name, color)| option_pill(name, color, is_status, cx)),
                )
            }
            (kind, Some(PropertyValue::MultiSelect(option_ids))) => cell
                .gap(px(MULTI_SELECT_PILL_GAP))
                .children(option_ids.iter().filter_map(|&option_id| {
                    find_option(kind, option_id)
                        .map(|(name, color)| option_pill(name, color, false, cx))
                })),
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
            (_, Some(date @ PropertyValue::Date { .. })) => cell.child(
                div()
                    // A date with a reminder stands out, red once rung.
                    .when_some(self.reminder_color(date, cx), |label, color| {
                        label.text_color(color)
                    })
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(date.date_label(CalendarDate::today()).unwrap_or_default()),
            ),
            // An empty cell, or a value its column doesn't show.
            _ => cell,
        };
        cell.when(!frozen, |cell| {
            cell.cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .on_click(cx.listener(move |editor, _, window, cx| {
                    if editor.press_became_row_drag() {
                        return;
                    }
                    window.focus(&editor.focus_handle, cx);
                    editor.start_cell_edit(row_id, property_id, cx);
                }))
        })
        .when(is_edited, |cell| {
            // Anchored at the cell's bottom-left through an absolute
            // box: the cell centers its content vertically, and the
            // anchor would follow (see `render_menu_below`).
            cell.relative().bg(theme::palette(cx).hover).child(
                div().absolute().top(relative(1.)).left_0().child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(8.))
                            .child(self.render_cell_popover(cx)),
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
        let row_id = self.pane.shown_page;
        let database_id = self.workspace.info(row_id)?.parent?;
        let database = self.workspace.database(database_id)?;
        let row_values = self.workspace.property_values(row_id);
        let lines: Vec<AnyElement> = database
            .source()
            .properties()
            .iter()
            .enumerate()
            // The title is the page's own title, just above.
            .filter(|(_, property)| property.kind != PropertyType::Title)
            .map(|(column_index, property)| {
                let value = row_values
                    .and_then(|values| database.source().visible_value(values, property.id));
                // Unlike a table's cell, a page's value grows: its options
                // wrap onto more lines.
                let value_area = div()
                    .flex_1()
                    .min_w_0()
                    .min_h(px(ROW_HEIGHT))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .px(px(8.))
                    .py(px(PAGE_PROPERTY_VALUE_PADDING_Y))
                    .rounded(px(4.))
                    .overflow_hidden();
                div()
                    .flex()
                    .flex_row()
                    // The name stays on the value's first line.
                    .items_start()
                    .text_size(px(14.))
                    .child(
                        div()
                            .w(px(PAGE_PROPERTY_NAME_WIDTH))
                            .h(px(ROW_HEIGHT))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_color(theme::palette(cx).text_muted)
                            .child(property_icon_of(property, PROPERTY_ICON_SIZE, cx))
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
                        CellPlace {
                            number: PAGE_PROPERTY_IDS + column_index,
                            owner: None,
                            row: row_id,
                        },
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
                .border_color(theme::palette(cx).stroke)
                .children(lines)
                .into_any_element(),
        )
    }

    /// "+ New page", under the last row.
    pub(super) fn render_new_table_row(
        &self,
        owner: ViewsOwner,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id("table-new-row")
            .debug_selector(|| "table-new-row".into())
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .border_b_1()
            .border_color(theme::palette(cx).stroke)
            .text_size(px(14.))
            .text_color(theme::palette(cx).text_muted)
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(ui_icon("icons/plus.svg", 16.).text_color(theme::palette(cx).text_muted))
            .child("New page")
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.add_table_row_in_place(owner, cx);
            }))
            .into_any_element()
    }
}

/// An empty cell of the width of its column, with a border on its right.
fn table_cell(width: Pixels, cx: &gpui::App) -> gpui::Div {
    div()
        .w(width)
        .h(px(ROW_HEIGHT))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .px(px(CELL_PADDING_X))
        .overflow_hidden()
        .border_r_1()
        .border_color(theme::palette(cx).stroke)
}

/// A select or multi-select option, as a colored pill. A status shows a
/// dot before its name.
pub(super) fn option_pill(
    name: &str,
    color: OptionColor,
    is_status: bool,
    cx: &gpui::App,
) -> AnyElement {
    let (background, text_color) = theme::palette(cx).option_colors(color);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(PILL_DOT_GAP))
        .px(px(PILL_PADDING_X))
        .rounded(px(6.))
        .bg(background)
        .text_color(text_color)
        .text_size(px(TABLE_TEXT_SIZE))
        .line_height(px(24.))
        .whitespace_nowrap()
        .when(is_status, |pill| {
            pill.child(
                div()
                    .size(px(PILL_DOT_SIZE))
                    .rounded_full()
                    .bg(text_color.opacity(0.7)),
            )
        })
        .child(name.to_string())
        .into_any_element()
}

/// A checkbox cell's box, ticked or not.
pub(super) fn checkbox(is_checked: bool, cx: &gpui::App) -> AnyElement {
    div()
        .size(px(CHECKBOX_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .text_size(px(12.))
        .when(is_checked, |checkbox| {
            checkbox
                .bg(theme::palette(cx).check)
                .text_color(theme::palette(cx).white)
                .child("✓")
        })
        .when(!is_checked, |checkbox| {
            checkbox
                .border_1()
                .border_color(theme::palette(cx).stroke_strong)
        })
        .into_any_element()
}

impl Editor {
    /// The header's box: selects every row, or none. Shown when the mouse
    /// is over the header, and while rows are selected.
    fn render_select_all_box(&self, owner: ViewsOwner, cx: &mut Context<Self>) -> AnyElement {
        let database_id = owner.database();
        let selected_count = self.selected_rows_in(database_id).len();
        let row_count = self
            .workspace
            .database(database_id)
            .map_or(0, |database| database.source().rows().len());
        let all_selected = row_count > 0 && selected_count == row_count;
        div()
            .id("select-all-rows")
            .debug_selector(|| "select-all-rows".into())
            .size(px(ROW_BOX_SIZE + 6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .when(selected_count == 0, |selection_box| {
                selection_box
                    .opacity(0.)
                    .group_hover("table-header", |style| style.opacity(1.))
            })
            .child(checkbox(all_selected, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.toggle_all_rows(database_id, cx);
            }))
            .into_any_element()
    }

    /// In place of the view tabs while rows are selected: how many, and
    /// "Delete".
    fn render_selection_actions(
        &self,
        selected_count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = format!("{selected_count} selected");
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(VIEW_TAB_HEIGHT))
            .child(
                div()
                    .px(px(10.))
                    .text_color(theme::palette(cx).accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label),
            )
            .when(!self.is_read_only(), |actions| {
                actions.child(
                    div()
                        .id("delete-selected-rows")
                        .debug_selector(|| "delete-selected-rows".into())
                        .h(px(VIEW_TAB_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .rounded(px(8.))
                        .text_color(theme::palette(cx).danger)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::palette(cx).hover))
                        .child(
                            ui_icon("icons/trash-2.svg", 16.).text_color(theme::palette(cx).danger),
                        )
                        .child("Delete")
                        .on_click(cx.listener(|editor, _, window, cx| {
                            window.focus(&editor.focus_handle, cx);
                            editor.delete_selected_rows(cx);
                        })),
                )
            })
            .into_any_element()
    }
}

/// A square button holding an icon, muted until hovered: "+" after the view
/// tabs, the view settings.
fn square_button(
    element_id: &'static str,
    icon_path: &'static str,
    icon_size: f32,
    cx: &gpui::App,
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
        .hover(|style| style.bg(theme::palette(cx).hover))
        .child(ui_icon(icon_path, icon_size).text_color(theme::palette(cx).text_muted))
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyType, ViewLayout, Workspace};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::icon_picker::IconTarget;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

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
            .edit_views(ViewsOwner::Database(books), |views| {
                let short_view = views.add_view("Short", ViewLayout::Table);
                views.set_property_hidden(short_view, author, true)?;
                Ok(short_view)
            })
            .unwrap();
        (workspace, books, first_view, short_view)
    }

    #[gpui::test]
    fn a_database_shows_its_first_view_with_every_column(cx: &mut TestAppContext) {
        let (workspace, books, first_view, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        assert!(is_drawn("view-tab-0", cx) && is_drawn("view-tab-1", cx));
        assert!(is_drawn("header-cell-1", cx), "the author column");
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(
                editor.shown_view(ViewsOwner::Database(books), database).id,
                first_view
            );
        });
    }

    #[gpui::test]
    fn clicking_a_tab_shows_that_view_without_its_hidden_columns(cx: &mut TestAppContext) {
        let (workspace, books, _, short_view) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-tab-1", cx);
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(
                editor.shown_view(ViewsOwner::Database(books), database).id,
                short_view
            );
        });
        assert!(is_drawn("header-cell-0", cx), "the title column");
        assert!(
            !is_drawn("header-cell-1", cx),
            "author is hidden in this view"
        );
    }

    #[gpui::test]
    fn plus_after_the_tabs_asks_the_layout_and_name_then_undo_removes_the_view(
        cx: &mut TestAppContext,
    ) {
        let (workspace, books, first_view, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("add-view", cx);
        assert!(is_drawn("new-view-gallery", cx), "the layouts are offered");
        cx.simulate_input("Covers");
        click("new-view-gallery", cx);
        assert!(!is_drawn("view-menu", cx));
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(database.views().len(), 3);
            let added = &database.views()[2];
            assert_eq!(added.name, "Covers");
            assert_eq!(added.layout, ViewLayout::Gallery);
            assert_eq!(
                editor.shown_view(ViewsOwner::Database(books), database).id,
                added.id
            );
        });
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(database.views().len(), 2);
            assert_eq!(
                editor.shown_view(ViewsOwner::Database(books), database).id,
                first_view,
                "the removed view falls back to the first one"
            );
        });
    }

    #[gpui::test]
    fn enter_in_the_new_view_menu_adds_a_table_named_after_its_layout(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("add-view", cx);
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            let added = &database.views()[2];
            assert_eq!(added.name, "Table");
            assert_eq!(added.layout, ViewLayout::Table);
        });
    }

    #[gpui::test]
    fn arrows_in_the_new_view_menu_pick_the_layout_while_typing_names_it(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("add-view", cx);
        cx.simulate_input("Sprint");
        // Table, Gallery, Board: down twice reaches Board, up comes back
        // to Gallery, and down from Board would go round to Table.
        cx.simulate_keystrokes("down down up");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            let added = &database.views()[2];
            assert_eq!(added.name, "Sprint");
            assert_eq!(added.layout, ViewLayout::Gallery);
        });
    }

    #[gpui::test]
    fn closing_the_new_view_menu_adds_nothing_and_renames_nothing(cx: &mut TestAppContext) {
        let (workspace, books, first_view, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("add-view", cx);
        cx.simulate_input("Typed");
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("view-menu", cx));
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(database.views().len(), 2);
            let shown = database.views().iter().find(|view| view.id == first_view);
            assert_ne!(shown.unwrap().name, "Typed");
        });
    }

    #[gpui::test]
    fn the_new_button_adds_a_row_and_opens_it(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("new-row-button", cx);
        editor.read_with(cx, |editor, _| {
            let rows = editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .rows()
                .to_vec();
            assert_eq!(rows.len(), 2);
            assert_eq!(editor.panel_page(), Some(rows[1]));
        });
    }

    #[gpui::test]
    fn a_click_on_a_rows_icon_changes_it_without_opening_the_page(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let first_row = editor.read_with(cx, |editor, _| {
            editor.workspace.database(books).unwrap().source().rows()[0]
        });
        click("row-icon-0", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                books,
                "still on the table"
            );
            let picker = editor.icon_picker.as_ref().expect("the picker opens");
            assert_eq!(picker.target, IconTarget::Page(first_row));
        });
    }

    #[gpui::test]
    fn a_page_property_wraps_its_options(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let films = workspace.create_database("Films");
        let genre = workspace
            .add_property(
                films,
                "Genre",
                PropertyType::MultiSelect {
                    options: Vec::new(),
                },
            )
            .unwrap();
        let options = [
            "Science fiction",
            "True story",
            "Thriller",
            "Drama",
            "Adventure",
            "Romance",
            "Documentary",
        ]
        .map(|name| {
            workspace
                .add_option(films, genre, name, atelier_core::OptionColor::Default)
                .unwrap()
        });
        let dune = workspace.add_database_row(films, "Dune").unwrap();
        workspace
            .set_property_value(dune, genre, PropertyValue::MultiSelect(options.to_vec()))
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, dune, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(800.), px(900.)));
        cx.run_until_parked();
        let cell = cx
            .debug_bounds(format!("cell-{}", PAGE_PROPERTY_IDS + 1).leak())
            .unwrap();
        assert!(
            f32::from(cell.size.height) > ROW_HEIGHT,
            "{cell:?} has two lines"
        );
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

    #[gpui::test]
    fn a_second_click_on_a_header_closes_its_menu(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-1", cx);
        assert!(is_drawn("property-menu", cx));
        click("header-cell-1", cx);
        assert!(!is_drawn("property-menu", cx));
        click("header-cell-1", cx);
        assert!(
            is_drawn("property-menu", cx),
            "a third click opens it again"
        );
    }

    #[gpui::test]
    fn a_click_on_another_header_moves_the_menu_there(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-1", cx);
        click("header-cell-0", cx);
        assert!(is_drawn("property-menu", cx));
        editor.read_with(cx, |editor, _| {
            let title = editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .properties()[0]
                .id;
            assert_eq!(
                editor.menu_target().map(|(_, property)| property),
                Some(title)
            );
        });
    }

    #[gpui::test]
    fn a_second_click_on_plus_closes_the_new_property_menu(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("add-property", cx);
        assert!(is_drawn("property-menu", cx));
        click("add-property", cx);
        assert!(!is_drawn("property-menu", cx));
    }

    #[gpui::test]
    fn new_page_under_the_rows_edits_the_title_in_the_table(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("table-new-row", cx);
        cx.simulate_input("Foundation");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                books,
                "the page doesn't open"
            );
            let rows = editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .rows()
                .to_vec();
            assert_eq!(rows.len(), 2);
            assert_eq!(editor.workspace.info(rows[1]).unwrap().title, "Foundation");
            assert!(editor.cell_editor.is_none());
        });
    }
}

#[cfg(test)]
mod date_cell_tests {
    use atelier_core::{
        Caret, DocumentId, PropertyId, PropertyType, Reminder, TextDate, Workspace,
    };
    use gpui::TestAppContext;

    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    fn tasks() -> (Workspace, DocumentId, PropertyId, DocumentId) {
        let mut workspace = Workspace::new();
        let tasks = workspace.create_database("Tasks");
        let due = workspace
            .add_property(tasks, "Due", PropertyType::Date)
            .unwrap();
        let row = workspace.add_database_row(tasks, "Pack").unwrap();
        (workspace, tasks, due, row)
    }

    #[gpui::test]
    fn a_date_cell_opens_the_date_panel_and_enter_writes_the_day(cx: &mut TestAppContext) {
        let (workspace, tasks, due, row) = tasks();
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        let date_of = |editor: &gpui::Entity<crate::editor::Editor>,
                       cx: &mut gpui::VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor.shown_value(row, due).and_then(|value| value.date())
            })
        };
        click("cell-1", cx);
        assert!(is_drawn("date-editor", cx));
        assert_eq!(date_of(&editor, cx), None, "opening writes nothing");
        cx.simulate_input("dec 25");
        cx.simulate_keystrokes("enter");
        assert!(!is_drawn("date-editor", cx));
        let written = date_of(&editor, cx).unwrap();
        assert_eq!((written.start.month(), written.start.day()), (12, 25));

        click("cell-1", cx);
        click("date-remind", cx);
        click("date-reminder-1", cx);
        assert_eq!(
            date_of(&editor, cx).and_then(|date: TextDate| date.reminder),
            Some(Reminder::AtTime)
        );
        assert!(is_drawn("date-editor", cx), "the panel stays open");

        click("date-clear", cx);
        assert!(
            !is_drawn("date-editor", cx),
            "Clear doesn't reopen the cell"
        );
        assert_eq!(date_of(&editor, cx), None);
    }
}
