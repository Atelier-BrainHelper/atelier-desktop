//! One scroll gesture moves pages and databases along one axis only.
//!
//! On a trackpad, two fingers rarely move straight: a sideways scroll in a
//! wide table also moves the page up or down a little, and the other way
//! round. So the first move of a gesture picks its axis, by its larger
//! part, and the gesture keeps that axis until it ends, its momentum
//! included:
//!
//! - **up or down**: tables, boards and inline tables don't scroll
//!   sideways;
//! - **sideways**: the page (and the side panel) doesn't scroll up or
//!   down. The list scrolls by itself, inside GPUI, so its place is noted
//!   before the event reaches it and put back after.
//!
//! A gesture starts when fingers touch the trackpad, or after a pause
//! ([`GESTURE_PAUSE`]) where the system reports no touches (Linux). A
//! mouse wheel (scrolling by lines) has one axis already, and is never
//! locked. The whiteboard pans both ways at once: it is left out.

use std::time::{Duration, Instant};

use gpui::{
    DispatchPhase, ListOffset, ScrollDelta, ScrollEvent, TouchPhase, Window, canvas, prelude::*,
};

use super::Editor;

/// After this long without a scroll event, the next one starts a new
/// gesture, when the system doesn't say when fingers touch the trackpad.
const GESTURE_PAUSE: Duration = Duration::from_millis(250);

/// The axis a scroll gesture moves along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScrollAxis {
    /// Up or down.
    Vertical,
    /// Left or right.
    Sideways,
}

/// The axis of the scroll gesture under way.
#[derive(Clone, Debug, Default)]
pub(super) struct ScrollAxisLock {
    /// `None` before a gesture's first move, and for a mouse wheel.
    axis: Option<ScrollAxis>,
    /// When the last scroll event came, to tell gestures apart.
    last_event: Option<Instant>,
    /// Where the lists were before a sideways event reached them, to put
    /// them back: the pane in place's, then the parked pane's.
    lists_before: Vec<ListOffset>,
}

impl ScrollAxisLock {
    /// Follows `event`, at `now`: a new gesture forgets the last axis; the
    /// first move of a gesture picks one.
    pub(super) fn follow(&mut self, event: &ScrollEvent, now: Instant) {
        let paused = self
            .last_event
            .is_none_or(|last_event| now.duration_since(last_event) >= GESTURE_PAUSE);
        self.last_event = Some(now);
        let ScrollDelta::Pixels(delta) = event.delta else {
            // A mouse wheel: no lock.
            self.axis = None;
            return;
        };
        if event.touch_phase == TouchPhase::Started || paused {
            self.axis = None;
        }
        let (sideways, vertical) = (f32::from(delta.x).abs(), f32::from(delta.y).abs());
        if self.axis.is_none() && (sideways > 0. || vertical > 0.) {
            self.axis = Some(if sideways > vertical {
                ScrollAxis::Sideways
            } else {
                ScrollAxis::Vertical
            });
        }
    }

    /// Whether the gesture under way keeps the page from scrolling up or
    /// down.
    pub(super) fn holds_vertical(&self) -> bool {
        self.axis == Some(ScrollAxis::Sideways)
    }

    /// Whether the gesture under way keeps tables and boards from scrolling
    /// sideways.
    pub(super) fn holds_sideways(&self) -> bool {
        self.axis == Some(ScrollAxis::Vertical)
    }
}

impl Editor {
    /// An empty element that sees every scroll event before the rest of
    /// the window (the capture phase), to follow the gesture's axis and
    /// note where the lists are.
    pub(super) fn render_scroll_axis_watcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |_, _, window: &mut Window, _| {
                let editor = editor.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    editor
                        .update(cx, |editor, _| editor.before_scroll(event))
                        .ok();
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// Before a scroll event reaches the window: follows its axis, and
    /// notes where the lists are when it must not move them.
    fn before_scroll(&mut self, event: &ScrollEvent) {
        if self.shows_whiteboard() {
            self.scroll_axis = ScrollAxisLock::default();
            return;
        }
        self.scroll_axis.follow(event, Instant::now());
        self.scroll_axis.lists_before = if self.scroll_axis.holds_vertical() {
            self.panes_lists()
                .map(|list| list.logical_scroll_top())
                .collect()
        } else {
            Vec::new()
        };
    }

    /// Once a scroll event went through the window: a sideways gesture
    /// puts the lists back where they were.
    pub(super) fn after_scroll(&mut self) {
        let lists_before = std::mem::take(&mut self.scroll_axis.lists_before);
        if lists_before.is_empty() {
            return;
        }
        let lists: Vec<_> = self.panes_lists().cloned().collect();
        for (list, before) in lists.iter().zip(lists_before) {
            if list.logical_scroll_top() != before {
                list.scroll_to(before);
            }
        }
    }

    /// The lists of the pane in place and of the parked pane.
    fn panes_lists(&self) -> impl Iterator<Item = &gpui::ListState> {
        std::iter::once(&self.pane.block_list)
            .chain(self.parked_pane.as_ref().map(|parked| &parked.block_list))
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyType, ViewsOwner, Workspace};
    use gpui::{TestAppContext, VisualTestContext, point, px};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    fn trackpad(phase: TouchPhase, sideways: f32, vertical: f32) -> ScrollEvent {
        ScrollEvent {
            position: point(px(0.), px(0.)),
            delta: ScrollDelta::Pixels(point(px(sideways), px(vertical))),
            touch_phase: phase,
            ..ScrollEvent::default()
        }
    }

    #[test]
    fn the_first_move_picks_the_axis_until_the_next_gesture() {
        let mut lock = ScrollAxisLock::default();
        let start = Instant::now();
        lock.follow(&trackpad(TouchPhase::Started, 0., 0.), start);
        assert!(!lock.holds_vertical() && !lock.holds_sideways());
        lock.follow(&trackpad(TouchPhase::Moved, -8., 3.), start);
        assert!(lock.holds_vertical(), "a sideways gesture");
        // Then mostly down, in the same gesture: still sideways.
        lock.follow(&trackpad(TouchPhase::Moved, -1., 12.), start);
        assert!(lock.holds_vertical());

        lock.follow(&trackpad(TouchPhase::Started, 0., 0.), start);
        lock.follow(&trackpad(TouchPhase::Moved, 2., -9.), start);
        assert!(lock.holds_sideways(), "a new gesture, up or down");
    }

    /// A database wider than the window, with rows enough to scroll down.
    fn wide_and_long_database(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<Editor>,
        atelier_core::DocumentId,
        &mut VisualTestContext,
    ) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        for column in 0..12 {
            workspace
                .add_property(books, format!("Column {column}"), PropertyType::Text)
                .unwrap();
        }
        for row in 0..60 {
            workspace
                .add_database_row(books, format!("Book {row}"))
                .unwrap();
        }
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        cx.run_until_parked();
        (editor, books, cx)
    }

    /// One trackpad gesture over the table: fingers down, three moves.
    fn gesture(sideways: f32, vertical: f32, cx: &mut VisualTestContext) {
        let at = |event: ScrollEvent| ScrollEvent {
            position: point(px(800.), px(500.)),
            ..event
        };
        cx.simulate_event(at(trackpad(TouchPhase::Started, 0., 0.)));
        for _ in 0..3 {
            cx.simulate_event(at(trackpad(TouchPhase::Moved, sideways, vertical)));
        }
        cx.simulate_event(at(trackpad(TouchPhase::Ended, 0., 0.)));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_sideways_gesture_moves_the_table_but_not_the_page(cx: &mut TestAppContext) {
        let (editor, books, cx) = wide_and_long_database(cx);
        let place = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                (
                    editor.pane.block_list.logical_scroll_top(),
                    editor.table_scroll_x(ViewsOwner::Database(books)),
                )
            })
        };
        let (list_before, table_before) = place(cx);

        // Mostly sideways, a little down.
        gesture(-30., -10., cx);
        let (list_after, table_after) = place(cx);
        assert!(table_after > table_before, "the table scrolled");
        assert_eq!(list_after, list_before, "the page stayed");

        // Mostly down, a little sideways.
        gesture(10., -40., cx);
        let (list_last, table_last) = place(cx);
        assert_eq!(table_last, table_after, "the table stayed");
        assert_ne!(list_last, list_after, "the page scrolled");
    }

    #[test]
    fn a_pause_starts_a_new_gesture_without_touch_phases() {
        let mut lock = ScrollAxisLock::default();
        let start = Instant::now();
        lock.follow(&trackpad(TouchPhase::Moved, 10., 1.), start);
        assert!(lock.holds_vertical());
        lock.follow(&trackpad(TouchPhase::Moved, 0., 10.), start + GESTURE_PAUSE);
        assert!(lock.holds_sideways());
    }

    #[test]
    fn a_mouse_wheel_is_never_locked() {
        let mut lock = ScrollAxisLock::default();
        let wheel = ScrollEvent {
            delta: ScrollDelta::Lines(point(0., 3.)),
            ..trackpad(TouchPhase::Moved, 0., 0.)
        };
        lock.follow(&wheel, Instant::now());
        assert!(!lock.holds_vertical() && !lock.holds_sideways());
    }
}
