//! Dragging a board's card to another column, or to another place in its
//! column (ADR 0008).
//!
//! A press on a card gets ready to drag it; a release without moving opens
//! its page, as a click on a gallery's card does. Once the mouse moves, the
//! card fades, a blue line shows where it would land (above a card, or at
//! the end of a column), and its title follows the pointer. Releasing moves
//! it with `Workspace::move_card`, as one undo step: its value becomes the
//! column's option, and when the board isn't sorted it also takes that
//! place in the manual order. Escape cancels.
//!
//! Like the table's row drag (see `row_selection`), this uses plain mouse
//! events: where the card lands needs the columns' and cards' positions,
//! recorded while they are drawn, and the UI tests can drive it.

use std::cell::RefCell;
use std::rc::Rc;

use atelier_core::{DocumentId, EditKind, SelectOptionId, ViewId};
use gpui::{
    AnyElement, Bounds, Context, MouseDownEvent, Pixels, Point, anchored, deferred, div, point,
    prelude::*, px,
};

use super::{Editor, displayed_title};
use crate::theme;

/// How far the mouse moves, in pixels, before a press becomes a drag.
const DRAG_START_DISTANCE: f32 = 4.;
/// Where the dragged card's title sits, from the pointer.
const DRAG_LABEL_OFFSET: f32 = 12.;

/// Where the boards' columns and cards were drawn in the last frame.
#[derive(Default)]
pub(super) struct BoardBounds {
    /// Each column: its database, its position on the board, its option
    /// and where it is.
    columns: Vec<(DocumentId, usize, Option<SelectOptionId>, Bounds<Pixels>)>,
    /// Each card: its database, its column's position, its row and where
    /// it is, top to bottom in each column.
    cards: Vec<(DocumentId, usize, DocumentId, Bounds<Pixels>)>,
}

/// The boards' bounds, shared with the canvases that record them.
pub(super) type SharedBoardBounds = Rc<RefCell<BoardBounds>>;

impl BoardBounds {
    /// Forgets the last frame's positions, before drawing again.
    pub(super) fn clear(&mut self) {
        self.columns.clear();
        self.cards.clear();
    }

    /// Records a column of a database's board.
    pub(super) fn record_column(
        &mut self,
        database: DocumentId,
        column: usize,
        option: Option<SelectOptionId>,
        bounds: Bounds<Pixels>,
    ) {
        self.columns.push((database, column, option, bounds));
    }

    /// Records a card of a database's board.
    pub(super) fn record_card(
        &mut self,
        database: DocumentId,
        column: usize,
        row: DocumentId,
        bounds: Bounds<Pixels>,
    ) {
        self.cards.push((database, column, row, bounds));
    }
}

/// Where a dragged card would land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CardTarget {
    /// The column's position on the board.
    pub(super) column: usize,
    /// The column's option (`None`: the column without a value).
    pub(super) option: Option<SelectOptionId>,
    /// The card it would go above; `None`: the end of the column.
    pub(super) before: Option<DocumentId>,
}

/// A card being dragged.
pub(super) struct CardDrag {
    database: DocumentId,
    view: ViewId,
    row: DocumentId,
    start_position: Point<Pixels>,
    /// Where the mouse is now.
    position: Point<Pixels>,
    /// Whether the mouse moved far enough: a drag, not a click.
    moved: bool,
    target: Option<CardTarget>,
}

impl Editor {
    /// Mouse press on a card: gets ready to drag it.
    pub(super) fn start_card_drag(
        &mut self,
        database: DocumentId,
        row: DocumentId,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self
            .workspace
            .database(database)
            .map(|found| self.shown_view(database, found).id)
        else {
            return;
        };
        self.close_fields(cx);
        self.card_drag = Some(CardDrag {
            database,
            view,
            row,
            start_position: event.position,
            position: event.position,
            moved: false,
            target: None,
        });
        cx.notify();
    }

    /// The mouse moved with the button held: updates where the card would
    /// land.
    pub(super) fn update_card_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((database, row)) = self
            .card_drag
            .as_ref()
            .map(|drag| (drag.database, drag.row))
        else {
            return;
        };
        let target = self.card_target_at(database, row, position);
        let Some(drag) = &mut self.card_drag else {
            return;
        };
        drag.position = position;
        let distance = position - drag.start_position;
        if distance.x.abs() > px(DRAG_START_DISTANCE) || distance.y.abs() > px(DRAG_START_DISTANCE)
        {
            drag.moved = true;
        }
        if drag.moved {
            drag.target = target;
        }
        cx.notify();
    }

    /// The button was released: opens the card's page after a click, or
    /// moves the card where the line was, as one undo step. Returns `false`
    /// when no card was pressed.
    pub(super) fn finish_card_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.card_drag.take() else {
            return false;
        };
        cx.notify();
        if !drag.moved {
            self.open_page(drag.row, cx);
            return true;
        }
        let Some(target) = drag.target else {
            return true;
        };
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.move_card(
            drag.database,
            drag.view,
            drag.row,
            target.option,
            target.before,
        ) {
            self.show_notice(error.to_string());
        }
        true
    }

    /// Escape during a drag: the card stays where it is. Returns `false`
    /// when no card was being dragged.
    pub(super) fn cancel_card_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.card_drag.take() else {
            return false;
        };
        cx.notify();
        drag.moved
    }

    /// Where the card `row` would land with the mouse at `position`: the
    /// column under the mouse (or the nearest one), above the first of its
    /// other cards whose middle is below the mouse, or at its end.
    fn card_target_at(
        &self,
        database: DocumentId,
        row: DocumentId,
        position: Point<Pixels>,
    ) -> Option<CardTarget> {
        let bounds = self.board_bounds.borrow();
        let distance_to = |column_bounds: &Bounds<Pixels>| {
            if position.x < column_bounds.left() {
                column_bounds.left() - position.x
            } else if position.x > column_bounds.right() {
                position.x - column_bounds.right()
            } else {
                px(0.)
            }
        };
        let &(_, column, option, _) = bounds
            .columns
            .iter()
            .filter(|(column_database, ..)| *column_database == database)
            .min_by(|first, second| {
                distance_to(&first.3)
                    .partial_cmp(&distance_to(&second.3))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })?;
        let before = bounds
            .cards
            .iter()
            .filter(|(card_database, card_column, card_row, _)| {
                *card_database == database && *card_column == column && *card_row != row
            })
            .find(|(.., card_bounds)| position.y < card_bounds.center().y)
            .map(|&(_, _, card_row, _)| card_row);
        Some(CardTarget {
            column,
            option,
            before,
        })
    }

    // --- Drawing ------------------------------------------------------------

    /// Whether this card is being dragged (it fades).
    pub(super) fn is_card_dragged(&self, row: DocumentId) -> bool {
        self.card_drag
            .as_ref()
            .is_some_and(|drag| drag.moved && drag.row == row)
    }

    /// Where the dragged card would land on a database's board, while one
    /// of its cards is dragged.
    pub(super) fn card_drop_target(&self, database: DocumentId) -> Option<CardTarget> {
        self.card_drag
            .as_ref()
            .filter(|drag| drag.moved && drag.database == database)?
            .target
    }

    /// The dragged card's title, following the pointer.
    pub(super) fn render_card_drag_label(&self) -> Option<AnyElement> {
        let drag = self.card_drag.as_ref().filter(|drag| drag.moved)?;
        let info = self.workspace.info(drag.row);
        let label = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
        let offset = px(DRAG_LABEL_OFFSET);
        Some(
            deferred(
                anchored()
                    .position(drag.position + point(offset, offset))
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .max_w(px(theme::SIDEBAR_DRAG_LABEL_WIDTH))
                            .h(px(theme::SIDEBAR_ROW_HEIGHT))
                            .px(px(10.))
                            .rounded(px(6.))
                            .bg(theme::surface())
                            .border_1()
                            .border_color(theme::border())
                            .shadow_lg()
                            .opacity(0.92)
                            .text_size(px(14.))
                            .text_color(theme::text())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(label),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}

/// The line showing where a dragged card would land.
pub(super) fn card_drop_line() -> AnyElement {
    div()
        .debug_selector(|| "card-drop-line".to_string())
        .h(px(3.))
        .rounded(px(2.))
        .bg(theme::accent())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyId, PropertyType, PropertyValue, ViewLayout, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    /// A "Tasks" board grouping by status, with Write (not started), Read
    /// and Ship (both done, in that order).
    fn tasks() -> (Workspace, DocumentId, PropertyId, [DocumentId; 3]) {
        let mut workspace = Workspace::new();
        let tasks = workspace.create_database("Tasks");
        let status = workspace
            .add_property(tasks, "Status", PropertyType::status_with_default_options())
            .unwrap();
        let options = workspace
            .database(tasks)
            .unwrap()
            .property(status)
            .unwrap()
            .kind
            .option_ids();
        let rows = [("Write", 0), ("Read", 2), ("Ship", 2)].map(|(title, option)| {
            let row = workspace.add_database_row(tasks, title).unwrap();
            workspace
                .set_property_value(row, status, PropertyValue::Status(options[option]))
                .unwrap();
            row
        });
        let view = workspace.database(tasks).unwrap().views()[0].id;
        workspace
            .edit_database(tasks, |database, _| {
                database.set_view_layout(view, ViewLayout::Board { group_by: None })
            })
            .unwrap();
        (workspace, tasks, status, rows)
    }

    fn center_of(selector: &'static str, cx: &mut VisualTestContext) -> Point<Pixels> {
        cx.run_until_parked();
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center()
    }

    /// Presses on `from`, moves in steps to `to`, and releases there.
    fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        for step in 1..=4 {
            let fraction = step as f32 / 4.;
            let position = point(
                from.x + (to.x - from.x) * fraction,
                from.y + (to.y - from.y) * fraction,
            );
            cx.simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
            cx.run_until_parked();
        }
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    /// The option index of a row's status (0 to 2), `None` without one.
    fn status_of(
        editor: &gpui::Entity<Editor>,
        tasks: DocumentId,
        status: PropertyId,
        row: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Option<usize> {
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(tasks).unwrap();
            let options = database.property(status).unwrap().kind.option_ids();
            let values = editor.workspace.property_values(row).unwrap();
            match database.visible_value(values, status) {
                Some(PropertyValue::Status(option)) => {
                    options.iter().position(|candidate| candidate == option)
                }
                _ => None,
            }
        })
    }

    #[gpui::test]
    fn a_card_dragged_to_another_column_takes_its_status(cx: &mut TestAppContext) {
        let (workspace, tasks, status, [write, _, _]) = tasks();
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1600.), px(1000.)));
        let from = center_of("board-card-1-0", cx);
        let to = center_of("board-new-card-3", cx);
        drag(from, to, cx);
        assert_eq!(status_of(&editor, tasks, status, write, cx), Some(2));
        assert_eq!(
            editor.read_with(cx, |editor, _| editor.history.current_page()),
            tasks
        );
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(status_of(&editor, tasks, status, write, cx), Some(0));
    }

    #[gpui::test]
    fn a_card_dragged_above_another_takes_its_place(cx: &mut TestAppContext) {
        let (workspace, tasks, _, [write, read, ship]) = tasks();
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1600.), px(1000.)));
        // Ship, below Read in the Done column, goes above it.
        let from = center_of("board-card-3-1", cx);
        let read_card = cx.debug_bounds("board-card-3-0").unwrap();
        let to = point(read_card.center().x, read_card.top() + px(4.));
        drag(from, to, cx);
        editor.read_with(cx, |editor, _| {
            let rows = editor.workspace.database(tasks).unwrap().rows().to_vec();
            assert_eq!(rows, [write, ship, read]);
        });
    }

    #[gpui::test]
    fn a_press_without_a_drag_opens_the_page(cx: &mut TestAppContext) {
        let (workspace, tasks, _, [write, _, _]) = tasks();
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        let card = center_of("board-card-1-0", cx);
        cx.simulate_click(card, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            editor.read_with(cx, |editor, _| editor.history.current_page()),
            write
        );
    }

    #[gpui::test]
    fn escape_cancels_a_card_drag(cx: &mut TestAppContext) {
        let (workspace, tasks, status, [write, _, _]) = tasks();
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1600.), px(1000.)));
        let from = center_of("board-card-1-0", cx);
        let to = center_of("board-new-card-3", cx);
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("card-drop-line").is_some(),
            "the line shows"
        );
        cx.simulate_keystrokes("escape");
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(status_of(&editor, tasks, status, write, cx), Some(0));
        assert_eq!(
            editor.read_with(cx, |editor, _| editor.history.current_page()),
            tasks
        );
    }
}
