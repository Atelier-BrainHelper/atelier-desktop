//! A database shown inside a page (`BlockKind::DatabaseView`, ADR 0023): its
//! name in large type, the size of a level 2 heading (a click opens it in
//! full page), then its view tabs, its header, its rows and "+ New page",
//! as in its own page.
//!
//! The whole table is drawn **inside the block's item** of the page's list:
//! the list's items stay one per block, which block selection, block drag,
//! toggles and the cursor rely on. Its rows are therefore all drawn, not
//! only the visible ones, so a block shows its rows a few at a time: as
//! many as its view's row limit (25 unless chosen in the view's settings,
//! ADR 0051), then as many more each time the page is scrolled down while
//! the block's bottom is in view. Being in view isn't enough: a short
//! block, whole on screen, would otherwise load every row at once.
//!
//! The views are the block's own (ADR 0023): copies, never synced with the
//! database's, so a sort chosen here stays here. Every view function of the
//! editor takes a `ViewsOwner`: a database's own views (full page) or a
//! view block's. The table scrolls sideways when it is wider than the page, each
//! inline table on its own.

use std::cmp::Ordering;
use std::ops::Range;

use atelier_core::{
    BlockKind, CalendarDate, DataSourceState, DocumentId, EditKind, PropertyType, RowLimit,
    ViewLayout, ViewSource, ViewsOwner,
};
use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, ScrollEvent, canvas, div, prelude::*, px,
};

use super::gallery::load_more_button;
use super::icon_picker::displayed_icon;
use super::table::{self, ui_icon};
use super::{Editor, displayed_title};
use crate::theme;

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
        let mut rows = self.shown_rows_cache.get_or_compute(
            owner,
            self.workspace.revision(),
            today,
            &view,
            || {
                self.view_work.measure(|| {
                    self.workspace
                        .rows_shown_by(database_id, &view, today)
                        .unwrap_or_else(|_| database.source().rows().to_vec())
                })
            },
        );
        // Rows just added under a view block come last, even when the
        // view's sorts or filters would put them elsewhere or hide them.
        let kept_rows = self.kept_new_rows(owner);
        if !kept_rows.is_empty() {
            rows.retain(|row| !kept_rows.contains(row));
            rows.extend(kept_rows);
        }
        rows
    }

    /// The rows added with "+ New page" under a view block since its page
    /// opened, that still exist: the block shows them after its other
    /// rows, until the page opens again.
    pub(super) fn kept_new_rows(&self, owner: ViewsOwner) -> Vec<DocumentId> {
        let Some(database) = self.workspace.database(owner.database()) else {
            return Vec::new();
        };
        self.pane
            .kept_new_rows
            .get(&owner)
            .into_iter()
            .flatten()
            .filter(|row| database.source().rows().contains(row))
            .copied()
            .collect()
    }

    /// Keeps `row`, just added under `owner`'s view, after the rows its
    /// view block shows, so it doesn't land out of sight (see
    /// [`Editor::kept_new_rows`]). Nothing to do in full page, where
    /// every row shows.
    pub(super) fn keep_new_row_in_view_block(&mut self, owner: ViewsOwner, row: DocumentId) {
        if let ViewsOwner::Block { .. } = owner {
            self.pane.kept_new_rows.entry(owner).or_default().push(row);
        }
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
        if sideways == px(0.)
            || self.shows_gallery(owner)
            || self.swipe_holds(event)
            || self.scroll_axis.holds_sideways()
        {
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

    /// How many rows a view block shows at first, and adds at each "Load
    /// more": its shown view's "Rows shown".
    pub(super) fn view_block_rows_per_load(&self, owner: ViewsOwner) -> usize {
        self.workspace
            .database(owner.database())
            .map_or(RowLimit::default(), |database| {
                self.shown_view(owner, database).row_limit
            })
            .rows()
    }

    /// How many rows a view block shows: its "Rows shown", once more for
    /// each "Load more" clicked since the page opened or the setting
    /// changed.
    pub(super) fn inline_row_limit(&self, owner: ViewsOwner) -> usize {
        let loads = self.pane.inline_row_loads.get(&owner).copied().unwrap_or(0);
        self.view_block_rows_per_load(owner) * (loads + 1)
    }

    /// Which of a view block's first `shown_count` rows to draw in this
    /// frame: those on screen, and a few around them. Every row is
    /// [`table::ROW_PITCH`] tall, so the list's scroll place tells which
    /// rows are on screen without drawing them. Read while the list lays
    /// out its items: it uses the place noted at the start of the frame.
    ///
    /// A gallery asks the same for its lines of cards, `pitch` apart.
    pub(super) fn view_block_drawn_rows(
        &self,
        block_index: usize,
        owner: ViewsOwner,
        shown_count: usize,
        pitch: f32,
    ) -> Range<usize> {
        let viewport_height = self.pane.page_viewport.size.height;
        if viewport_height <= px(0.) {
            // Before the first frame: the window's first rows.
            return 0..shown_count.min(ROWS_BEFORE_FIRST_FRAME);
        }
        let scroll_top = self.pane.page_scroll_top;
        // How far the top of the screen is into the block.
        let into_block = match scroll_top.item_ix.cmp(&block_index) {
            // The block starts on screen or below it.
            Ordering::Less => px(0.),
            Ordering::Equal => scroll_top.offset_in_item,
            // The block is above the screen.
            Ordering::Greater => return 0..0,
        };
        // Where the rows start in the block, from the last frame (it
        // changes only with the block's title and tabs). Unknown yet: from
        // the first row, which draws a few rows too many for one frame.
        let rows_start = self
            .pane
            .view_block_tops
            .borrow()
            .get(&owner)
            .and_then(|tops| Some(tops.rows_top? - tops.block_top?));
        let pitch = px(pitch);
        let rows_above = |height: gpui::Pixels| (height.max(px(0.)) / pitch) as usize;
        let first_row = match rows_start {
            Some(rows_start) => rows_above(into_block - rows_start).saturating_sub(ROWS_AROUND),
            None => 0,
        };
        let last_row = rows_above(into_block - rows_start.unwrap_or(px(0.)) + viewport_height)
            + 1
            + ROWS_AROUND;
        first_row.min(shown_count)..last_row.min(shown_count)
    }

    /// Notes where a view block's rows (or lines of cards) start, for
    /// [`Editor::view_block_drawn_rows`] in the next frame.
    pub(super) fn view_block_rows_top_probe(&self, owner: ViewsOwner) -> AnyElement {
        let rows_tops = self.pane.view_block_tops.clone();
        canvas(
            move |rows_bounds, _, _| {
                rows_tops.borrow_mut().entry(owner).or_default().rows_top = Some(rows_bounds.top());
            },
            |_, _, _, _| {},
        )
        .w_full()
        .h(px(0.))
        .into_any_element()
    }

    /// Notes where a view block starts, for
    /// [`Editor::view_block_drawn_rows`] in the next frame.
    fn view_block_top_probe(&self, owner: ViewsOwner) -> AnyElement {
        let block_tops = self.pane.view_block_tops.clone();
        canvas(
            move |block_bounds, _, _| {
                block_tops.borrow_mut().entry(owner).or_default().block_top =
                    Some(block_bounds.top());
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    /// "Load more" under a view block: shows its "Rows shown" again.
    fn load_more_view_block_rows(&mut self, owner: ViewsOwner, cx: &mut Context<Self>) {
        *self.pane.inline_row_loads.entry(owner).or_insert(0) += 1;
        cx.notify();
    }

    /// Forgets the rows and cards loaded in a view block, which shows its
    /// "Rows shown" again: after the setting changes.
    pub(super) fn forget_loaded_rows(&mut self, owner: ViewsOwner) {
        self.pane.inline_row_loads.remove(&owner);
        self.pane
            .board_card_limits
            .retain(|(card_owner, _), _| *card_owner != owner);
    }

    /// "Load more" under a view block's table or gallery with rows left
    /// to show. `None` when every row is shown.
    fn render_view_block_load_more(
        &self,
        block_index: usize,
        owner: ViewsOwner,
        row_count: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let hidden_row_count = row_count.saturating_sub(self.inline_row_limit(owner));
        (hidden_row_count > 0).then(|| {
            load_more_button(
                ("view-block-load-more", block_index),
                hidden_row_count.min(self.view_block_rows_per_load(owner)),
                cx,
            )
            .debug_selector(move || format!("view-block-load-more-{block_index}"))
            .mt(px(4.))
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.load_more_view_block_rows(owner, cx);
            }))
            .into_any_element()
        })
    }

    /// A database block: its title, a link opening it in full page, then
    /// its table or its gallery.
    /// The database's icon and name above a view block, the size of a
    /// level 2 heading: it says what the views show, and a click opens the
    /// database in full page.
    fn render_view_block_title(
        &self,
        block_index: usize,
        database_id: DocumentId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let info = self.workspace.info(database_id);
        let name = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
        let metrics = theme::metrics(BlockKind::Heading2);
        div()
            .pt(metrics.space_above)
            .pb(px(4.))
            .flex()
            .child(
                div()
                    .id(("view-block-title", block_index))
                    .debug_selector(move || format!("view-block-title-{block_index}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(4.))
                    .ml(px(-4.))
                    .rounded(px(theme::HOVER_ROW_RADIUS))
                    .text_size(metrics.font_size)
                    .line_height(metrics.line_height)
                    .font_weight(metrics.weight)
                    .cursor(CursorStyle::PointingHand)
                    .hover(|title| title.bg(theme::palette(cx).hover))
                    .child(displayed_icon(info))
                    .child(name)
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        // The end of a selection rectangle isn't a click.
                        if editor.pane.press_became_marquee {
                            return;
                        }
                        window.focus(&editor.focus_handle, cx);
                        editor.open_document(database_id, cx);
                    })),
            )
            .into_any_element()
    }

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
        let title = self.render_view_block_title(block_index, database_id, cx);
        let Some(database) = self.workspace.database(database_id) else {
            // Not loaded yet (the next frame loads it): the title alone.
            return title;
        };
        // The view may hide the database's name: its tabs come first.
        let title = if self.shown_view(owner, database).shows_database_name {
            title
        } else {
            div().into_any_element()
        };
        let rows = self.shown_rows(owner);
        if self.shows_gallery(owner) {
            return div()
                .id(("view-block", block_index))
                .relative()
                .child(self.view_block_top_probe(owner))
                // A right-click inside a view block acts on what it is on (a
                // row, a column), never selects the whole block.
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .flex()
                .flex_col()
                .child(title)
                .child(
                    div()
                        .debug_selector(move || format!("inline-database-{block_index}"))
                        // The gallery's own controls take presses.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(self.render_view_tabs(owner, cx))
                        .child(self.render_inline_gallery(block_index, owner, cx))
                        // The cards just added aren't hidden by the limit.
                        .children(self.render_view_block_load_more(
                            block_index,
                            owner,
                            rows.len() - self.kept_new_rows(owner).len(),
                            cx,
                        )),
                )
                .into_any_element();
        }
        // Under the tabs: the board's columns, or the table's header, rows
        // and "+ New page".
        let body: Vec<AnyElement> = if self.shows_board(owner) {
            // Each column has its own "Load more".
            vec![self.render_board(owner, cx)]
        } else {
            // The rows up to the block's limit; then, after "…" when rows
            // are hidden in between, the rows just added (last in `rows`).
            let kept_count = self.kept_new_rows(owner).len();
            let listed_count = rows.len() - kept_count;
            let shown_count = listed_count.min(self.inline_row_limit(owner));
            // Only the rows near the screen are drawn; empty space of the
            // same height stands for the others.
            let drawn_rows =
                self.view_block_drawn_rows(block_index, owner, shown_count, table::ROW_PITCH);
            let mut table_parts = vec![self.render_table_header(owner, cx)];
            table_parts.push(self.view_block_rows_top_probe(owner));
            table_parts.push(rows_space(drawn_rows.start));
            table_parts.extend(
                rows[drawn_rows.clone()]
                    .iter()
                    .zip(drawn_rows.clone())
                    .map(|(&row, index)| self.render_table_row(owner, index, row, cx)),
            );
            table_parts.push(rows_space(shown_count - drawn_rows.end));
            if kept_count > 0 && shown_count < listed_count {
                table_parts.push(render_hidden_rows_gap(block_index, cx));
            }
            table_parts.extend(
                rows.iter()
                    .enumerate()
                    .skip(listed_count)
                    .map(|(index, &row)| self.render_table_row(owner, index, row, cx)),
            );
            if !self.is_read_only() {
                table_parts.push(self.render_new_table_row(owner, cx));
            }
            table_parts.extend(self.render_view_block_load_more(
                block_index,
                owner,
                listed_count,
                cx,
            ));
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
            .children(body);
        // Every view block draws the same buttons ("New", the settings…):
        // its own id keeps one block's clicks apart from another's.
        div()
            .id(("view-block", block_index))
            // A right-click inside a view block acts on what it is on (a
            // row, a column), never selects the whole block.
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .relative()
            .flex()
            .flex_col()
            .child(self.view_block_top_probe(owner))
            .child(title)
            // The view tabs, the settings and "New" stay in place while the
            // table under them scrolls sideways.
            .child(
                div()
                    .debug_selector(move || format!("inline-database-tabs-{block_index}"))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(self.render_view_tabs(owner, cx)),
            )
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

/// Rows drawn above and below the screen in a view block, so a quick
/// scroll doesn't show empty space before the next frame.
const ROWS_AROUND: usize = 8;

/// Rows a view block draws before the first frame tells where the screen
/// is.
const ROWS_BEFORE_FIRST_FRAME: usize = 40;

/// Empty space standing for `row_count` table rows not drawn.
fn rows_space(row_count: usize) -> AnyElement {
    div()
        .flex_none()
        .h(px(row_count as f32 * table::ROW_PITCH))
        .into_any_element()
}

/// "…" between a view block's last shown row and the rows just added
/// after it: rows are hidden in between, and the new ones were added at
/// the end.
fn render_hidden_rows_gap(block_index: usize, cx: &gpui::App) -> AnyElement {
    div()
        .debug_selector(move || format!("view-block-gap-{block_index}"))
        .h(px(28.))
        .flex()
        .items_center()
        .px(px(8.))
        .text_size(px(14.))
        .text_color(theme::palette(cx).text_muted)
        .border_b_1()
        .border_color(theme::palette(cx).stroke)
        .child("…")
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::{Modifiers, Pixels, TestAppContext, VisualTestContext};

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
        // Escape: Enter would add the next row.
        cx.simulate_keystrokes("escape");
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

    /// "Notes" with two view blocks, one under the other: "Books" (block
    /// 1) and "Films" (block 2), a row each.
    fn notes_with_two_view_blocks() -> (Workspace, DocumentId, [ViewsOwner; 2]) {
        let (mut workspace, notes, books) = notes_with_books(1);
        let films = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Films".into(),
                },
            )
            .unwrap()
            .0;
        workspace.add_database_row(films, "Alien").unwrap();
        let blocks = &workspace.page(notes).unwrap().blocks;
        let owners = [(1, books), (2, films)].map(|(index, database)| ViewsOwner::Block {
            page: notes,
            block: blocks[index].id,
            database,
        });
        (workspace, notes, owners)
    }

    /// Where `selector` is drawn in the second view block: it is drawn in
    /// both blocks, at the same place in each one's tabs bar.
    fn in_second_view_block(
        selector: &'static str,
        cx: &mut VisualTestContext,
    ) -> gpui::Point<Pixels> {
        cx.run_until_parked();
        let first_bar = cx.debug_bounds("inline-database-tabs-1").unwrap();
        let second_bar = cx.debug_bounds("inline-database-tabs-2").unwrap();
        let button = cx.debug_bounds(selector).unwrap();
        let in_first = button.top() < first_bar.bottom();
        let shift = second_bar.top() - first_bar.top();
        let center = button.center();
        if in_first {
            gpui::point(center.x, center.y + shift)
        } else {
            center
        }
    }

    #[gpui::test]
    fn the_second_view_block_opens_its_own_settings(cx: &mut TestAppContext) {
        let (workspace, notes, [_, films]) = notes_with_two_view_blocks();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(2000.)));
        let settings = in_second_view_block("view-settings", cx);
        cx.simulate_click(settings, Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.view_menu.as_ref().map(|menu| menu.owner),
                Some(films)
            );
        });
    }

    #[gpui::test]
    fn new_in_the_second_view_block_adds_a_row_to_its_database(cx: &mut TestAppContext) {
        let (workspace, notes, [books, films]) = notes_with_two_view_blocks();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(2000.)));
        let new_row = in_second_view_block("new-row-button", cx);
        cx.simulate_click(new_row, Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let row_count = |owner: ViewsOwner| {
                editor
                    .workspace
                    .database(owner.database())
                    .unwrap()
                    .source()
                    .rows()
                    .len()
            };
            assert_eq!((row_count(books), row_count(films)), (1, 2));
        });
    }

    /// Scrolls the open page down, the way a trackpad does, over the
    /// first view block.
    fn scroll_down(times: usize, cx: &mut VisualTestContext) {
        for _ in 0..times {
            cx.simulate_event(gpui::ScrollEvent {
                position: gpui::point(px(600.), px(400.)),
                delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-40.))),
                touch_phase: gpui::TouchPhase::Moved,
                ..gpui::ScrollEvent::default()
            });
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn load_more_under_a_view_block_shows_its_rows_shown_again(cx: &mut TestAppContext) {
        let (workspace, notes, _) = notes_with_books(60);
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(8000.)));
        cx.run_until_parked();
        assert!(is_drawn("row-box-24", cx));
        assert!(!is_drawn("row-box-25", cx));

        click("view-block-load-more-1", cx);
        assert!(is_drawn("row-box-49", cx));
        assert!(!is_drawn("row-box-50", cx), "25 more, not every row");

        click("view-block-load-more-1", cx);
        assert!(is_drawn("row-box-59", cx));
        assert!(
            !is_drawn("view-block-load-more-1", cx),
            "every row is shown"
        );
    }

    #[gpui::test]
    fn scrolling_to_a_view_block_bottom_loads_nothing(cx: &mut TestAppContext) {
        let (workspace, notes, _) = notes_with_books(200);
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        cx.run_until_parked();
        scroll_down(60, cx);
        assert!(
            is_drawn("view-block-load-more-1", cx),
            "the bottom is in view"
        );
        assert!(!is_drawn("row-box-25", cx));
    }

    #[gpui::test]
    fn choosing_rows_shown_forgets_the_rows_loaded_before(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(120);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(8000.)));
        click("view-block-load-more-1", cx);
        click("view-block-load-more-1", cx);
        assert!(is_drawn("row-box-74", cx));

        editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
        click("view-row-limit", cx);
        click("view-row-limit-10", cx);
        editor.update(cx, |editor, cx| editor.close_view_menu(cx));
        assert!(is_drawn("row-box-9", cx));
        assert!(!is_drawn("row-box-10", cx), "10 rows, not 10 × 3");
    }

    #[gpui::test]
    fn a_gallery_view_block_loads_more_cards_by_its_rows_shown(cx: &mut TestAppContext) {
        let (mut workspace, notes, books) = notes_with_books(30);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_view_layout(view, atelier_core::ViewLayout::Gallery)?;
                views.set_row_limit(view, RowLimit::Ten)
            })
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(8000.)));
        cx.run_until_parked();
        let shown_cards = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.gallery_card_rows(owner).len())
        };
        assert_eq!(shown_cards(cx), 10);
        click("view-block-load-more-1", cx);
        assert_eq!(shown_cards(cx), 20);
    }

    /// The rows of the "Books" database, in their order.
    fn books_rows(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| {
            editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .rows()
                .to_vec()
        })
    }

    #[gpui::test]
    fn a_row_added_under_a_view_block_shows_after_a_gap_line(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(60);
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(8000.)));
        click("table-new-row", cx);
        let new_row = *books_rows(&editor, books, cx).last().unwrap();
        // The 25 rows shown, then "…" for the 35 hidden, then the new one
        // (the 61st).
        assert!(is_drawn("view-block-gap-1", cx));
        assert!(!is_drawn("row-box-25", cx));
        assert!(is_drawn("row-box-60", cx));
        editor.read_with(cx, |editor, _| {
            let title = editor
                .workspace
                .database(books)
                .unwrap()
                .source()
                .title_property()
                .id;
            assert!(
                editor.is_editing(new_row, title),
                "its title is ready to type"
            );
        });
        // "Load more" counts the rows it hides, not the new one.
        click("view-block-load-more-1", cx);
        assert!(is_drawn("row-box-49", cx));
        assert!(!is_drawn("row-box-50", cx), "50 rows, then the new one");
        assert!(is_drawn("row-box-60", cx));
    }

    #[gpui::test]
    fn a_row_added_when_every_row_shows_has_no_gap_line(cx: &mut TestAppContext) {
        let (workspace, notes, _) = notes_with_books(3);
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        click("table-new-row", cx);
        assert!(is_drawn("row-box-3", cx));
        assert!(!is_drawn("view-block-gap-1", cx));
    }

    #[gpui::test]
    fn rows_added_under_a_view_block_take_their_place_when_the_page_opens_again(
        cx: &mut TestAppContext,
    ) {
        let (mut workspace, notes, _) = notes_with_books(60);
        let elsewhere = workspace.create_page("Elsewhere");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(8000.)));
        click("table-new-row", cx);
        cx.simulate_keystrokes("escape");
        editor.update(cx, |editor, cx| editor.open_document(elsewhere, cx));
        editor.update(cx, |editor, cx| editor.open_document(notes, cx));
        assert!(is_drawn("row-box-24", cx));
        assert!(!is_drawn("row-box-25", cx), "the new row is the 61st");
        assert!(!is_drawn("view-block-gap-1", cx));
    }

    #[gpui::test]
    fn enter_on_a_new_rows_title_adds_another_row(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(60);
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(8000.)));
        click("table-new-row", cx);
        cx.simulate_input("Dune");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("Emma");
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("escape");
        let rows = books_rows(&editor, books, cx);
        assert_eq!(rows.len(), 63, "Dune, Emma, and an empty row");
        editor.read_with(cx, |editor, _| {
            let title = |row: DocumentId| editor.workspace.info(row).unwrap().title.clone();
            assert_eq!([title(rows[60]), title(rows[61])], ["Dune", "Emma"]);
        });
        assert!(is_drawn("row-box-62", cx), "the three new rows show");
    }

    #[gpui::test]
    fn every_table_row_is_one_pitch_tall(cx: &mut TestAppContext) {
        let (workspace, notes, _) = notes_with_books(3);
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        let top = |selector: &'static str, cx: &mut VisualTestContext| {
            cx.debug_bounds(selector).unwrap().top()
        };
        let first = top("row-box-0", cx);
        assert_eq!(top("row-box-1", cx) - first, px(table::ROW_PITCH));
        assert_eq!(top("row-box-2", cx) - first, px(2. * table::ROW_PITCH));
    }

    #[gpui::test]
    fn a_long_view_block_draws_only_the_rows_on_screen(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(100);
        let owner = ViewsOwner::Block {
            page: notes,
            block: workspace.page(notes).unwrap().blocks[1].id,
            database: books,
        };
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        editor.update(cx, |editor, cx| {
            for _ in 0..3 {
                editor.load_more_view_block_rows(owner, cx);
            }
        });
        cx.run_until_parked();
        // 100 rows shown, about 25 on screen.
        assert!(is_drawn("row-box-0", cx));
        assert!(!is_drawn("row-box-60", cx), "far below the window");

        // Scrolled down into the block: its rows there are drawn, the
        // first ones aren't.
        editor.update(cx, |editor, cx| {
            editor.pane.block_list.scroll_to(gpui::ListOffset {
                item_ix: 1,
                offset_in_item: px(60. * table::ROW_PITCH),
            });
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        assert!(!is_drawn("row-box-0", cx));
        assert!(is_drawn("row-box-60", cx));
        assert!(is_drawn("row-box-70", cx));
        assert!(!is_drawn("row-box-99", cx));
    }

    #[gpui::test]
    fn rows_shown_can_be_changed_again_and_again(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(120);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(6000.)));
        cx.run_until_parked();
        for (choice, last_row, first_hidden) in [
            ("view-row-limit-10", "row-box-9", "row-box-10"),
            ("view-row-limit-50", "row-box-49", "row-box-50"),
            ("view-row-limit-100", "row-box-99", "row-box-100"),
            ("view-row-limit-25", "row-box-24", "row-box-25"),
        ] {
            editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
            cx.run_until_parked();
            click("view-row-limit", cx);
            click(choice, cx);
            editor.update(cx, |editor, cx| editor.close_view_menu(cx));
            cx.run_until_parked();
            assert!(is_drawn(last_row, cx), "{choice}");
            assert!(!is_drawn(first_hidden, cx), "{choice}");
        }
    }

    #[gpui::test]
    fn rows_shown_is_chosen_in_the_view_settings_and_undone(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(1);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
        cx.run_until_parked();
        click("view-row-limit", cx);
        click("view-row-limit-10", cx);
        let row_limit = |editor: &gpui::Entity<Editor>, cx: &mut gpui::VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor.workspace.views(owner).unwrap()[0].row_limit
            })
        };
        assert_eq!(row_limit(&editor, cx), RowLimit::Ten);
        editor.update(cx, |editor, cx| editor.close_view_menu(cx));
        cx.simulate_keystrokes("secondary-z");
        cx.run_until_parked();
        assert_eq!(row_limit(&editor, cx), RowLimit::TwentyFive);
    }

    #[gpui::test]
    fn a_database_in_full_page_has_no_rows_shown_setting(cx: &mut TestAppContext) {
        let (workspace, _, books) = notes_with_books(1);
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.toggle_view_menu(ViewsOwner::Database(books), cx)
        });
        cx.run_until_parked();
        assert!(is_drawn("view-menu", cx));
        assert!(!is_drawn("view-row-limit", cx));
    }

    #[gpui::test]
    fn the_view_row_limit_sets_how_many_rows_show(cx: &mut TestAppContext) {
        let (mut workspace, notes, books) = notes_with_books(80);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| views.set_row_limit(view, RowLimit::Fifty))
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        // Down to the block's last rows: only the rows on screen are drawn.
        editor.update(cx, |editor, cx| {
            editor.pane.block_list.scroll_to(gpui::ListOffset {
                item_ix: 1,
                offset_in_item: px(40. * table::ROW_PITCH),
            });
            cx.notify();
        });
        cx.run_until_parked();
        assert!(is_drawn("row-box-49", cx));
        assert!(!is_drawn("row-box-50", cx));
        assert!(is_drawn("view-block-load-more-1", cx));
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
    fn change_source_shows_another_database_and_undo_brings_the_first_back(
        cx: &mut TestAppContext,
    ) {
        let (mut workspace, notes, books) = notes_with_books(1);
        let films = workspace.create_database("Films");
        workspace.add_database_row(films, "Heat").unwrap();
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
        click("view-tab-change-source", cx);
        cx.run_until_parked();
        // Books, already shown, isn't offered.
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.page_palette_choices(),
                [super::super::page_palette::PaletteChoice::Page(films)]
            );
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        // Then its views, and "New view": Enter takes its first view.
        editor.read_with(cx, |editor, _| {
            let film_view = editor.workspace.views(ViewsOwner::Database(films)).unwrap()[0].id;
            assert_eq!(
                editor.page_palette_choices(),
                [
                    super::super::page_palette::PaletteChoice::View(film_view),
                    super::super::page_palette::PaletteChoice::NewView,
                ]
            );
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.page().blocks[1].kind,
                BlockKind::DatabaseView { database: films }
            );
            assert_eq!(editor.page().blocks[1].views.len(), 1);
        });
        assert!(is_drawn("view-block-title-1", cx));

        cx.simulate_keystrokes("secondary-z");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.page().blocks[1].kind,
                BlockKind::DatabaseView { database: books }
            );
        });
    }

    #[gpui::test]
    fn the_view_settings_change_a_view_block_source(cx: &mut TestAppContext) {
        let (mut workspace, notes, books) = notes_with_books(1);
        workspace.create_database("Films");
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
        cx.run_until_parked();
        click("view-data-source", cx);
        cx.run_until_parked();
        assert!(!is_drawn("view-menu", cx));
        editor.read_with(cx, |editor, _| {
            let purpose = editor.page_palette.as_ref().map(|palette| palette.purpose);
            assert_eq!(
                purpose,
                Some(super::super::page_palette::PalettePurpose::ChangeSource {
                    page: notes,
                    block,
                    database: books,
                })
            );
        });
    }

    #[gpui::test]
    fn the_view_tabs_stay_while_the_table_scrolls_sideways(cx: &mut TestAppContext) {
        let (mut workspace, notes, books) = notes_with_books(1);
        for column in 0..12 {
            workspace
                .add_property(books, format!("Column {column}"), PropertyType::Text)
                .unwrap();
        }
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        let tabs_before = cx.debug_bounds("inline-database-tabs-1").unwrap();
        let table_before = cx.debug_bounds("inline-database-1").unwrap();
        editor.update(cx, |editor, cx| {
            editor.pane.table_scroll_x.insert(owner, px(100.));
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("inline-database-tabs-1").unwrap(),
            tabs_before
        );
        assert_eq!(
            cx.debug_bounds("inline-database-1").unwrap().left(),
            table_before.left() - px(100.)
        );
    }

    #[gpui::test]
    fn a_view_block_shows_its_database_name_as_a_level_2_heading(cx: &mut TestAppContext) {
        let (workspace, notes, _) = notes_with_books(1);
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        let title = cx
            .debug_bounds("view-block-title-1")
            .expect("the name is drawn");
        assert_eq!(
            title.size.height,
            theme::metrics(BlockKind::Heading2).line_height
        );
        // Above the views.
        let views = cx.debug_bounds("inline-database-1").unwrap();
        assert!(title.bottom() <= views.top());
        assert!(!is_drawn("page-link-title-1", cx), "no small link any more");
    }

    #[gpui::test]
    fn a_click_on_the_title_opens_the_database(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(1);
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        let title = cx.debug_bounds("view-block-title-1").unwrap();
        cx.simulate_click(title.center(), Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), books);
        });
    }

    #[gpui::test]
    fn a_view_block_can_hide_its_database_name(cx: &mut TestAppContext) {
        let (workspace, notes, books) = notes_with_books(2);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: books,
        };
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        assert!(is_drawn("view-block-title-1", cx));
        editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
        cx.run_until_parked();
        click("view-database-name", cx);
        assert!(!is_drawn("view-block-title-1", cx));
        click("view-database-name", cx);
        assert!(is_drawn("view-block-title-1", cx), "shown again");
    }
}
