//! A database's gallery view (ADR 0008): a grid of cards, one per row the
//! view shows, in its order (its filters and sorts).
//!
//! A card shows the page's icon and title, then the values of the view's
//! shown properties that aren't empty, read only. A click on a card opens
//! its page, where its values are edited. A last card, "+ New page", adds a
//! row (with the values the view's filters ask for) and opens it.
//!
//! The grid is drawn in one item of the page's list, like a database inside
//! a page (see `inline_database`): its cards are all drawn, which is smooth
//! up to a few hundred of them.

use atelier_core::{
    CalendarDate, Database, DocumentId, Property, PropertyType, PropertyValue, SelectOptionId,
};
use gpui::{
    AnyElement, Context, CursorStyle, Div, ElementId, FontWeight, Stateful, div, prelude::*, px,
};

use super::table::{checkbox, find_option, option_pill, ui_icon};
use super::{Editor, displayed_icon, displayed_title};
use crate::theme;

/// The width of a gallery card.
const CARD_WIDTH: f32 = 240.;

/// What a card shows for a value, read only: the same as a table cell. `None`
/// for an empty cell, and for the title and the times (the title heads the
/// card; the times have no value yet).
fn value_preview(property: &Property, value: Option<&PropertyValue>) -> Option<AnyElement> {
    let text_line = |text: String| {
        div()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(text)
            .into_any_element()
    };
    let pills = |kind: &PropertyType, option_ids: &[SelectOptionId], is_status: bool| {
        div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .children(option_ids.iter().filter_map(|&option_id| {
                find_option(kind, option_id)
                    .map(|(name, color)| option_pill(name, color, is_status))
            }))
            .into_any_element()
    };
    match (&property.kind, value?) {
        (PropertyType::Title | PropertyType::CreatedTime | PropertyType::LastEditedTime, _) => None,
        (PropertyType::Checkbox, PropertyValue::Checkbox(is_checked)) => Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(checkbox(*is_checked))
                .child(property.name.clone())
                .into_any_element(),
        ),
        (PropertyType::Number { format }, PropertyValue::Number(number)) => {
            Some(text_line(format.display(*number)))
        }
        (kind, PropertyValue::Select(option_id)) => Some(pills(kind, &[*option_id], false)),
        (kind, PropertyValue::Status(option_id)) => Some(pills(kind, &[*option_id], true)),
        (kind, PropertyValue::MultiSelect(option_ids)) if !option_ids.is_empty() => {
            Some(pills(kind, option_ids, false))
        }
        (
            _,
            PropertyValue::Text(text)
            | PropertyValue::Url(text)
            | PropertyValue::Email(text)
            | PropertyValue::Phone(text),
        ) if !text.trim().is_empty() => Some(text_line(text.clone())),
        (_, date @ PropertyValue::Date { .. }) => {
            date.date_label(CalendarDate::today()).map(text_line)
        }
        _ => None,
    }
}

impl Editor {
    /// A row's card: its page's icon and title, then the non-empty values
    /// of `shown_properties`. When `opens_on_click`, a click opens the page
    /// (a board's cards open it themselves, after a press that didn't drag
    /// them). Its width is the caller's: a gallery's or a board column's.
    pub(super) fn render_row_card(
        &self,
        database: &Database,
        shown_properties: &[&Property],
        row: DocumentId,
        id: impl Into<ElementId>,
        opens_on_click: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let info = self.workspace.info(row);
        let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
        let values = self.workspace.property_values(row);
        let previews: Vec<AnyElement> = shown_properties
            .iter()
            .filter_map(|property| {
                let value = values.and_then(|values| database.visible_value(values, property.id));
                value_preview(property, value)
            })
            .collect();
        card(id)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().flex_none().child(displayed_icon(info)))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    ),
            )
            .children(previews.into_iter().map(|preview| {
                div()
                    .text_size(px(13.))
                    .text_color(theme::text_muted())
                    .child(preview)
            }))
            .when(opens_on_click, |card| {
                card.on_click(cx.listener(move |editor, _, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.close_fields(cx);
                    editor.open_page(row, cx);
                }))
            })
    }

    /// A database's gallery: the cards of the first `limit` rows its shown
    /// view shows (all of them for `None`), then "+ New page".
    pub(super) fn render_gallery(
        &self,
        database_id: DocumentId,
        limit: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let view = self.shown_view(database_id, database);
        let shown_properties: Vec<&Property> = database.shown_properties(view).collect();
        let rows = self.shown_rows(database_id);
        let cards: Vec<AnyElement> = rows
            .iter()
            .take(limit.unwrap_or(usize::MAX))
            .enumerate()
            .map(|(index, &row)| {
                self.render_row_card(
                    database,
                    &shown_properties,
                    row,
                    ("gallery-card", index),
                    true,
                    cx,
                )
                .debug_selector(move || format!("gallery-card-{index}"))
                .w(px(CARD_WIDTH))
                .into_any_element()
            })
            .collect();
        let new_card = new_page_card("gallery-new-card")
            .debug_selector(|| "gallery-new-card".to_string())
            .w(px(CARD_WIDTH))
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.add_table_row(database_id, cx);
            }));
        div()
            .debug_selector(move || format!("gallery-{database_id:?}"))
            .pt(px(12.))
            .pb(px(16.))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(16.))
            .children(cards)
            .child(new_card)
            .into_any_element()
    }
}

/// An empty card: a bordered box, lit under the mouse. The caller sets its
/// width.
fn card(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .min_h(px(72.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme::border())
        .text_size(px(14.))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::hover()))
}

/// The "+ New page" card ending a gallery or a board column. The caller
/// sets its width and what a click does.
pub(super) fn new_page_card(id: impl Into<ElementId>) -> Stateful<Div> {
    card(id)
        .min_h(px(44.))
        .items_center()
        .justify_center()
        .flex_row()
        .gap(px(6.))
        .text_color(theme::text_muted())
        .child(ui_icon("icons/plus.svg", 16.).text_color(theme::text_muted()))
        .child("New page")
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, DatabaseDisplay, PropertyId, ViewLayout, Workspace};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::open_editor_on;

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

    /// A "Books" database with an "Author" column and rows Dune and Emma.
    fn books() -> (Workspace, DocumentId, PropertyId, [DocumentId; 2]) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let author = workspace
            .add_property(books, "Author", PropertyType::Text)
            .unwrap();
        let rows = [("Dune", "Frank Herbert"), ("Emma", "Jane Austen")].map(|(title, writer)| {
            let row = workspace.add_database_row(books, title).unwrap();
            workspace
                .set_property_value(row, author, PropertyValue::Text(writer.to_string()))
                .unwrap();
            row
        });
        (workspace, books, author, rows)
    }

    /// Opens the shown view's "Layout type" page.
    fn open_layout_type(cx: &mut VisualTestContext) {
        click("view-settings", cx);
        click("view-layout-type", cx);
    }

    #[gpui::test]
    fn a_gallery_shows_one_card_per_row_and_a_click_opens_it(cx: &mut TestAppContext) {
        let (mut workspace, books, _, [dune, _]) = books();
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_database(books, |database, _| {
                database.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        assert!(is_drawn("gallery-card-0", cx));
        assert!(is_drawn("gallery-card-1", cx));
        assert!(!is_drawn("header-cell-0", cx), "no table header");
        click("gallery-card-0", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_page(), dune);
        });
    }

    #[gpui::test]
    fn the_new_card_adds_a_row_and_opens_it(cx: &mut TestAppContext) {
        let (mut workspace, books, _, _) = books();
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_database(books, |database, _| {
                database.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("gallery-new-card", cx);
        editor.read_with(cx, |editor, _| {
            let rows = editor.workspace.database(books).unwrap().rows().to_vec();
            assert_eq!(rows.len(), 3);
            assert_eq!(editor.history.current_page(), rows[2]);
        });
    }

    #[gpui::test]
    fn layout_type_switches_a_table_to_a_gallery(cx: &mut TestAppContext) {
        let (workspace, books, _, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        assert!(is_drawn("header-cell-0", cx));
        open_layout_type(cx);
        click("view-layout-gallery", cx);
        assert!(is_drawn("gallery-card-0", cx));
        assert!(!is_drawn("header-cell-0", cx));
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(database.views()[0].layout, ViewLayout::Gallery);
        });
        // Undo brings the table back.
        cx.simulate_keystrokes("secondary-z");
        assert!(is_drawn("header-cell-0", cx));
    }

    #[gpui::test]
    fn a_gallery_inside_a_page_shows_its_cards(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let books = workspace
            .create_sub_database(notes, 1, "Books", DatabaseDisplay::Inline)
            .unwrap();
        workspace.add_database_row(books, "Dune").unwrap();
        let view = workspace.database(books).unwrap().views()[0].id;
        workspace
            .edit_database(books, |database, _| {
                database.set_view_layout(view, ViewLayout::Gallery)
            })
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        assert!(is_drawn("inline-database-1", cx));
        assert!(is_drawn("gallery-card-0", cx));
        assert!(is_drawn("gallery-new-card", cx));
    }
}
