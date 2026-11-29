//! A whiteboard shown in the window (ADR 0025): its canvas of dots, its
//! title, and the cards of the documents placed on it.
//!
//! A board lies right on the app's background (its colour, grain and
//! dots), not in the page's white sheet. It fills the whole window: a
//! pinned sidebar is transparent and lets the board show through, a
//! floating one covers it. Its title, its toolbar and the top bar (with the
//! path) stay in the part right of a pinned sidebar.
//!
//! - Scrolling moves around the canvas; pinching, or Cmd with the scroll
//!   wheel, zooms around the pointer. Each board's framing is remembered for
//!   the session, so going back to a board finds it as it was left.
//! - A card is dragged by pressing on it; double-clicking it opens its
//!   document. Dragging on the canvas never reorders the sidebar (see
//!   `Workspace::move_whiteboard_card`); dragged over the sidebar, the card
//!   leaves the board for the tree, where it is dropped (see
//!   `document_drop`). A document dragged from the tree lands on the board
//!   where it is dropped, an outline showing where its card would go.
//! - The toolbar at the bottom adds a page, a database or a whiteboard at
//!   the centre of the view, and opens it, ready for its title.
//! - A click on the title renames the board in place; a click on its icon
//!   opens the icon picker.
//! - Shift+click adds a card to the selection, or takes it out; a click on
//!   another card or on the canvas, or Escape, leaves the selection. A
//!   right-click on a card selects it (or keeps the selection it belongs
//!   to) and opens the cards' menu: "Collapse to page" (ADR 0028). Selecting
//!   by dragging a rectangle comes later.
//! - Cmd+/ (Cmd+: on a French keyboard) opens the cards' menu under the
//!   last selected card, its line highlighted: Enter picks it, Escape
//!   closes the menu and keeps the selection.
//!
//! The rules (where a card goes, what a move changes) are in the core; this
//! file turns pixels into canvas points and back, and draws.

use std::{cell::Cell, rc::Rc};

use atelier_core::{
    CanvasPoint, Caret, DocumentId, DocumentKind, EditKind, PageCaret, PagePlace, Whiteboard,
};
use gpui::{
    AnyElement, Bounds, BoxShadow, Context, CursorStyle, MouseButton, MouseDownEvent,
    MouseMoveEvent, PinchEvent, Pixels, Point, ScrollDelta, ScrollEvent, Window, canvas, div, fill,
    point, prelude::*, px, size,
};

use super::document_drop::DocumentDrop;
use super::icon_picker::displayed_icon;
use super::menu::{self, Shortcut};
use super::text_field::TextField;
use super::{Editor, displayed_title};
use crate::theme;

/// How far the mouse moves, in pixels, before a press on a card becomes a
/// drag.
const DRAG_START_DISTANCE: f32 = 4.;

/// Pixels of a scroll by lines (a mouse wheel), per line.
const PIXELS_PER_SCROLL_LINE: f32 = 40.;

/// How fast Cmd+scroll zooms: the zoom is multiplied by `e` to the power of
/// this times the pixels scrolled.
const SCROLL_ZOOM_SPEED: f32 = 0.01;

/// What part of a board the window shows: the canvas point at the view's
/// top-left corner, and the zoom (1 is 100 %).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Camera {
    /// The canvas point at the view's top-left corner.
    pub(super) origin: CanvasPoint,
    /// Screen pixels per canvas unit.
    pub(super) zoom: f32,
}

impl Default for Camera {
    /// A board opened for the first time: at 100 %, its origin a little
    /// inside the view.
    fn default() -> Self {
        Self {
            origin: CanvasPoint::new(
                -theme::WHITEBOARD_FIRST_VIEW_MARGIN,
                -theme::WHITEBOARD_FIRST_VIEW_MARGIN,
            ),
            zoom: 1.,
        }
    }
}

impl Camera {
    /// The canvas point under `screen_point`, in a view drawn in `view`.
    pub(super) fn to_canvas(
        self,
        screen_point: Point<Pixels>,
        view: Bounds<Pixels>,
    ) -> CanvasPoint {
        CanvasPoint::new(
            self.origin.x + f32::from(screen_point.x - view.origin.x) / self.zoom,
            self.origin.y + f32::from(screen_point.y - view.origin.y) / self.zoom,
        )
    }

    /// Where `canvas_point` is, in pixels from the view's top-left corner.
    pub(super) fn to_view(self, canvas_point: CanvasPoint) -> Point<Pixels> {
        point(
            px((canvas_point.x - self.origin.x) * self.zoom),
            px((canvas_point.y - self.origin.y) * self.zoom),
        )
    }

    /// Zooms by `factor`, keeping the canvas point under `screen_point`
    /// where it is. The zoom stays within [`theme::WHITEBOARD_ZOOM_RANGE`].
    pub(super) fn zoom_around(
        &mut self,
        factor: f32,
        screen_point: Point<Pixels>,
        view: Bounds<Pixels>,
    ) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let anchor = self.to_canvas(screen_point, view);
        let (closest, farthest) = theme::WHITEBOARD_ZOOM_RANGE;
        self.zoom = (self.zoom * factor).clamp(closest, farthest);
        self.origin = CanvasPoint::new(
            anchor.x - f32::from(screen_point.x - view.origin.x) / self.zoom,
            anchor.y - f32::from(screen_point.y - view.origin.y) / self.zoom,
        );
    }

    /// Moves the view by `delta` pixels (a scroll): the canvas follows the
    /// fingers.
    pub(super) fn pan(&mut self, delta: Point<f32>) {
        self.origin = CanvasPoint::new(
            self.origin.x - delta.x / self.zoom,
            self.origin.y - delta.y / self.zoom,
        );
    }
}

/// A press on a card, until the mouse is released.
#[derive(Clone, Copy, Debug)]
struct CardPress {
    /// The document the card opens.
    document: DocumentId,
    /// Where the mouse was pressed, on screen.
    pressed_at: Point<Pixels>,
    /// Where the card's corner was, on the canvas, when pressed.
    card_start: CanvasPoint,
    /// Where the card is drawn while dragged; `None` until the press
    /// became a drag.
    dragged_to: Option<CanvasPoint>,
    /// Where the mouse is now, on screen.
    position: Point<Pixels>,
    /// Whether the dragged card is over the sidebar: it then goes back to
    /// its place, faded, and its document would land in the tree.
    over_sidebar: bool,
    /// Where its document would land in the tree, over the sidebar.
    tree_drop: Option<PagePlace>,
}

/// The whiteboard shown in the window.
#[derive(Debug)]
pub(super) struct WhiteboardView {
    /// The board shown.
    pub(super) id: DocumentId,
    /// What part of it the window shows.
    pub(super) camera: Camera,
    /// A press on a card, if any.
    press: Option<CardPress>,
    /// Where the canvas was drawn last, on screen: what turns the mouse's
    /// pixels into canvas points.
    canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The title's field while the board is renamed.
    pub(super) title_field: Option<TextField>,
    /// The selected cards' documents, in the order they were selected.
    pub(super) selected_cards: Vec<DocumentId>,
    /// The cards' menu, while it is open.
    card_menu: Option<CardMenu>,
}

/// The menu of the selected cards, while it is open.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CardMenu {
    /// Where its top-left corner is, in the window.
    position: Point<Pixels>,
    /// Whether its line ("Collapse to page") is highlighted, so that Enter
    /// picks it: from the start when the keyboard opened the menu, after
    /// Up or Down when the mouse did.
    is_highlighted: bool,
}

impl WhiteboardView {
    /// Where the canvas was drawn last, on screen; `None` before the first
    /// frame.
    pub(super) fn canvas_bounds(&self) -> Option<Bounds<Pixels>> {
        self.canvas_bounds.get()
    }

    fn new(id: DocumentId, camera: Camera) -> Self {
        Self {
            id,
            camera,
            press: None,
            canvas_bounds: Rc::default(),
            title_field: None,
            selected_cards: Vec::new(),
            card_menu: None,
        }
    }
}

impl Editor {
    /// The board's title field, while the board is renamed.
    pub(super) fn whiteboard_title_field(&self) -> Option<&TextField> {
        self.whiteboard.as_ref()?.title_field.as_ref()
    }

    /// Whether a whiteboard fills the window instead of a page.
    pub(super) fn shows_whiteboard(&self) -> bool {
        self.whiteboard.is_some()
    }

    /// Whether the page's keys (typing, arrows, Enter…) reach the page: not
    /// while a whiteboard is shown, unless a field or the sidebar's tree
    /// has the keyboard.
    pub(super) fn keys_go_to_page(&self) -> bool {
        !self.shows_whiteboard()
            || self.has_focused_field()
            || self.sidebar_keyboard_target().is_some()
    }

    /// Shows `board`, framed as it was left in this session. The page under
    /// it keeps its cursor for when the user comes back.
    pub(super) fn show_whiteboard(&mut self, board: DocumentId) {
        self.leave_whiteboard();
        // Opened for the first time, the canvas's origin is right of a
        // pinned sidebar, not under it.
        let free_left = self.sidebar_motion.layout().page_left - theme::PAGE_INSET;
        let camera = self
            .whiteboard_cameras
            .get(&board)
            .copied()
            .unwrap_or_else(|| {
                let mut camera = Camera::default();
                camera.origin.x -= free_left;
                camera
            });
        self.whiteboard = Some(WhiteboardView::new(board, camera));
    }

    /// Stops showing the whiteboard, if one is shown: saves its title and
    /// remembers its framing.
    pub(super) fn leave_whiteboard(&mut self) {
        self.finish_renaming_whiteboard();
        if let Some(view) = self.whiteboard.take() {
            self.whiteboard_cameras.insert(view.id, view.camera);
        }
    }

    /// Starts an undo step for a change made on the board: undo brings the
    /// window back to the board, not to a page.
    fn start_whiteboard_undo_step(&mut self, board: DocumentId) {
        self.workspace.start_undo_step(
            PageCaret {
                page: board,
                caret: Caret::new(0, 0),
            },
            EditKind::Other,
        );
    }

    /// "New whiteboard" in the sidebar: creates an empty top-level board
    /// and opens it, its title ready to type.
    pub(super) fn create_top_level_whiteboard(&mut self, cx: &mut Context<Self>) {
        self.start_undo_step(EditKind::Other);
        let board = self.workspace.create_whiteboard("");
        self.open_document(board, cx);
        self.start_renaming_whiteboard(cx);
    }

    /// `/whiteboard`: creates an empty board linked at `block_index` of the
    /// open page, and opens it, its title ready to type.
    pub(super) fn create_sub_whiteboard(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let parent = self.shown_page;
        if let Some(board) = self
            .workspace
            .create_sub_whiteboard(parent, block_index, "")
        {
            self.open_document(board, cx);
            self.start_renaming_whiteboard(cx);
        }
    }

    /// The toolbar's buttons: creates a document of `kind` at the centre of
    /// the view, then opens it, ready for its title. Back returns to the
    /// board.
    fn create_on_shown_whiteboard(&mut self, kind: DocumentKind, cx: &mut Context<Self>) {
        let Some(view) = &self.whiteboard else {
            return;
        };
        let board = view.id;
        let center = match view.canvas_bounds.get() {
            Some(bounds) => view.camera.to_canvas(bounds.center(), bounds),
            None => CanvasPoint::default(),
        };
        let corner = CanvasPoint::new(
            center.x - theme::WHITEBOARD_CARD_WIDTH / 2.,
            center.y - theme::WHITEBOARD_CARD_HEIGHT / 2.,
        );
        self.start_whiteboard_undo_step(board);
        let Some(document) = self.workspace.create_on_whiteboard(board, kind, "", corner) else {
            return cx.notify();
        };
        if kind == DocumentKind::Database {
            return self.open_new_database(document, cx);
        }
        self.open_document(document, cx);
        if kind == DocumentKind::Whiteboard {
            self.start_renaming_whiteboard(cx);
        }
    }

    // --- The title ------------------------------------------------------------

    /// Turns the board's title into a field, its whole text selected.
    pub(super) fn start_renaming_whiteboard(&mut self, cx: &mut Context<Self>) {
        let Some(board) = self.whiteboard.as_ref().map(|view| view.id) else {
            return;
        };
        let title = self
            .workspace
            .info(board)
            .map(|info| info.title.clone())
            .unwrap_or_default();
        if let Some(view) = &mut self.whiteboard {
            view.title_field = Some(TextField::all_selected(title));
        }
        cx.notify();
    }

    /// Saves the typed title and closes the field. Returns `false` when the
    /// field wasn't open.
    pub(super) fn finish_renaming_whiteboard(&mut self) -> bool {
        let Some(view) = &mut self.whiteboard else {
            return false;
        };
        let Some(field) = view.title_field.take() else {
            return false;
        };
        let board = view.id;
        let unchanged = self
            .workspace
            .info(board)
            .is_some_and(|info| info.title == field.text());
        if !unchanged {
            self.start_whiteboard_undo_step(board);
            self.workspace.rename_whiteboard(board, field.text());
        }
        true
    }

    // --- The mouse ------------------------------------------------------------

    /// Scrolling moves around; Cmd+scroll zooms around the pointer.
    fn on_whiteboard_scroll(
        &mut self,
        event: &ScrollEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &mut self.whiteboard else {
            return;
        };
        let Some(bounds) = view.canvas_bounds.get() else {
            return;
        };
        let delta = match event.delta {
            ScrollDelta::Pixels(delta) => point(f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(lines) => point(
                lines.x * PIXELS_PER_SCROLL_LINE,
                lines.y * PIXELS_PER_SCROLL_LINE,
            ),
        };
        if event.modifiers.platform {
            let factor = (delta.y * SCROLL_ZOOM_SPEED).exp();
            view.camera.zoom_around(factor, event.position, bounds);
        } else {
            view.camera.pan(delta);
        }
        cx.notify();
    }

    /// Pinching zooms around the fingers.
    fn on_whiteboard_pinch(&mut self, event: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.whiteboard else {
            return;
        };
        let Some(bounds) = view.canvas_bounds.get() else {
            return;
        };
        view.camera
            .zoom_around(1. + event.delta, event.position, bounds);
        cx.notify();
    }

    /// A press on a card: a drag may start. Two clicks open its document.
    fn on_card_mouse_down(
        &mut self,
        document: DocumentId,
        card_start: CanvasPoint,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        if event.click_count >= 2 {
            if let Some(view) = &mut self.whiteboard {
                view.press = None;
            }
            return self.open_document(document, cx);
        }
        if let Some(view) = &mut self.whiteboard {
            view.card_menu = None;
            if event.modifiers.shift {
                // Shift+click selects; it never drags.
                if let Some(index) = view
                    .selected_cards
                    .iter()
                    .position(|&each| each == document)
                {
                    view.selected_cards.remove(index);
                } else {
                    view.selected_cards.push(document);
                }
                return cx.notify();
            }
            if !view.selected_cards.contains(&document) {
                view.selected_cards.clear();
            }
            view.press = Some(CardPress {
                document,
                pressed_at: event.position,
                card_start,
                dragged_to: None,
                position: event.position,
                over_sidebar: false,
                tree_drop: None,
            });
        }
        cx.notify();
    }

    /// A right-click on a card: selects it, unless it is already selected
    /// with others, and opens the cards' menu at the pointer.
    fn on_card_right_mouse_down(
        &mut self,
        document: DocumentId,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        if let Some(view) = &mut self.whiteboard {
            if !view.selected_cards.contains(&document) {
                view.selected_cards = vec![document];
            }
            view.press = None;
            view.card_menu = Some(CardMenu {
                position: event.position,
                is_highlighted: false,
            });
        }
        cx.notify();
    }

    /// A press on the canvas, outside the cards: leaves the selection.
    fn on_canvas_mouse_down(&mut self, cx: &mut Context<Self>) {
        if self.clear_card_selection(cx) {
            cx.notify();
        }
    }

    /// Escape on a board: closes the cards' menu, or else leaves the
    /// selection. Returns `false` when there was neither.
    pub(super) fn escape_card_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = &mut self.whiteboard else {
            return false;
        };
        if view.card_menu.take().is_some() {
            cx.notify();
            return true;
        }
        self.clear_card_selection(cx)
    }

    /// Leaves the cards' selection and closes their menu. Returns `false`
    /// when no card was selected.
    fn clear_card_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = &mut self.whiteboard else {
            return false;
        };
        view.card_menu = None;
        if view.selected_cards.is_empty() {
            return false;
        }
        view.selected_cards.clear();
        cx.notify();
        true
    }

    /// Cmd+/ on a board: opens the selected cards' menu under the last
    /// selected card, its line highlighted, or closes it when open. Does
    /// nothing without a selected card.
    pub(super) fn toggle_card_menu_from_keyboard(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.whiteboard else {
            return;
        };
        if view.card_menu.is_some() {
            if let Some(view) = &mut self.whiteboard {
                view.card_menu = None;
            }
            return cx.notify();
        }
        let Some(position) = self.card_menu_position_under_selection() else {
            return;
        };
        if let Some(view) = &mut self.whiteboard {
            view.card_menu = Some(CardMenu {
                position,
                is_highlighted: true,
            });
        }
        cx.notify();
    }

    /// Where the keyboard opens the cards' menu: under the last selected
    /// card, at its left edge. `None` without a selected card on the board,
    /// or before the canvas was drawn.
    fn card_menu_position_under_selection(&self) -> Option<Point<Pixels>> {
        let view = self.whiteboard.as_ref()?;
        let last_selected = *view.selected_cards.last()?;
        let board = self.workspace.whiteboard(view.id)?;
        let card = board
            .cards
            .iter()
            .find(|card| card.document() == Some(last_selected))?;
        let canvas = view.canvas_bounds()?;
        let corner = canvas.origin + view.camera.to_view(card.position);
        let card_height = px(theme::WHITEBOARD_CARD_HEIGHT * view.camera.zoom);
        Some(point(
            corner.x,
            corner.y + card_height + px(theme::SUBMENU_GAP),
        ))
    }

    /// Up or Down while the cards' menu is open: highlights its line.
    /// Returns `false` when the menu isn't open (or a field has the
    /// keyboard).
    pub(super) fn move_card_menu_highlight(&mut self, cx: &mut Context<Self>) -> bool {
        if self.has_focused_field() {
            return false;
        }
        let Some(menu) = self
            .whiteboard
            .as_mut()
            .and_then(|view| view.card_menu.as_mut())
        else {
            return false;
        };
        menu.is_highlighted = true;
        cx.notify();
        true
    }

    /// Enter while the cards' menu is open: picks its highlighted line.
    /// Returns `false` when the menu isn't open (or a field has the
    /// keyboard).
    pub(super) fn pick_highlighted_card_menu_line(&mut self, cx: &mut Context<Self>) -> bool {
        if self.has_focused_field() {
            return false;
        }
        let Some(menu) = self.whiteboard.as_ref().and_then(|view| view.card_menu) else {
            return false;
        };
        if menu.is_highlighted {
            self.collapse_selected_cards_to_page(cx);
        }
        true
    }

    /// "Collapse to page" on the selected cards (ADR 0028): their documents
    /// go into a new page, whose card takes the first card's place, and the
    /// new page opens, ready for its title. One undo step puts everything
    /// back.
    fn collapse_selected_cards_to_page(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &mut self.whiteboard else {
            return;
        };
        let board = view.id;
        let selected = std::mem::take(&mut view.selected_cards);
        view.card_menu = None;
        if selected.is_empty() {
            return cx.notify();
        }
        self.start_whiteboard_undo_step(board);
        match self.workspace.collapse_cards_to_page(board, &selected) {
            Some(new_page) => self.open_document(new_page, cx),
            None => cx.notify(),
        }
    }

    /// Whether a card is pressed on the board: the window's mouse moves go
    /// to it (they reach the window even over a floating sidebar).
    pub(super) fn has_card_press(&self) -> bool {
        self.whiteboard
            .as_ref()
            .is_some_and(|view| view.press.is_some())
    }

    /// The mouse moves with a card pressed: the card follows it, once it
    /// moved far enough to be a drag. Over the sidebar, its document would
    /// land in the tree instead.
    pub(super) fn update_card_press(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let over_sidebar = self.pointer_is_on_sidebar(event.position);
        let Some(view) = &mut self.whiteboard else {
            return;
        };
        let zoom = view.camera.zoom;
        let Some(press) = &mut view.press else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            view.press = None;
            return cx.notify();
        }
        let moved = event.position - press.pressed_at;
        let distance = f32::from(moved.x).hypot(f32::from(moved.y));
        if press.dragged_to.is_none() && distance < DRAG_START_DISTANCE {
            return;
        }
        press.dragged_to = Some(CanvasPoint::new(
            press.card_start.x + f32::from(moved.x) / zoom,
            press.card_start.y + f32::from(moved.y) / zoom,
        ));
        press.position = event.position;
        press.over_sidebar = over_sidebar;
        let document = press.document;
        let tree_drop = over_sidebar
            .then(|| self.sidebar_drop_at(document, event.position))
            .flatten();
        if let Some(press) = self
            .whiteboard
            .as_mut()
            .and_then(|view| view.press.as_mut())
        {
            press.tree_drop = tree_drop;
        }
        self.follow_tree_place(tree_drop, cx);
        if over_sidebar {
            self.scroll_sidebar_near_edges(event.position.y);
        }
        cx.notify();
    }

    /// Escape while a card is dragged: it goes back to its place. Returns
    /// `false` when no card was dragged.
    pub(super) fn cancel_card_press(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = &mut self.whiteboard else {
            return false;
        };
        let was_dragged = view
            .press
            .take()
            .is_some_and(|press| press.dragged_to.is_some());
        self.pending_unfold = None;
        cx.notify();
        was_dragged
    }

    /// The document of the card dragged on the board.
    pub(super) fn card_press_document(&self) -> Option<DocumentId> {
        let press = self.whiteboard.as_ref()?.press?;
        press.dragged_to.map(|_| press.document)
    }

    /// Where the dragged card's document would land in the tree.
    pub(super) fn card_press_tree_place(&self) -> Option<PagePlace> {
        self.whiteboard.as_ref()?.press?.tree_drop
    }

    /// Over the sidebar, the dragged card's document and the pointer, for
    /// its label.
    pub(super) fn card_press_label_place(&self) -> Option<(DocumentId, Point<Pixels>)> {
        let press = self.whiteboard.as_ref()?.press?;
        press
            .over_sidebar
            .then_some((press.document, press.position))
    }

    /// The mouse is released: a dragged card stays where it was dropped, in
    /// one undo step.
    fn on_whiteboard_mouse_up(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &mut self.whiteboard else {
            return;
        };
        let board = view.id;
        let Some(press) = view.press.take() else {
            return;
        };
        self.pending_unfold = None;
        if press.over_sidebar {
            // Over the sidebar, the card's document goes to the tree, or
            // the card stays where it was.
            if let Some(place) = press.tree_drop {
                if let Some(view) = &mut self.whiteboard {
                    view.selected_cards.retain(|&each| each != press.document);
                }
                self.drop_document(press.document, DocumentDrop::Tree(place), cx);
            }
        } else if let Some(dropped_at) = press.dragged_to {
            self.start_whiteboard_undo_step(board);
            self.workspace
                .move_whiteboard_card(board, press.document, dropped_at);
        }
        cx.notify();
    }

    // --- Drawing ----------------------------------------------------------------

    /// The board: its canvas with its cards over the whole window, then its
    /// title and its toolbar in the part from `free_left`, right of a
    /// pinned sidebar.
    pub(super) fn render_whiteboard(&self, free_left: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(view) = &self.whiteboard else {
            return div().into_any_element();
        };
        let Some(board) = self.workspace.whiteboard(view.id) else {
            return div().into_any_element();
        };
        let camera = view.camera;
        let canvas_bounds = view.canvas_bounds.clone();
        div()
            .id("whiteboard-canvas")
            .debug_selector(|| "whiteboard-canvas".to_string())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|editor, _, _, cx| editor.on_canvas_mouse_down(cx)),
            )
            .on_scroll(cx.listener(Self::on_whiteboard_scroll))
            .on_pinch(cx.listener(Self::on_whiteboard_pinch))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|editor, _, _, cx| editor.on_whiteboard_mouse_up(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|editor, _, _, cx| editor.on_whiteboard_mouse_up(cx)),
            )
            .child(dot_grid(camera, canvas_bounds))
            .children(self.render_cards(board, view, cx))
            .children(self.render_card_drop_outline(view))
            .child(self.render_whiteboard_title(board, view, free_left, cx))
            .child(self.render_whiteboard_toolbar(free_left, cx))
            .into_any_element()
    }

    /// The cards, back to front; a dragged card is drawn where the mouse
    /// holds it.
    fn render_cards(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let camera = view.camera;
        let zoom = camera.zoom;
        board
            .cards
            .iter()
            .enumerate()
            .filter_map(|(card_index, card)| {
                let document = card.document()?;
                let press = view.press.filter(|press| press.document == document);
                // Over the sidebar, the card waits at its place, faded.
                let leaves_for_tree = press.is_some_and(|press| press.over_sidebar);
                let dragged_to = press
                    .filter(|_| !leaves_for_tree)
                    .and_then(|press| press.dragged_to);
                let corner = dragged_to.unwrap_or(card.position);
                let card_start = card.position;
                let is_selected = view.selected_cards.contains(&document);
                let screen_corner = camera.to_view(corner);
                let info = self.workspace.info(document);
                let title =
                    displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
                let card_element = div()
                    .id(("whiteboard-card", card_index))
                    .debug_selector(move || format!("whiteboard-card-{card_index}"))
                    .absolute()
                    .left(screen_corner.x)
                    .top(screen_corner.y)
                    .w(px(theme::WHITEBOARD_CARD_WIDTH * zoom))
                    .h(px(theme::WHITEBOARD_CARD_HEIGHT * zoom))
                    .px(px(theme::WHITEBOARD_CARD_PADDING * zoom))
                    .flex()
                    .items_center()
                    .gap(px(8. * zoom))
                    .rounded(px(theme::WHITEBOARD_CARD_RADIUS * zoom))
                    .bg(theme::surface())
                    .border_1()
                    .border_color(if dragged_to.is_some() || is_selected {
                        theme::whiteboard_card_dragged_outline()
                    } else {
                        theme::border()
                    })
                    .shadow(vec![BoxShadow {
                        color: theme::whiteboard_card_shadow(),
                        offset: point(px(0.), px(2. * zoom)),
                        blur_radius: px(8. * zoom),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .text_size(px(theme::WHITEBOARD_CARD_TEXT_SIZE * zoom))
                    .line_height(px(theme::WHITEBOARD_CARD_TEXT_SIZE * 1.3 * zoom))
                    .overflow_hidden()
                    .cursor(CursorStyle::PointingHand)
                    .when(leaves_for_tree, |card| card.opacity(0.4))
                    .child(div().flex_none().child(displayed_icon(info)))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            editor.on_card_mouse_down(document, card_start, event, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            editor.on_card_right_mouse_down(document, event, cx);
                        }),
                    );
                // Selected cards are tinted like selected blocks.
                let card_element = card_element.when(is_selected, |card| {
                    card.child(div().absolute().inset_0().bg(theme::block_selection()))
                });
                Some(card_element.into_any_element())
            })
            .collect()
    }

    /// Where a document dragged from the tree would land on the board: the
    /// outline of its card.
    fn render_card_drop_outline(&self, view: &WhiteboardView) -> Option<AnyElement> {
        let Some(DocumentDrop::Whiteboard(corner)) = self.sidebar_drag_drop() else {
            return None;
        };
        let zoom = view.camera.zoom;
        let screen_corner = view.camera.to_view(corner);
        Some(
            div()
                .debug_selector(|| "whiteboard-drop-outline".to_string())
                .absolute()
                .left(screen_corner.x)
                .top(screen_corner.y)
                .w(px(theme::WHITEBOARD_CARD_WIDTH * zoom))
                .h(px(theme::WHITEBOARD_CARD_HEIGHT * zoom))
                .rounded(px(theme::WHITEBOARD_CARD_RADIUS * zoom))
                .border_2()
                .border_color(theme::accent())
                .into_any_element(),
        )
    }

    /// The cards' menu, at the pointer, while it is open.
    pub(super) fn render_card_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.whiteboard.as_ref()?;
        let card_menu = view.card_menu?;
        let position = card_menu.position;
        let title = match view.selected_cards.len() {
            1 => "1 card".to_string(),
            count => format!("{count} cards"),
        };
        let collapse = menu::button(
            "card-menu-collapse-to-page",
            "icons/folder-input.svg",
            "Collapse to page",
            Shortcut::None,
        )
        .debug_selector(|| "card-menu-collapse-to-page".to_string())
        .on_click(cx.listener(|editor, _, window, cx| {
            window.focus(&editor.focus_handle, cx);
            editor.collapse_selected_cards_to_page(cx);
        }))
        .when(card_menu.is_highlighted, |line| line.bg(theme::hover()));
        let collapse = self.with_menu_hover(collapse, ("card-menu", 0), cx);
        let panel = menu::panel("card-menu")
            .debug_selector(|| "card-menu".to_string())
            .child(self.popover_layers())
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                if let Some(view) = &mut editor.whiteboard
                    && view.card_menu.take().is_some()
                {
                    cx.notify();
                }
            }))
            .child(menu::title(title))
            .child(menu::group().child(collapse));
        Some(menu::at_position(position, menu::fade_in("card-menu-fade", panel)).into_any_element())
    }

    /// The board's icon and title, top left, under the top bar: a click
    /// on the icon opens the icon picker, a click on the title renames the
    /// board.
    fn render_whiteboard_title(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        free_left: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let board_id = view.id;
        let icon = div()
            .id("whiteboard-icon")
            .debug_selector(|| "whiteboard-icon".to_string())
            .size(px(30.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .text_size(px(20.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::hover()))
            .child(displayed_icon(self.workspace.info(board_id)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.open_icon_picker(board_id, window.mouse_position(), cx);
            }));
        let title = match &view.title_field {
            Some(field) => field.render(div().flex().items_center().min_w(px(120.)), "Untitled"),
            None if board.title.is_empty() => div()
                .text_color(theme::placeholder())
                .child("Untitled")
                .into_any_element(),
            None => div()
                .truncate()
                .child(board.title.clone())
                .into_any_element(),
        };
        let title = div()
            .id("whiteboard-title")
            .debug_selector(|| "whiteboard-title".to_string())
            .min_w_0()
            .px(px(6.))
            .rounded(px(6.))
            .cursor(CursorStyle::IBeam)
            .hover(|style| style.bg(theme::hover()))
            .child(title)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                if editor.finish_renaming_whiteboard() {
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|editor, _, window, cx| {
                let is_renaming = editor
                    .whiteboard
                    .as_ref()
                    .is_some_and(|view| view.title_field.is_some());
                if !is_renaming {
                    window.focus(&editor.focus_handle, cx);
                    editor.start_renaming_whiteboard(cx);
                }
            }));
        div()
            .absolute()
            .top(px(theme::WHITEBOARD_TITLE_TOP))
            .left(px(free_left + theme::WHITEBOARD_TITLE_LEFT))
            .max_w(px(480.))
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(22.))
            .line_height(px(30.))
            .font_weight(theme::UI_MEDIUM_WEIGHT)
            .child(icon)
            .child(title)
            .into_any_element()
    }

    /// The toolbar at the bottom: a new page, database or whiteboard.
    fn render_whiteboard_toolbar(&self, free_left: f32, cx: &mut Context<Self>) -> AnyElement {
        let tool = |id: &'static str, icon: &'static str, label: &'static str, kind| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(8.))
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::hover()))
                .child(
                    gpui::svg()
                        .path(icon)
                        .size(px(16.))
                        .text_color(theme::text()),
                )
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |editor, _, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.create_on_shown_whiteboard(kind, cx);
                }))
        };
        div()
            .absolute()
            .bottom(px(20.))
            .left(px(free_left))
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .p(px(4.))
                    .rounded(px(12.))
                    .bg(theme::surface())
                    .border_1()
                    .border_color(theme::border())
                    .shadow(vec![BoxShadow {
                        color: theme::menu_shadow(),
                        offset: point(px(0.), px(4.)),
                        blur_radius: px(16.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .text_size(px(14.))
                    .child(tool(
                        "whiteboard-new-page",
                        "icons/file.svg",
                        "Page",
                        DocumentKind::Page,
                    ))
                    .child(tool(
                        "whiteboard-new-database",
                        "icons/database.svg",
                        "Database",
                        DocumentKind::Database,
                    ))
                    .child(tool(
                        "whiteboard-new-whiteboard",
                        "icons/presentation.svg",
                        "Whiteboard",
                        DocumentKind::Whiteboard,
                    )),
            )
            .into_any_element()
    }
}

/// The canvas's dots, the app background's own, following the camera; and
/// the canvas's place on screen, kept in `canvas_bounds` for the mouse.
/// Zoomed out, every other dot goes, so they never crowd. The grain is the
/// app background's, under the board.
fn dot_grid(camera: Camera, canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>) -> impl IntoElement {
    canvas(
        move |bounds, _, _| canvas_bounds.set(Some(bounds)),
        move |bounds, _, window, _| {
            let mut pitch = theme::DOT_PITCH;
            while pitch * camera.zoom < theme::WHITEBOARD_MIN_DOT_SPACING {
                pitch *= 2.;
            }
            let diameter = theme::BACKGROUND_DOT_DIAMETER;
            let dot_size = size(px(diameter), px(diameter));
            let last = camera.to_canvas(bounds.bottom_right(), bounds);
            let mut canvas_y = (camera.origin.y / pitch).ceil() * pitch;
            while canvas_y <= last.y {
                let mut canvas_x = (camera.origin.x / pitch).ceil() * pitch;
                while canvas_x <= last.x {
                    let on_screen =
                        bounds.origin + camera.to_view(CanvasPoint::new(canvas_x, canvas_y));
                    let corner = on_screen - point(px(diameter / 2.), px(diameter / 2.));
                    window.paint_quad(
                        fill(Bounds::new(corner, dot_size), theme::background_dot())
                            .corner_radii(px(diameter / 2.)),
                    );
                    canvas_x += pitch;
                }
                canvas_y += pitch;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Workspace};
    use gpui::{
        Entity, Modifiers, MouseDownEvent, MouseUpEvent, TestAppContext, TouchPhase,
        VisualTestContext,
    };

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    fn view() -> Bounds<Pixels> {
        Bounds::new(point(px(100.), px(50.)), size(px(800.), px(600.)))
    }

    #[test]
    fn a_point_goes_to_the_canvas_and_back() {
        let camera = Camera {
            origin: CanvasPoint::new(-40., 30.),
            zoom: 2.,
        };
        let canvas_point = camera.to_canvas(point(px(300.), px(250.)), view());
        assert_eq!(canvas_point, CanvasPoint::new(60., 130.));
        assert_eq!(
            view().origin + camera.to_view(canvas_point),
            point(px(300.), px(250.))
        );
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut camera = Camera::default();
        let pointer = point(px(420.), px(310.));
        let before = camera.to_canvas(pointer, view());
        camera.zoom_around(1.5, pointer, view());
        assert_eq!(camera.zoom, 1.5);
        let after = camera.to_canvas(pointer, view());
        assert!((after.x - before.x).abs() < 1e-3 && (after.y - before.y).abs() < 1e-3);
    }

    #[test]
    fn the_zoom_stays_in_its_range() {
        let mut camera = Camera::default();
        camera.zoom_around(1000., point(px(0.), px(0.)), view());
        assert_eq!(camera.zoom, theme::WHITEBOARD_ZOOM_RANGE.1);
        camera.zoom_around(0.0001, point(px(0.), px(0.)), view());
        assert_eq!(camera.zoom, theme::WHITEBOARD_ZOOM_RANGE.0);
        camera.zoom_around(f32::NAN, point(px(0.), px(0.)), view());
        assert_eq!(camera.zoom, theme::WHITEBOARD_ZOOM_RANGE.0);
    }

    #[test]
    fn scrolling_moves_the_canvas_with_the_fingers() {
        let mut camera = Camera {
            origin: CanvasPoint::new(0., 0.),
            zoom: 2.,
        };
        camera.pan(point(10., -20.));
        assert_eq!(camera.origin, CanvasPoint::new(-5., 10.));
    }

    // --- In the window ----------------------------------------------------

    /// A page "Notes" ("Hello" under its title), and a board "Board"
    /// holding a page "Kyoto" at the canvas's origin.
    fn notes_and_board() -> (Workspace, DocumentId, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        workspace.edit_page(notes, |page| page.blocks[1].text = "Hello".into());
        let board = workspace.create_whiteboard("Board");
        let kyoto = workspace
            .create_on_whiteboard(board, DocumentKind::Page, "Kyoto", CanvasPoint::default())
            .unwrap();
        (workspace, notes, board, kyoto)
    }

    /// Opens the editor on "Notes", then the board.
    fn open_board(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext, [DocumentId; 3]) {
        let (workspace, notes, board, kyoto) = notes_and_board();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 5));
        editor.update(cx, |editor, cx| editor.open_document(board, cx));
        cx.run_until_parked();
        (editor, cx, [notes, board, kyoto])
    }

    /// Opens the board "Cities" with three cards, in this order: Kyoto,
    /// Osaka, Nara, side by side.
    fn open_cities(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext, [DocumentId; 4]) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let board = workspace.create_whiteboard("Cities");
        let mut place = |title: &str, x: f32| {
            workspace
                .create_on_whiteboard(board, DocumentKind::Page, title, CanvasPoint::new(x, 0.))
                .unwrap()
        };
        let cities = [
            place("Kyoto", 0.),
            place("Osaka", 300.),
            place("Nara", 600.),
        ];
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_document(board, cx));
        cx.run_until_parked();
        (editor, cx, [board, cities[0], cities[1], cities[2]])
    }

    fn center_of_card(card_index: usize, cx: &mut VisualTestContext) -> Point<Pixels> {
        cx.run_until_parked();
        let selector: &'static str = match card_index {
            0 => "whiteboard-card-0",
            1 => "whiteboard-card-1",
            _ => "whiteboard-card-2",
        };
        cx.debug_bounds(selector)
            .expect("the card is drawn")
            .center()
    }

    fn shift_click_card(card_index: usize, cx: &mut VisualTestContext) {
        let center = center_of_card(card_index, cx);
        cx.simulate_click(center, Modifiers::shift());
    }

    fn selected_cards(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| {
            editor.whiteboard.as_ref().unwrap().selected_cards.clone()
        })
    }

    fn card_center(cx: &mut VisualTestContext) -> Point<Pixels> {
        cx.run_until_parked();
        cx.debug_bounds("whiteboard-card-0")
            .expect("the card is drawn")
            .center()
    }

    fn card_position(
        editor: &Entity<Editor>,
        board: DocumentId,
        cx: &mut VisualTestContext,
    ) -> CanvasPoint {
        editor.read_with(cx, |editor, _| {
            editor.workspace.whiteboard(board).unwrap().cards[0].position
        })
    }

    fn double_click(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
        });
    }

    #[gpui::test]
    fn the_sidebar_button_creates_a_board_and_opens_its_title(cx: &mut TestAppContext) {
        let (workspace, notes, _, _) = notes_and_board();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 5));
        click("new-whiteboard", cx);
        cx.simulate_input("Ideas");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let board = editor.history.current_document();
            let info = editor.workspace.info(board).unwrap();
            assert_eq!(info.kind, DocumentKind::Whiteboard);
            assert_eq!(info.title, "Ideas");
            assert!(editor.shows_whiteboard());
            assert!(
                editor.whiteboard_title_field().is_none(),
                "Enter closes the field"
            );
            assert_eq!(
                editor.workspace.page(notes).unwrap().blocks[1].text,
                "Hello"
            );
        });
    }

    #[gpui::test]
    fn typing_on_a_board_never_reaches_the_page_under_it(cx: &mut TestAppContext) {
        let (editor, cx, [notes, board, _]) = open_board(cx);
        cx.simulate_input("xyz");
        cx.simulate_keystrokes("backspace enter left");
        editor.read_with(cx, |editor, _| {
            let page = editor.workspace.page(notes).unwrap();
            assert_eq!(page.blocks.len(), 2);
            assert_eq!(page.blocks[1].text, "Hello");
            assert_eq!(editor.history.current_document(), board);
        });
    }

    #[gpui::test]
    fn a_click_on_the_title_renames_the_board(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, _]) = open_board(cx);
        click("whiteboard-title", cx);
        cx.simulate_input("Trip");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(board).unwrap().title, "Trip");
        });
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(board).unwrap().title, "Board");
            assert_eq!(
                editor.history.current_document(),
                board,
                "undo stays on the board"
            );
        });
    }

    #[gpui::test]
    fn a_dragged_card_stays_where_it_is_dropped_and_undo_puts_it_back(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, _]) = open_board(cx);
        let start = card_center(cx);
        let end = start + point(px(100.), px(50.));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            start + point(px(30.), px(10.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        assert_eq!(
            card_position(&editor, board, cx),
            CanvasPoint::new(100., 50.)
        );

        cx.simulate_keystrokes("secondary-z");
        assert_eq!(card_position(&editor, board, cx), CanvasPoint::default());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), board);
        });
    }

    #[gpui::test]
    fn shift_click_selects_cards_and_a_click_on_the_canvas_leaves_them(cx: &mut TestAppContext) {
        let (editor, cx, [_, kyoto, _, nara]) = open_cities(cx);
        shift_click_card(2, cx);
        shift_click_card(0, cx);
        assert_eq!(selected_cards(&editor, cx), [nara, kyoto]);
        shift_click_card(2, cx);
        assert_eq!(
            selected_cards(&editor, cx),
            [kyoto],
            "Shift+click again unselects"
        );

        let canvas = cx.debug_bounds("whiteboard-canvas").unwrap();
        cx.simulate_click(
            canvas.bottom_right() - point(px(40.), px(120.)),
            Modifiers::none(),
        );
        assert!(selected_cards(&editor, cx).is_empty());

        shift_click_card(1, cx);
        cx.simulate_keystrokes("escape");
        assert!(selected_cards(&editor, cx).is_empty(), "Escape leaves them");
    }

    #[gpui::test]
    fn collapse_to_page_puts_the_selected_cards_in_a_new_page(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, osaka, nara]) = open_cities(cx);
        shift_click_card(1, cx);
        shift_click_card(2, cx);
        let on_nara = center_of_card(2, cx);
        cx.simulate_mouse_down(on_nara, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(on_nara, MouseButton::Right, Modifiers::none());
        assert_eq!(
            selected_cards(&editor, cx),
            [osaka, nara],
            "the selection stays"
        );
        click("card-menu-collapse-to-page", cx);

        let new_page = editor.read_with(cx, |editor, _| {
            let new_page = editor.history.current_document();
            assert!(!editor.shows_whiteboard(), "the new page opens");
            assert_eq!(editor.caret, Caret::new(0, 0), "ready for its title");
            assert_eq!(
                editor.workspace.info(new_page).unwrap().children,
                [osaka, nara]
            );
            let board_info = editor.workspace.info(board).unwrap();
            assert_eq!(board_info.children, [kyoto, new_page]);
            new_page
        });

        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                board,
                "back on the board"
            );
            assert!(editor.workspace.info(new_page).is_none());
            assert_eq!(
                editor.workspace.info(board).unwrap().children,
                [kyoto, osaka, nara]
            );
        });
    }

    #[gpui::test]
    fn a_right_click_on_an_unselected_card_selects_only_it(cx: &mut TestAppContext) {
        let (editor, cx, [_, kyoto, osaka, _]) = open_cities(cx);
        shift_click_card(1, cx);
        assert_eq!(selected_cards(&editor, cx), [osaka]);
        let on_kyoto = center_of_card(0, cx);
        cx.simulate_mouse_down(on_kyoto, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(on_kyoto, MouseButton::Right, Modifiers::none());
        assert_eq!(selected_cards(&editor, cx), [kyoto]);
        assert!(cx.debug_bounds("card-menu").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("card-menu").is_none(),
            "Escape closes the menu first"
        );
        assert_eq!(selected_cards(&editor, cx), [kyoto]);
    }

    #[gpui::test]
    fn a_click_without_moving_leaves_the_card_in_place(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, _]) = open_board(cx);
        let center = card_center(cx);
        cx.simulate_click(center, Modifiers::none());
        assert_eq!(card_position(&editor, board, cx), CanvasPoint::default());
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                board,
                "one click opens nothing"
            );
        });
    }

    #[gpui::test]
    fn a_double_click_opens_the_card_and_back_returns_to_the_board(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, kyoto]) = open_board(cx);
        let center = card_center(cx);
        // Moved around first: coming back finds the board framed the same.
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: ScrollDelta::Pixels(point(px(-30.), px(-20.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        let framing = editor.read_with(cx, |editor, _| editor.whiteboard.as_ref().unwrap().camera);
        double_click(card_center(cx), cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), kyoto);
            assert!(!editor.shows_whiteboard());
            assert_eq!(editor.page().title(), "Kyoto");
        });
        cx.simulate_keystrokes("secondary-[");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), board);
            assert_eq!(editor.whiteboard.as_ref().unwrap().camera, framing);
        });
    }

    #[gpui::test]
    fn the_toolbar_adds_a_page_on_the_board_and_opens_it(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, kyoto]) = open_board(cx);
        click("whiteboard-new-page", cx);
        cx.simulate_input("Osaka");
        editor.read_with(cx, |editor, _| {
            let osaka = editor.history.current_document();
            assert_eq!(editor.workspace.info(osaka).unwrap().title, "Osaka");
            assert_eq!(editor.workspace.info(osaka).unwrap().parent, Some(board));
            assert_eq!(
                editor.workspace.info(board).unwrap().children,
                [kyoto, osaka]
            );
        });
        cx.simulate_keystrokes("secondary-[");
        assert!(crate::editor::test_support::is_drawn(
            "whiteboard-card-1",
            cx
        ));
    }

    #[gpui::test]
    fn the_toolbar_adds_a_database_and_a_board(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, _]) = open_board(cx);
        click("whiteboard-new-database", cx);
        cx.simulate_keystrokes("secondary-[");
        click("whiteboard-new-whiteboard", cx);
        editor.read_with(cx, |editor, _| {
            let kinds: Vec<DocumentKind> = editor
                .workspace
                .info(board)
                .unwrap()
                .children
                .iter()
                .map(|child| editor.workspace.info(*child).unwrap().kind)
                .collect();
            assert_eq!(
                kinds,
                [
                    DocumentKind::Page,
                    DocumentKind::Database,
                    DocumentKind::Whiteboard
                ]
            );
            assert!(editor.shows_whiteboard(), "the new board opens");
            assert!(
                editor.whiteboard_title_field().is_some(),
                "ready for its title"
            );
        });
    }

    #[gpui::test]
    fn slash_whiteboard_links_a_new_board_from_the_page(cx: &mut TestAppContext) {
        let (workspace, notes, _, _) = notes_and_board();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 5));
        cx.simulate_keystrokes("enter");
        cx.simulate_input("/whiteboard");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let board = editor.history.current_document();
            assert_eq!(
                editor.workspace.info(board).unwrap().kind,
                DocumentKind::Whiteboard
            );
            assert_eq!(editor.workspace.info(board).unwrap().parent, Some(notes));
            let page = editor.workspace.page(notes).unwrap();
            assert!(
                page.blocks
                    .iter()
                    .any(|block| block.kind == BlockKind::Page { page: board })
            );
        });
    }

    #[gpui::test]
    fn undoing_a_new_board_goes_back_to_the_page(cx: &mut TestAppContext) {
        let (workspace, notes, _, _) = notes_and_board();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 5));
        click("new-whiteboard", cx);
        cx.simulate_keystrokes("escape secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), notes);
            assert!(!editor.shows_whiteboard());
            assert_eq!(editor.workspace.root_documents().len(), 2);
        });
    }

    #[gpui::test]
    fn a_click_on_the_boards_icon_opens_the_icon_picker(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, _]) = open_board(cx);
        click("whiteboard-icon", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.icon_picker.is_some(), "the picker opens");
            assert_eq!(editor.history.current_document(), board);
        });
    }

    #[gpui::test]
    fn the_board_lies_on_the_background_under_the_top_bar(cx: &mut TestAppContext) {
        let (_, cx, _) = open_board(cx);
        cx.run_until_parked();
        let board = cx.debug_bounds("whiteboard-canvas").expect("drawn");
        let title = cx.debug_bounds("whiteboard-title").expect("drawn");
        assert_eq!(board.top(), px(0.), "no sheet around the board");
        assert_eq!(board.left(), px(0.), "under the sidebar too");
        assert!(
            title.top() >= px(theme::TOP_BAR_HEIGHT),
            "the path stays visible"
        );
    }

    #[gpui::test]
    fn undoing_on_a_board_stays_on_the_board(cx: &mut TestAppContext) {
        let (editor, cx, [notes, board, kyoto]) = open_board(cx);
        // From the board, the card's page goes to the Bin (its sidebar
        // menu), then Cmd+Z brings it back.
        editor.update(cx, |editor, cx| editor.move_page_to_trash(kyoto, cx));
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert!(!editor.workspace.is_in_trash(kyoto));
            assert_eq!(
                editor.history.current_document(),
                board,
                "not {:?}, the page shown before the board",
                notes
            );
            assert!(editor.shows_whiteboard());
        });
    }

    #[gpui::test]
    fn cmd_slash_opens_the_cards_menu_and_enter_collapses_them(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, osaka, nara]) = open_cities(cx);
        shift_click_card(1, cx);
        shift_click_card(2, cx);
        cx.simulate_keystrokes("secondary-/");
        cx.run_until_parked();
        let menu = cx.debug_bounds("card-menu").expect("the cards' menu opens");
        let nara_card = cx.debug_bounds("whiteboard-card-2").expect("drawn");
        assert!(
            menu.top() > nara_card.bottom(),
            "under the last selected card"
        );
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let new_page = editor.history.current_document();
            assert_ne!(new_page, board, "the new page opens");
            assert_eq!(
                editor.workspace.info(new_page).unwrap().children,
                [osaka, nara]
            );
            assert_eq!(
                editor.workspace.info(board).unwrap().children,
                [kyoto, new_page]
            );
        });
    }

    #[gpui::test]
    fn escape_closes_the_keyboard_cards_menu_and_keeps_the_selection(cx: &mut TestAppContext) {
        let (editor, cx, [_, _, osaka, _]) = open_cities(cx);
        shift_click_card(1, cx);
        cx.simulate_keystrokes("secondary-/");
        assert!(is_drawn("card-menu", cx));
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("card-menu", cx));
        assert_eq!(selected_cards(&editor, cx), [osaka]);
        cx.simulate_keystrokes("secondary-/ secondary-/");
        assert!(!is_drawn("card-menu", cx), "a second Cmd+/ closes it");
    }

    #[gpui::test]
    fn cmd_slash_without_selected_cards_opens_nothing(cx: &mut TestAppContext) {
        let (editor, cx, [board, ..]) = open_cities(cx);
        cx.simulate_keystrokes("secondary-/ enter");
        assert!(!is_drawn("card-menu", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), board);
            assert!(editor.block_menu.is_none());
        });
    }

    #[gpui::test]
    fn enter_in_a_mouse_opened_cards_menu_waits_for_an_arrow(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, ..]) = open_cities(cx);
        let on_kyoto = center_of_card(0, cx);
        cx.simulate_mouse_down(on_kyoto, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(on_kyoto, MouseButton::Right, Modifiers::none());
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), board, "nothing picked");
        });
        cx.simulate_keystrokes("down enter");
        editor.read_with(cx, |editor, _| {
            let new_page = editor.history.current_document();
            assert_ne!(new_page, board);
            assert_eq!(editor.workspace.info(new_page).unwrap().children, [kyoto]);
        });
    }
}
