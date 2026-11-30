//! Going back and forward without the keyboard (ADR 0034): a two-finger
//! swipe on the trackpad, and a mouse's back and forward buttons.
//!
//! **The swipe** (macOS). Two fingers moving sideways on the trackpad go
//! back (to the right) or forward (to the left), as in a web browser. While
//! the fingers move, a round arrow slides in from the page's edge and
//! darkens; once they have travelled far enough
//! ([`NAVIGATION_DISTANCE`]), the window goes back or forward right away
//! and the trackpad plays a small "click" (see `crate::haptics`): the
//! fingers are still on it, so it can be felt. Moving back before that
//! point cancels.
//!
//! The swipe is read from the scroll events: the system reports when the
//! fingers touch the trackpad (`TouchPhase::Started`) and leave it
//! (`TouchPhase::Ended`). What scrolls on after the fingers have left (the
//! momentum) is ignored, and a mouse wheel (scrolling by lines) never
//! swipes. It follows the system setting "Swipe between pages" (scroll
//! left or right with two fingers): when it is off, there is no swipe.
//!
//! Content that scrolls sideways keeps its scroll: a database's table or
//! board, an inline table, the whiteboard. Each of them says, through
//! [`Editor::scroll_moved_content_sideways`], when it really moved; a
//! gesture that moved content is never a swipe. A table already scrolled to
//! its edge doesn't move, so the swipe then goes back, as in a browser.
//!
//! Linux reports no touch phases yet (Wayland's "fingers left" event isn't
//! passed on by GPUI), so the swipe is macOS only for now.
//!
//! **The mouse buttons** (macOS and Linux). A mouse's back and forward side
//! buttons go back and forward. On macOS, so does the three-finger swipe of
//! the trackpad (when "Swipe between pages" is set to three fingers) and
//! the swipe on a Magic Mouse: the system reports them as these buttons.

use gpui::{
    AnyElement, Context, NavigationDirection, Point, ScrollDelta, ScrollEvent, TouchPhase, Window,
    div, point, prelude::*, px,
};

use super::sidebar::sidebar_icon;
use super::{Editor, GoBack, GoForward};
use crate::haptics::{self, HapticFeedback};
use crate::theme;

/// How far, in pixels, the fingers move before the swipe is known to be
/// sideways (or not, and it is then a plain scroll).
const DIRECTION_DECISION_DISTANCE: f32 = 12.;

/// How much more sideways than up or down the fingers must move for a
/// swipe: a diagonal scroll in a long page stays a scroll.
const SIDEWAYS_DOMINANCE: f32 = 1.5;

/// How far, in pixels, the fingers travel sideways to go back or forward.
pub(super) const NAVIGATION_DISTANCE: f32 = 140.;

/// Where a swipe goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SwipeDirection {
    /// To the previous document: fingers moving right.
    Back,
    /// To the next document: fingers moving left.
    Forward,
}

/// Where the tracker is in one gesture of the fingers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum SwipeState {
    /// No fingers on the trackpad, or the momentum after they left.
    #[default]
    Idle,
    /// Fingers down, not far enough yet to tell sideways from up or down.
    Deciding { travel: Point<f32> },
    /// A sideways swipe, this far (positive: to the right, back).
    Swiping { travel_x: f32 },
    /// Not a swipe (a scroll, or content took it), or a swipe that already
    /// went somewhere: nothing more until the fingers leave.
    Finished,
}

/// Recognises the two-finger swipe in the trackpad's scroll events. Knows
/// nothing of the window: [`Self::follow`] says when to go back or
/// forward, [`Self::arrow`] what to draw.
pub(super) struct SwipeTracker {
    state: SwipeState,
    /// Whether the system lets apps swipe between pages, asked at the start
    /// of each gesture (the user may change it while the app runs).
    system_allows_swipes: fn() -> bool,
}

impl SwipeTracker {
    /// A tracker that asks `system_allows_swipes` at the start of each
    /// gesture.
    pub(super) fn new(system_allows_swipes: fn() -> bool) -> Self {
        Self {
            state: SwipeState::Idle,
            system_allows_swipes,
        }
    }

    /// Follows one scroll event of the trackpad: its `phase`, how far it
    /// moved (`delta`, in pixels, positive to the right and down), and
    /// whether some content scrolled sideways with it. Returns where to go
    /// when the swipe has just travelled far enough, at most once per
    /// gesture.
    pub(super) fn follow(
        &mut self,
        phase: TouchPhase,
        delta: Point<f32>,
        moved_content_sideways: bool,
    ) -> Option<SwipeDirection> {
        let (next_state, direction) = match (phase, self.state) {
            (TouchPhase::Ended | TouchPhase::Cancelled, _) => (SwipeState::Idle, None),
            (TouchPhase::Started, _) => {
                if (self.system_allows_swipes)() && !moved_content_sideways {
                    (SwipeState::Deciding { travel: delta }, None)
                } else {
                    (SwipeState::Finished, None)
                }
            }
            (TouchPhase::Moved, SwipeState::Idle | SwipeState::Finished) => (self.state, None),
            (TouchPhase::Moved, _) if moved_content_sideways => (SwipeState::Finished, None),
            (TouchPhase::Moved, SwipeState::Deciding { travel }) => {
                (Self::decide(travel + delta), None)
            }
            (TouchPhase::Moved, SwipeState::Swiping { travel_x }) => {
                let travel_x = travel_x + delta.x;
                if travel_x.abs() >= NAVIGATION_DISTANCE {
                    (SwipeState::Finished, Some(direction_of(travel_x)))
                } else {
                    (SwipeState::Swiping { travel_x }, None)
                }
            }
        };
        self.state = next_state;
        direction
    }

    /// The state once the fingers have moved `travel` since they touched
    /// the trackpad.
    fn decide(travel: Point<f32>) -> SwipeState {
        if travel.x.abs().max(travel.y.abs()) < DIRECTION_DECISION_DISTANCE {
            SwipeState::Deciding { travel }
        } else if travel.x.abs() >= travel.y.abs() * SIDEWAYS_DOMINANCE {
            SwipeState::Swiping { travel_x: travel.x }
        } else {
            SwipeState::Finished
        }
    }

    /// The arrow to draw while swiping: where it points, and how far the
    /// swipe has gone, from 0 to 1 (1: it goes there).
    pub(super) fn arrow(&self) -> Option<(SwipeDirection, f32)> {
        match self.state {
            SwipeState::Swiping { travel_x } if travel_x != 0. => Some((
                direction_of(travel_x),
                (travel_x.abs() / NAVIGATION_DISTANCE).min(1.),
            )),
            _ => None,
        }
    }
}

/// Where a sideways travel goes: to the right is back.
fn direction_of(travel_x: f32) -> SwipeDirection {
    if travel_x > 0. {
        SwipeDirection::Back
    } else {
        SwipeDirection::Forward
    }
}

/// Whether the system's "Swipe between pages" setting lets two fingers
/// swipe (System Settings, Trackpad, More Gestures).
#[cfg(target_os = "macos")]
pub(super) fn system_allows_swipes() -> bool {
    objc2_app_kit::NSEvent::isSwipeTrackingFromScrollEventsEnabled()
}

/// No swipe on other systems yet (see the module's documentation).
#[cfg(not(target_os = "macos"))]
pub(super) fn system_allows_swipes() -> bool {
    false
}

impl Editor {
    /// Follows a scroll event that reached the window, for the swipe.
    /// Content that scrolled sideways with it said so before (it is deeper
    /// in the window, so it hears the event first).
    pub(super) fn follow_swipe(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moved_content_sideways = std::mem::take(&mut self.scroll_moved_content_sideways);
        // A mouse wheel scrolls by lines: never a swipe.
        let ScrollDelta::Pixels(delta) = event.delta else {
            return;
        };
        let taken = moved_content_sideways || self.screen_covers_the_page();
        let arrow_before = self.swipe.arrow();
        let delta = point(f32::from(delta.x), f32::from(delta.y));
        if let Some(direction) = self.swipe.follow(event.touch_phase, delta, taken)
            && self.navigate(direction, window, cx)
        {
            haptics::perform(HapticFeedback::Navigation, cx);
        }
        if self.swipe.arrow() != arrow_before {
            cx.notify();
        }
    }

    /// A mouse's back or forward button (or a three-finger swipe on macOS).
    pub(super) fn on_navigation_button(
        &mut self,
        direction: NavigationDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let direction = match direction {
            NavigationDirection::Back => SwipeDirection::Back,
            NavigationDirection::Forward => SwipeDirection::Forward,
        };
        self.navigate(direction, window, cx);
    }

    /// Goes back or forward, as the Back and Forward commands do. Returns
    /// whether it went anywhere: not at the start or the end of the
    /// history, nor while a screen covers the page (its shortcuts are off
    /// then too).
    fn navigate(
        &mut self,
        direction: SwipeDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.screen_covers_the_page() || !self.can_navigate(direction) {
            return false;
        }
        match direction {
            SwipeDirection::Back => self.go_back(&GoBack, window, cx),
            SwipeDirection::Forward => self.go_forward(&GoForward, window, cx),
        }
        true
    }

    /// Whether the history has a document in `direction`.
    fn can_navigate(&self, direction: SwipeDirection) -> bool {
        match direction {
            SwipeDirection::Back => self.history.can_go_back(),
            SwipeDirection::Forward => self.history.can_go_forward(),
        }
    }

    /// The round arrow at the page's edge while swiping, when the history
    /// has somewhere to go that way.
    pub(super) fn render_swipe_arrow(&self) -> Option<AnyElement> {
        let (direction, progress) = self.swipe.arrow()?;
        if !self.can_navigate(direction) {
            return None;
        }
        let size = theme::SWIPE_ARROW_SIZE;
        // Hidden just past the edge at first, it slides in with the fingers.
        let offset = px(-size + progress * (size + theme::SWIPE_ARROW_INSET));
        let (selector, icon) = match direction {
            SwipeDirection::Back => ("swipe-arrow-back", "icons/chevron-left.svg"),
            SwipeDirection::Forward => ("swipe-arrow-forward", "icons/chevron-right.svg"),
        };
        let page_left = self.sidebar_motion.layout().page_left;
        let arrow = div()
            .debug_selector(move || selector.to_string())
            .absolute()
            .top_1_2()
            .mt(px(-size / 2.))
            .size(px(size))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::background())
            .border_1()
            .border_color(theme::border())
            .shadow(vec![gpui::BoxShadow {
                color: theme::menu_shadow(),
                offset: point(px(0.), px(2.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .opacity(progress)
            .child(sidebar_icon(
                icon,
                theme::SWIPE_ARROW_ICON_SIZE,
                theme::swipe_arrow_icon(),
            ));
        let arrow = match direction {
            SwipeDirection::Back => arrow.left(px(page_left) + offset),
            SwipeDirection::Forward => arrow.right(px(theme::PAGE_INSET) + offset),
        };
        Some(arrow.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{is_drawn, open_editor_on};
    use crate::haptics::HapticRecorder;

    fn tracker() -> SwipeTracker {
        SwipeTracker::new(|| true)
    }

    fn sideways(travel_x: f32) -> Point<f32> {
        point(travel_x, 0.)
    }

    /// Fingers down, then sideways moves of `steps` pixels each. Returns
    /// where the tracker went.
    fn swipe_steps(tracker: &mut SwipeTracker, steps: &[f32]) -> Vec<SwipeDirection> {
        let mut went = Vec::new();
        went.extend(tracker.follow(TouchPhase::Started, sideways(0.), false));
        for &step in steps {
            went.extend(tracker.follow(TouchPhase::Moved, sideways(step), false));
        }
        went
    }

    #[test]
    fn fingers_moving_right_far_enough_go_back_once() {
        let mut tracker = tracker();
        let went = swipe_steps(&mut tracker, &[40.; 6]);
        assert_eq!(went, [SwipeDirection::Back], "once, however far");
    }

    #[test]
    fn fingers_moving_left_go_forward() {
        let mut tracker = tracker();
        let went = swipe_steps(&mut tracker, &[-50.; 3]);
        assert_eq!(went, [SwipeDirection::Forward]);
    }

    #[test]
    fn a_short_swipe_goes_nowhere_and_lifting_the_fingers_cancels_it() {
        let mut tracker = tracker();
        assert_eq!(swipe_steps(&mut tracker, &[30., 30.]), []);
        assert_eq!(tracker.arrow(), Some((SwipeDirection::Back, 60. / 140.)));
        tracker.follow(TouchPhase::Ended, sideways(0.), false);
        assert_eq!(tracker.arrow(), None);
    }

    #[test]
    fn the_momentum_after_the_fingers_leave_never_swipes() {
        let mut tracker = tracker();
        swipe_steps(&mut tracker, &[30.]);
        tracker.follow(TouchPhase::Ended, sideways(0.), false);
        for _ in 0..10 {
            assert_eq!(
                tracker.follow(TouchPhase::Moved, sideways(40.), false),
                None
            );
        }
        assert_eq!(tracker.arrow(), None);
    }

    #[test]
    fn a_scroll_up_or_down_is_not_a_swipe() {
        let mut tracker = tracker();
        tracker.follow(TouchPhase::Started, point(0., 0.), false);
        tracker.follow(TouchPhase::Moved, point(8., 20.), false);
        for _ in 0..10 {
            assert_eq!(
                tracker.follow(TouchPhase::Moved, sideways(40.), false),
                None
            );
        }
    }

    #[test]
    fn content_that_scrolled_sideways_keeps_the_gesture() {
        let mut tracker = tracker();
        tracker.follow(TouchPhase::Started, sideways(0.), false);
        tracker.follow(TouchPhase::Moved, sideways(20.), true);
        assert_eq!(swipe_steps_after_start(&mut tracker, &[60.; 4]), []);
    }

    /// Like `swipe_steps`, without putting the fingers down again.
    fn swipe_steps_after_start(tracker: &mut SwipeTracker, steps: &[f32]) -> Vec<SwipeDirection> {
        steps
            .iter()
            .filter_map(|&step| tracker.follow(TouchPhase::Moved, sideways(step), false))
            .collect()
    }

    #[test]
    fn no_swipe_when_the_system_setting_is_off() {
        let mut tracker = SwipeTracker::new(|| false);
        assert_eq!(swipe_steps(&mut tracker, &[60.; 4]), []);
    }

    // --- In the window -------------------------------------------------------

    /// A window on "First", after visiting "Second": Back goes to "First".
    fn window_after_two_pages(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<Editor>,
        &mut VisualTestContext,
        [atelier_core::DocumentId; 2],
    ) {
        let mut workspace = Workspace::new();
        let first = workspace.create_page("First");
        let second = workspace.create_page("Second");
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.swipe = SwipeTracker::new(|| true);
            editor.open_document(second, cx);
        });
        cx.run_until_parked();
        (editor, cx, [first, second])
    }

    fn trackpad_scroll(phase: TouchPhase, travel_x: f32, cx: &mut VisualTestContext) {
        cx.simulate_event(ScrollEvent {
            position: point(px(800.), px(400.)),
            delta: ScrollDelta::Pixels(point(px(travel_x), px(0.))),
            touch_phase: phase,
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
    }

    fn current(
        editor: &gpui::Entity<Editor>,
        cx: &mut VisualTestContext,
    ) -> atelier_core::DocumentId {
        editor.read_with(cx, |editor, _| editor.history.current_document())
    }

    #[gpui::test]
    fn a_two_finger_swipe_to_the_right_goes_back_with_a_click(cx: &mut TestAppContext) {
        let haptics = HapticRecorder::install(cx);
        let (editor, cx, [first, second]) = window_after_two_pages(cx);
        trackpad_scroll(TouchPhase::Started, 0., cx);
        trackpad_scroll(TouchPhase::Moved, 50., cx);
        assert!(is_drawn("swipe-arrow-back", cx), "the arrow shows the way");
        assert_eq!(current(&editor, cx), second, "not far enough yet");
        trackpad_scroll(TouchPhase::Moved, 50., cx);
        trackpad_scroll(TouchPhase::Moved, 50., cx);
        assert_eq!(current(&editor, cx), first);
        assert_eq!(haptics.played(), [HapticFeedback::Navigation]);
        assert!(!is_drawn("swipe-arrow-back", cx));
        trackpad_scroll(TouchPhase::Ended, 0., cx);

        trackpad_scroll(TouchPhase::Started, 0., cx);
        for _ in 0..3 {
            trackpad_scroll(TouchPhase::Moved, -50., cx);
        }
        assert_eq!(current(&editor, cx), second, "to the left: forward");
    }

    #[gpui::test]
    fn no_arrow_and_no_click_with_nowhere_to_go(cx: &mut TestAppContext) {
        let haptics = HapticRecorder::install(cx);
        let (editor, cx, [_, second]) = window_after_two_pages(cx);
        trackpad_scroll(TouchPhase::Started, 0., cx);
        trackpad_scroll(TouchPhase::Moved, -50., cx);
        assert!(!is_drawn("swipe-arrow-forward", cx));
        trackpad_scroll(TouchPhase::Moved, -100., cx);
        assert_eq!(current(&editor, cx), second);
        assert_eq!(haptics.played(), []);
    }

    #[gpui::test]
    fn a_wide_table_keeps_its_sideways_scroll_until_its_edge(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let first = workspace.create_page("First");
        let books = workspace.create_database("Books");
        workspace.add_database_row(books, "Dune").unwrap();
        for column in 0..12 {
            workspace
                .add_property(
                    books,
                    format!("Column {column}"),
                    atelier_core::PropertyType::Text,
                )
                .unwrap();
        }
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        editor.update(cx, |editor, cx| {
            editor.swipe = SwipeTracker::new(|| true);
            editor.open_document(books, cx);
        });
        cx.run_until_parked();
        let scroll_x = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor.table_scroll_x(atelier_core::ViewsOwner::Database(books))
            })
        };
        let one_gesture = |travel_x: f32, cx: &mut VisualTestContext| {
            trackpad_scroll(TouchPhase::Started, 0., cx);
            for _ in 0..4 {
                trackpad_scroll(TouchPhase::Moved, travel_x, cx);
            }
            trackpad_scroll(TouchPhase::Ended, 0., cx);
        };

        one_gesture(-50., cx);
        assert_eq!(scroll_x(&editor, cx), px(200.), "the table scrolled");
        one_gesture(50., cx);
        assert_eq!(scroll_x(&editor, cx), px(0.), "scrolled back to its edge");
        assert_eq!(current(&editor, cx), books, "the table kept the gesture");

        one_gesture(50., cx);
        assert_eq!(
            current(&editor, cx),
            first,
            "at its edge, the swipe goes back"
        );
    }

    #[gpui::test]
    fn the_mouse_side_buttons_go_back_and_forward(cx: &mut TestAppContext) {
        let (editor, cx, [first, second]) = window_after_two_pages(cx);
        let middle = point(px(600.), px(400.));
        let back = MouseButton::Navigate(NavigationDirection::Back);
        let forward = MouseButton::Navigate(NavigationDirection::Forward);
        cx.simulate_mouse_down(middle, back, Modifiers::none());
        cx.simulate_mouse_up(middle, back, Modifiers::none());
        assert_eq!(current(&editor, cx), first);
        cx.simulate_mouse_down(middle, forward, Modifiers::none());
        cx.simulate_mouse_up(middle, forward, Modifiers::none());
        assert_eq!(current(&editor, cx), second);
    }
}
