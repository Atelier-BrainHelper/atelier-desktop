//! A database shown inside a page (`BlockKind::DatabaseView`, ADR 0023): its
//! title (a link opening it in full page), then its view tabs, its header,
//! its rows and "+ New page", as in its own page.
//!
//! The whole table is drawn **inside the block's item** of the page's list:
//! the list's items stay one per block, which block selection, block drag,
//! toggles and the cursor rely on. Its rows are therefore all drawn, not
//! only the visible ones, so a page shows at most [`INLINE_ROW_LIMIT`] of
//! them; past that, a line opens the database in full page, where long
//! tables scroll smoothly.
//!
//! The views are the block's own (ADR 0023): copies, never synced with the
//! database's, so a sort chosen here stays here. Every view function of the
//! editor takes a `ViewsOwner`: a database's own views (full page) or a
//! view block's. The table scrolls sideways when it is wider than the page, each
//! inline table on its own.

use atelier_core::{
    BlockKind, CalendarDate, DataSourceState, DocumentId, EditKind, PropertyType, ViewLayout,
    ViewSource, ViewsOwner,
};
use gpui::{AnyElement, Context, CursorStyle, MouseButton, ScrollEvent, div, prelude::*, px};

use super::Editor;
use super::table::{self, ui_icon};
use crate::theme;

/// The most rows a database shows inside a page.
pub(super) const INLINE_ROW_LIMIT: usize = 50;

impl Editor {
    /// The rows a database's shown view shows, in its order; while a
    /// filter's text is being typed for it, as that text filters them.
    ///
    /// Kept until the workspace, the view or the day changes (see
    /// `view_cache`).
    pub(super) fn shown_rows(&self, owner: ViewsOwner) -> Vec<DocumentId> {
        let database_id = owner.database();
        let today = CalendarDate::today();
        let Some(database) = self.workspace.database(database_id) else {
            return Vec::new();
        };
        let view = self
            .filter_draft_view(owner)
            .unwrap_or_else(|| self.shown_view(owner, database).clone());
        self.shown_rows_cache
            .get_or_compute(owner, self.workspace.revision(), today, &view, || {
                self.view_work.measure(|| {
                    self.workspace
                        .rows_shown_by(database_id, &view, today)
                        .unwrap_or_else(|_| database.source().rows().to_vec())
                })
            })
    }

    /// Puts a view block at `block_index` of the open page, showing data
    /// from `source` (chosen in the palette after `/` "Database – Inline",
    /// ADR 0023), and puts the cursor in the text block right below it
    /// (adding an empty paragraph if there is none). A new data source gets
    /// a "Tags" column. The page stays open. One undo step.
    pub(super) fn create_inline_database(
        &mut self,
        block_index: usize,
        source: ViewSource,
        cx: &mut Context<Self>,
    ) {
        let is_new = matches!(source, ViewSource::New { .. });
        let page_id = self.pane.shown_page;
        self.start_undo_step(EditKind::Other);
        let (database_id, block_id) =
            match self
                .workspace
                .create_database_view(page_id, block_index, source)
            {
                Ok(created) => created,
                Err(error) => return self.show_notice(error.to_string()),
            };
        if is_new
            && let Err(error) = self.workspace.add_property(
                database_id,
                "Tags",
                PropertyType::MultiSelect {
                    options: Vec::new(),
                },
            )
        {
            self.show_notice(error.to_string());
        }
        let caret = self.edit_page(|page| {
            let view_block = page.blocks.iter().position(|block| block.id == block_id)?;
            match page.blocks.get(view_block + 1) {
                Some(next) if next.kind.has_text() => {
                    Some(atelier_core::Caret::new(view_block + 1, 0))
                }
                _ => page.insert_block_after(view_block, BlockKind::Paragraph),
            }
        });
        if let Some(caret) = caret {
            self.set_caret(caret, cx);
        }
        cx.notify();
    }

    /// Scrolls an inline table sideways (trackpad, or Shift with a mouse
    /// wheel), from its first column to its last.
    fn scroll_inline_table(
        &mut self,
        owner: ViewsOwner,
        event: &ScrollEvent,
        cx: &mut Context<Self>,
    ) {
        let sideways = event.delta.pixel_delta(px(20.)).x;
        if sideways == px(0.) || self.shows_gallery(owner) || self.swipe_holds(event) {
            return;
        }
        let hidden_width = (self.sideways_content_width(owner) - px(theme::PAGE_WIDTH)).max(px(0.));
        let scroll_x = (self.table_scroll_x(owner) - sideways).clamp(px(0.), hidden_width);
        if scroll_x != self.table_scroll_x(owner) {
            self.scroll_moved_content_sideways = true;
        }
        self.pane.table_scroll_x.insert(owner, scroll_x);
        cx.notify();
    }

    /// How wide a database's shown content is, to scroll it sideways: its
    /// table's columns, or its board's.
    pub(super) fn sideways_content_width(&self, owner: ViewsOwner) -> gpui::Pixels {
        if self.shows_board(owner) {
            self.board_width(owner)
        } else {
            table::table_width(self.shown_column_widths(owner))
        }
    }

    /// Whether a database's shown view is a gallery.
    pub(super) fn shows_gallery(&self, owner: ViewsOwner) -> bool {
        let database_id = owner.database();
        self.workspace
            .database(database_id)
            .is_some_and(|database| self.shown_view(owner, database).layout == ViewLayout::Gallery)
    }

    /// A view block whose database is gone: in the trash (with "Restore",
    /// when `in_trash` names it), or deleted for good. The block stays until
    /// the user removes it: deleting a block never deletes data, and the
    /// data never deletes a block (ADR 0023).
    fn render_missing_data_source(
        &self,
        block_index: usize,
        in_trash: Option<DocumentId>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let message = if in_trash.is_some() {
            "This data source is in the Bin"
        } else {
            "This data source was deleted"
        };
        div()
            .id(("inline-database-missing", block_index))
            .debug_selector(move || format!("inline-database-missing-{block_index}"))
            .h(px(32.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .rounded(px(4.))
            .bg(theme::palette(cx).hover)
            .text_size(px(14.))
            .text_color(theme::palette(cx).text_muted)
            .child(ui_icon("icons/trash-2.svg", 16.).text_color(theme::palette(cx).text_muted))
            .child(div().flex_1().child(message))
            .when_some(in_trash, |line, database_id| {
                line.child(
                    div()
                        .id(("inline-database-restore", block_index))
                        .debug_selector(move || format!("inline-database-restore-{block_index}"))
                        .px(px(6.))
                        .rounded(px(4.))
                        .text_color(theme::palette(cx).text)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::palette(cx).stroke))
                        .child("Restore")
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            cx.stop_propagation();
                            editor.restore_page(database_id, cx);
                        })),
                )
            })
            .into_any_element()
    }

    /// Under a database inside a page, past [`INLINE_ROW_LIMIT`] rows: how
    /// many more there are, opening the database in full page. `None` when
    /// every row is shown.
    fn render_more_rows_line(
        &self,
        block_index: usize,
        owner: ViewsOwner,
        row_count: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let database_id = owner.database();
        let hidden_row_count = row_count.saturating_sub(INLINE_ROW_LIMIT);
        (hidden_row_count > 0).then(|| {
            div()
                .id(("inline-database-more", block_index))
                .debug_selector(move || format!("inline-database-more-{block_index}"))
                .h(px(32.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .text_size(px(14.))
                .text_color(theme::palette(cx).text_muted)
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(ui_icon("icons/table.svg", 16.).text_color(theme::palette(cx).text_muted))
                .child(format!(
                    "{hidden_row_count} more rows: open the database to see them all"
                ))
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.open_document(database_id, cx);
                }))
                .into_any_element()
        })
    }

    /// A database block: its title, a link opening it in full page, then
    /// its table or its gallery.
    pub(super) fn render_inline_database(
        &self,
        block_index: usize,
        owner: ViewsOwner,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let database_id = owner.database();
        match self.workspace.data_source_state(database_id) {
            DataSourceState::Present => {}
            DataSourceState::InTrash => {
                return self.render_missing_data_source(block_index, Some(database_id), cx);
            }
            DataSourceState::Deleted => {
                return self.render_missing_data_source(block_index, None, cx);
            }
        }
        let title = self.render_page_block(block_index, database_id, cx);
        if self.workspace.database(database_id).is_none() {
            // Not loaded yet (the next frame loads it): the title alone.
            return title;
        }
        let rows = self.shown_rows(owner);
        if self.shows_gallery(owner) {
            return div()
                .flex()
                .flex_col()
                .child(title)
                .child(
                    div()
                        .debug_selector(move || format!("inline-database-{block_index}"))
                        // The gallery's own controls take presses.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(self.render_view_tabs(owner, cx))
                        .child(self.render_inline_gallery(owner, cx))
                        .children(self.render_more_rows_line(block_index, owner, rows.len(), cx)),
                )
                .into_any_element();
        }
        // Under the tabs: the board's columns, or the table's header, rows
        // and "+ New page".
        let body: Vec<AnyElement> = if self.shows_board(owner) {
            vec![self.render_board(owner, Some(INLINE_ROW_LIMIT), cx)]
        } else {
            let mut table_parts = vec![self.render_table_header(owner, cx)];
            table_parts.extend(
                rows.iter()
                    .take(INLINE_ROW_LIMIT)
                    .enumerate()
                    .map(|(index, &row)| self.render_table_row(owner, index, row, cx)),
            );
            if !self.is_read_only() {
                table_parts.push(self.render_new_table_row(owner, cx));
            }
            table_parts.extend(self.render_more_rows_line(block_index, owner, rows.len(), cx));
            table_parts
        };
        let table = div()
            .debug_selector(move || format!("inline-database-{block_index}"))
            .relative()
            .left(-self.table_scroll_x(owner))
            // The rows' handles and boxes sit in the margin left of the
            // table, as in full page.
            .flex()
            .flex_col()
            .child(self.render_view_tabs(owner, cx))
            .children(body);
        div()
            .flex()
            .flex_col()
            .child(title)
            .child(
                div()
                    .id(("inline-table", block_index))
                    .pb(px(8.))
                    // Room for the rows' handles and boxes, left of the
                    // table: they stay visible while it is scrolled.
                    .pl(px(table::GUTTER_WIDTH))
                    .ml(px(-table::GUTTER_WIDTH))
                    .overflow_x_hidden()
                    // The table's own controls take presses: they never move
                    // the cursor or start a selection rectangle.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_scroll(cx.listener(move |editor, event, _, cx| {
                        editor.scroll_inline_table(owner, event, cx)
                    }))
                    .child(table),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::{Modifiers, TestAppContext};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// A "Notes" page with an inline "Books" database (its second block)
    /// holding `row_count` rows, then a paragraph.
    fn notes_with_books(row_count: usize) -> (Workspace, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let books = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Books".into(),
                },
            )
            .unwrap()
            .0;
        for number in 0..row_count {
            workspace
                .add_database_row(books, format!("Book {number}"))
                .unwrap();
        }
        (workspace, notes, books)
    }

    #[gpui::test]
    fn a_sort_chosen_in_the_page_stays_in_the_block(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(2);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            let view = editor.workspace.views(owner).unwrap()[0].id;
            let title = editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .title_property()
                .id;
            editor.set_view_sort(
                owner,
                view,
                title,
                Some(atelier_core::SortDirection::Descending),
                cx,
            );
        });
        editor.read_with(cx, |editor, _| {
            // The block's view is sorted; the database in full page isn't.
            assert_eq!(editor.workspace.views(owner).unwrap()[0].sorts.len(), 1);
            assert!(
                editor.workspace.database(books).unwrap().views()[0]
                    .sorts
                    .is_empty()
            );
        });
    }

    #[gpui::test]
    fn a_row_moved_in_a_sorted_block_is_one_undo_step(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(3);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let rows = workspace.database(books).unwrap().source().rows().to_vec();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            let view = editor.workspace.views(owner).unwrap()[0].id;
            let title = editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .title_property()
                .id;
            editor.set_view_sort(
                owner,
                view,
                title,
                Some(atelier_core::SortDirection::Descending),
                cx,
            );
        });
        // Shown: Book 2, Book 1, Book 0. Book 0 goes to the top.
        cx.run_until_parked();
        let start = cx.debug_bounds("row-handle-2").unwrap().center();
        let top = cx.debug_bounds("row-box-0").unwrap().top() + gpui::px(2.);
        cx.simulate_mouse_down(start, gpui::MouseButton::Left, Modifiers::none());
        for step in 1..=4 {
            let y = start.y + (top - start.y) * (step as f32 / 4.);
            cx.simulate_mouse_move(
                gpui::point(start.x, y),
                gpui::MouseButton::Left,
                Modifiers::none(),
            );
        }
        cx.simulate_mouse_up(
            gpui::point(start.x, top),
            gpui::MouseButton::Left,
            Modifiers::none(),
        );
        cx.run_until_parked();
        let order = |editor: &gpui::Entity<Editor>, cx: &mut gpui::VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor
                    .workspace
                    .database(books)
                    .unwrap()
                    .source()
                    .rows()
                    .to_vec()
            })
        };
        let sorts = |editor: &gpui::Entity<Editor>, cx: &mut gpui::VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor.workspace.views(owner).unwrap()[0].sorts.len()
            })
        };
        assert_eq!(order(&editor, cx), [rows[0], rows[2], rows[1]]);
        assert_eq!(sorts(&editor, cx), 0);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(order(&editor, cx), rows);
        assert_eq!(
            sorts(&editor, cx),
            1,
            "the block's sort comes back in the same step"
        );
    }

    #[gpui::test]
    fn an_inline_database_shows_its_table_in_the_page(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(2);
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        assert!(is_drawn("inline-database-1", cx));
        assert!(is_drawn("view-settings", cx));
        assert!(is_drawn("row-box-1", cx));
        // "+ New page" adds a row to that database, without leaving the page.
        click("table-new-row", cx);
        cx.simulate_input("Emma");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), notes);
            assert_eq!(
                editor
                    .workspace
                    .database(books)
                    .unwrap()
                    .source()
                    .rows()
                    .len(),
                3
            );
        });
    }

    #[gpui::test]
    fn a_row_opened_from_a_view_block_opens_beside_its_page_and_back_closes_it(
        cx: &mut TestAppContext,
    ) {
        let (workspace, notes, books) = notes_with_books(2);
        let first_row = workspace.database(books).unwrap().source().rows()[0];
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        click("cell-0", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), Some(first_row));
            assert_eq!(editor.history.current_document(), notes, "the page stays");
        });
        editor.update_in(cx, |editor, window, cx| {
            editor.go_back(&crate::editor::GoBack, window, cx)
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(!editor.is_panel_open(), "back closes the panel");
            assert_eq!(editor.history.current_document(), notes);
            assert_eq!(editor.page().id, notes);
        });
    }

    #[gpui::test]
    fn a_saved_page_with_many_inline_databases_stays_open(cx: &mut TestAppContext) {
        // More databases than the workspace keeps loaded pages: loading them
        // all must not push the open page out of memory.
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        for number in 0..20 {
            let last_block = workspace.page(notes).unwrap().blocks.len() - 1;
            workspace
                .create_database_view(
                    notes,
                    last_block,
                    ViewSource::New {
                        title: format!("Table {number}"),
                    },
                )
                .unwrap();
        }
        // Only saved pages can leave memory.
        workspace.save_changes().unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(20000.)));
        cx.run_until_parked();
        assert!(is_drawn("inline-database-20", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().id, notes);
        });
    }

    #[gpui::test]
    fn only_the_first_rows_are_shown_and_a_line_opens_the_rest(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(INLINE_ROW_LIMIT + 3);
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(20000.)));
        assert!(is_drawn("row-box-49", cx));
        assert!(!is_drawn("row-box-50", cx));
        click("inline-database-more-1", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), books);
        });
    }

    #[gpui::test]
    fn the_slash_menu_creates_an_inline_database_and_stays_on_the_page(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        // The cursor at the end of the title: Enter opens a paragraph.
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, "Notes".len()));
        cx.simulate_keystrokes("enter");
        cx.simulate_input("/");
        cx.simulate_input("inline");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        // The palette asks where the data comes from: "New data source"
        // comes first.
        assert!(is_drawn("page-palette", cx));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), notes);
            let page = editor.workspace.page(notes).unwrap();
            let BlockKind::DatabaseView { database } = page.blocks[1].kind else {
                panic!(
                    "the second block is an inline database: {:?}",
                    page.blocks[1].kind
                );
            };
            let names: Vec<&str> = editor
                .workspace
                .database(database)
                .unwrap()
                .source()
                .properties()
                .iter()
                .map(|property| property.name.as_str())
                .collect();
            assert_eq!(names, ["Name", "Tags"]);
            // The cursor waits in the paragraph below.
            assert_eq!(editor.pane.caret, Caret::new(2, 0));
            assert!(page.blocks[2].kind.has_text());
        });
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            let page = editor.workspace.page(notes).unwrap();
            assert!(
                !page
                    .blocks
                    .iter()
                    .any(|block| matches!(block.kind, BlockKind::DatabaseView { .. }))
            );
        });
    }

    #[gpui::test]
    fn an_existing_database_shows_in_a_page_from_a_copy_of_its_view(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        workspace.add_database_row(books, "Dune").unwrap();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, "Notes".len()));
        cx.simulate_keystrokes("enter");
        cx.simulate_input("/");
        cx.simulate_input("inline");
        cx.simulate_keystrokes("enter");
        // Choosing "Books" goes on to its views: its "Table" comes first.
        cx.simulate_input("Books");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(is_drawn("page-palette", cx));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let page = editor.workspace.page(notes).unwrap();
            let block = &page.blocks[1];
            assert_eq!(block.kind, BlockKind::DatabaseView { database: books });
            let database_view = &editor.workspace.database(books).unwrap().views()[0];
            assert_eq!(block.views[0].name, database_view.name);
            assert_ne!(block.views[0].id, database_view.id);
            // No new database, and no "Tags" column added to "Books".
            assert_eq!(editor.workspace.root_documents().len(), 2);
            assert_eq!(
                editor
                    .workspace
                    .database(books)
                    .unwrap()
                    .source()
                    .properties()
                    .len(),
                1
            );
        });
    }

    #[gpui::test]
    fn a_block_whose_database_is_in_the_trash_offers_to_restore_it(cx: &mut TestAppContext) {
        let (mut workspace, notes, books) = notes_with_books(1);
        workspace.move_to_trash(books).unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        assert!(is_drawn("inline-database-missing-1", cx));
        click("inline-database-restore-1", cx);
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(!editor.workspace.is_in_trash(books));
        });
        assert!(is_drawn("inline-database-1", cx));
        assert!(!is_drawn("inline-database-missing-1", cx));
    }

    #[gpui::test]
    fn a_block_whose_database_was_deleted_says_so(cx: &mut TestAppContext) {
        let (mut workspace, notes, books) = notes_with_books(1);
        workspace.move_to_trash(books).unwrap();
        workspace.empty_trash();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        assert!(is_drawn("inline-database-missing-1", cx));
        assert!(!is_drawn("inline-database-restore-1", cx));
    }

    #[gpui::test]
    fn push_to_data_source_adds_the_block_view_to_the_database(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(1);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            let view = editor.workspace.views(owner).unwrap()[0].id;
            editor.open_view_tab_menu(owner, view, gpui::point(px(200.), px(200.)), cx);
        });
        cx.run_until_parked();
        click("view-tab-push", cx);
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let names: Vec<&str> = editor
                .workspace
                .database(books)
                .unwrap()
                .views()
                .iter()
                .map(|view| view.name.as_str())
                .collect();
            assert_eq!(names, ["Table", "Table 2"]);
            assert_eq!(editor.workspace.views(owner).unwrap().len(), 1);
        });
    }

    #[gpui::test]
    fn a_click_on_the_title_opens_the_database(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(1);
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        let title = cx.debug_bounds("inline-database-1").unwrap();
        // The title line sits above the table.
        let title_point = gpui::point(title.left() + px(60.), title.top() - px(20.));
        cx.simulate_click(title_point, Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), books);
        });
    }
}
