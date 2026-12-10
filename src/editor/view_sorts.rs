//! Sorting a database view from the interface (ADR 0008). The core orders
//! the rows (`Workspace::rows_in_view`); this module lets the user choose
//! the sorts and shows which ones are on.
//!
//! - The property menu has "Sort ascending" and "Sort descending": they
//!   sort the shown view by that property. Choosing the direction it is
//!   already sorted in stops sorting by it.
//! - The view menu's "Sort" page lists the view's sorts, most important
//!   first: a click on one flips its direction, "×" removes it. Under them,
//!   "Add a sort" lists the other properties.
//! - Under the view tabs, one chip per sort shows the property and the
//!   direction; a click opens the "Sort" page.
//! - While a view is sorted, its rows can't be dragged: the manual order
//!   wouldn't show. Their handles are hidden.
//!
//! The created and last edited times can't be sorted by yet: pages don't
//! keep their dates, so the menus leave them out.
//!
//! Every change is one undo step.

use atelier_core::{
    Database, EditKind, PropertyId, PropertyType, SortDirection, View, ViewId, ViewsOwner,
};
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px,
};

use super::Editor;
use super::menu::{self, Shortcut};
use super::table::{property_icon_of, ui_icon};
use crate::theme;

/// Whether the menus offer to sort by a property of this type: every type
/// but the times, which have no value yet.
pub(super) fn is_sortable(kind: &PropertyType) -> bool {
    !matches!(
        kind,
        PropertyType::CreatedTime | PropertyType::LastEditedTime
    )
}

/// The name of a direction, as the menus show it.
pub(super) fn direction_label(direction: SortDirection) -> &'static str {
    match direction {
        SortDirection::Ascending => "Ascending",
        SortDirection::Descending => "Descending",
    }
}

/// The arrow of a direction: up for ascending, down for descending.
pub(super) fn direction_icon(direction: SortDirection) -> &'static str {
    match direction {
        SortDirection::Ascending => "icons/arrow-up.svg",
        SortDirection::Descending => "icons/arrow-down.svg",
    }
}

/// The other direction.
fn flipped(direction: SortDirection) -> SortDirection {
    match direction {
        SortDirection::Ascending => SortDirection::Descending,
        SortDirection::Descending => SortDirection::Ascending,
    }
}

/// The direction a view sorts a property in, `None` if it doesn't sort by
/// it.
pub(super) fn sort_direction_of(view: &View, property: PropertyId) -> Option<SortDirection> {
    view.sorts
        .iter()
        .find(|sort| sort.property == property)
        .map(|sort| sort.direction)
}

/// A chip under the view tabs showing a setting the view applies (a sort,
/// a filter): an icon and a label, in the accent color. The caller adds
/// what a click does.
pub(super) fn view_setting_chip(
    id: impl Into<ElementId>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    cx: &gpui::App,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(26.))
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(10.))
        .rounded(px(13.))
        .bg(theme::palette(cx).accent_wash())
        .text_color(theme::palette(cx).accent)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|style| style.opacity(0.85))
        .child(ui_icon(icon_path, 14.).text_color(theme::palette(cx).accent))
        .child(label.into())
}

impl Editor {
    // --- Actions --------------------------------------------------------------

    /// Sorts a view by a property in `direction`, or stops sorting by it
    /// (`None`): one undo step. A new sort goes last.
    pub(super) fn set_view_sort(
        &mut self,
        owner: ViewsOwner,
        view: ViewId,
        property: PropertyId,
        direction: Option<SortDirection>,
        cx: &mut Context<Self>,
    ) {
        self.start_undo_step(EditKind::Other);
        let result = self.workspace.edit_views(owner, |views| match direction {
            Some(direction) => views.set_sort(view, property, direction),
            None => views.remove_sort(view, property),
        });
        if let Err(error) = result {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    /// The property menu's "Sort ascending" and "Sort descending": sorts the
    /// shown view by the menu's property, or stops sorting by it if it is
    /// already sorted that way. The menu stays open.
    pub(super) fn sort_from_property_menu(
        &mut self,
        direction: SortDirection,
        cx: &mut Context<Self>,
    ) {
        let Some((owner, property)) = self.menu_target() else {
            return;
        };
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return;
        };
        let view = self.shown_view(owner, database);
        let new_direction = if sort_direction_of(view, property) == Some(direction) {
            None
        } else {
            Some(direction)
        };
        let view_id = view.id;
        let Some(name) = database
            .source()
            .property(property)
            .map(|definition| definition.name.clone())
        else {
            return;
        };
        self.set_view_sort(owner, view_id, property, new_direction, cx);
        let message = match new_direction {
            Some(SortDirection::Ascending) => format!("Sorted by “{name}”, ascending"),
            Some(SortDirection::Descending) => format!("Sorted by “{name}”, descending"),
            None => format!("No longer sorted by “{name}”"),
        };
        self.show_toast(message, None, cx);
    }

    // --- Drawing --------------------------------------------------------------

    /// The view menu's "Sort" page, under its back line: the view's sorts,
    /// then the properties it could also sort by.
    pub(super) fn render_sort_page(
        &self,
        owner: ViewsOwner,
        database: &Database,
        view: &View,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let _database_id = owner.database();
        let view_id = view.id;
        let hover_key = |line: usize| ("view-menu-sort", line);
        let mut sections: Vec<AnyElement> = Vec::new();

        let sort_lines: Vec<AnyElement> = view
            .sorts
            .iter()
            .enumerate()
            .filter_map(|(index, sort)| {
                let property = database.source().property(sort.property)?;
                let property_id = property.id;
                let new_direction = flipped(sort.direction);
                let direction = div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(ui_icon(direction_icon(sort.direction), 14.))
                    .child(direction_label(sort.direction));
                let remove = menu::remove_button("view-sort-remove", index, cx).on_click(
                    cx.listener(move |editor, _, _, cx| {
                        cx.stop_propagation();
                        editor.set_view_sort(owner, view_id, property_id, None, cx);
                    }),
                );
                let line = menu::button_with_icon(
                    ("view-sort", index),
                    property_icon_of(property, theme::MENU_ICON_SIZE, cx),
                    property.name.clone(),
                    Shortcut::None,
                    cx,
                )
                .debug_selector(move || format!("view-sort-{index}"))
                .child(direction)
                .child(remove)
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.set_view_sort(owner, view_id, property_id, Some(new_direction), cx);
                }));
                Some(
                    self.with_menu_hover(line, hover_key(index), cx)
                        .into_any_element(),
                )
            })
            .collect();
        if sort_lines.is_empty() {
            sections.push(menu::title("No sorts yet", cx).into_any_element());
        } else {
            sections.push(menu::title("Sorted by", cx).into_any_element());
            sections.push(menu::group().children(sort_lines).into_any_element());
        }

        let add_lines: Vec<AnyElement> = database
            .source()
            .properties()
            .iter()
            .enumerate()
            .filter(|(_, property)| {
                is_sortable(&property.kind) && sort_direction_of(view, property.id).is_none()
            })
            .map(|(property_index, property)| {
                let property_id = property.id;
                let line = menu::button_with_icon(
                    ("view-add-sort", property_index),
                    property_icon_of(property, theme::MENU_ICON_SIZE, cx),
                    property.name.clone(),
                    Shortcut::None,
                    cx,
                )
                .debug_selector(move || format!("view-add-sort-{property_index}"))
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.set_view_sort(
                        owner,
                        view_id,
                        property_id,
                        Some(SortDirection::Ascending),
                        cx,
                    );
                }));
                self.with_menu_hover(line, hover_key(100 + property_index), cx)
                    .into_any_element()
            })
            .collect();
        if !add_lines.is_empty() {
            sections.push(menu::separator(cx).into_any_element());
            sections.push(menu::title("Add a sort", cx).into_any_element());
            sections.push(menu::group().children(add_lines).into_any_element());
        }
        sections
    }

    /// The chips of a view's sorts, under the view tabs: its direction's
    /// arrow and its property's name. A click opens the view menu's "Sort"
    /// page.
    pub(super) fn render_sort_chips(
        &self,
        owner: ViewsOwner,
        database: &Database,
        view: &View,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let _database_id = owner.database();
        view.sorts
            .iter()
            .enumerate()
            .filter_map(|(index, sort)| {
                let property = database.source().property(sort.property)?;
                Some(
                    view_setting_chip(
                        ("sort-chip", index),
                        direction_icon(sort.direction),
                        property.name.clone(),
                        cx,
                    )
                    .debug_selector(move || format!("sort-chip-{index}"))
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.open_view_sort_menu(owner, cx);
                    }))
                    .into_any_element(),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyValue, Workspace};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::ListItem;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};
    use atelier_core::DocumentId;

    /// A "Books" database whose rows are, in manual order, Sapiens (by
    /// Harari), Dune (by Herbert) and Emma (by Austen), with an "Author"
    /// column.
    fn books() -> (Workspace, DocumentId, PropertyId) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let author = workspace
            .add_property(books, "Author", PropertyType::Text)
            .unwrap();
        for (title, writer) in [
            ("Sapiens", "Harari"),
            ("Dune", "Herbert"),
            ("Emma", "Austen"),
        ] {
            let row = workspace.add_database_row(books, title).unwrap();
            workspace
                .set_property_value(row, author, PropertyValue::Text(writer.to_string()))
                .unwrap();
        }
        (workspace, books, author)
    }

    /// The titles of the table's rows, top to bottom.
    fn shown_titles(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<String> {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            editor
                .list_items()
                .into_iter()
                .filter_map(|item| match item {
                    ListItem::TableRow { row, .. } => {
                        Some(editor.workspace.info(row)?.title.clone())
                    }
                    _ => None,
                })
                .collect()
        })
    }

    #[gpui::test]
    fn sort_ascending_in_the_property_menu_orders_the_rows_and_undo_brings_them_back(
        cx: &mut TestAppContext,
    ) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-0", cx);
        click("sort-ascending", cx);
        assert!(is_drawn("property-menu", cx), "the menu stays open");
        assert!(is_drawn("toast", cx));
        assert_eq!(shown_titles(&editor, cx), ["Dune", "Emma", "Sapiens"]);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(shown_titles(&editor, cx), ["Sapiens", "Dune", "Emma"]);
    }

    #[gpui::test]
    fn choosing_the_current_direction_again_stops_sorting(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-1", cx);
        click("sort-descending", cx);
        assert_eq!(shown_titles(&editor, cx), ["Dune", "Sapiens", "Emma"]);
        click("sort-descending", cx);
        assert_eq!(shown_titles(&editor, cx), ["Sapiens", "Dune", "Emma"]);
    }

    #[gpui::test]
    fn the_sort_page_adds_flips_and_removes_sorts(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-settings", cx);
        click("view-sort-page", cx);
        click("view-add-sort-1", cx);
        assert_eq!(shown_titles(&editor, cx), ["Emma", "Sapiens", "Dune"]);
        assert!(!is_drawn("view-add-sort-1", cx), "Author is sorted already");
        click("view-sort-0", cx);
        assert_eq!(shown_titles(&editor, cx), ["Dune", "Sapiens", "Emma"]);
        editor.read_with(cx, |editor, _| {
            let view = &editor.workspace.database(books).unwrap().views()[0];
            assert_eq!(
                sort_direction_of(view, author),
                Some(SortDirection::Descending)
            );
        });
        click("view-sort-remove-0", cx);
        assert_eq!(shown_titles(&editor, cx), ["Sapiens", "Dune", "Emma"]);
        assert!(is_drawn("view-menu", cx), "the menu stays open");
    }

    #[gpui::test]
    fn a_sorted_view_shows_a_chip_that_opens_the_sort_page(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        assert!(!is_drawn("sort-chip-0", cx));
        click("header-cell-0", cx);
        click("sort-ascending", cx);
        click("sort-chip-0", cx);
        assert!(is_drawn("view-menu", cx));
        assert!(is_drawn("view-sort-0", cx));
    }

    #[gpui::test]
    fn a_sorted_view_keeps_the_drag_handles(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-0", cx);
        click("sort-ascending", cx);
        assert!(
            is_drawn("row-handle-0", cx),
            "moving a row by hand removes the sort"
        );
    }

    #[gpui::test]
    fn times_are_not_offered_for_sorting(cx: &mut TestAppContext) {
        let (mut workspace, books, _) = books();
        workspace
            .add_property(books, "Created", PropertyType::CreatedTime)
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-2", cx);
        assert!(!is_drawn("sort-ascending", cx));
        cx.simulate_keystrokes("escape");
        click("view-settings", cx);
        click("view-sort-page", cx);
        assert!(is_drawn("view-add-sort-1", cx));
        assert!(!is_drawn("view-add-sort-2", cx));
    }
}
