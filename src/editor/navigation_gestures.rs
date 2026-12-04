//! Going back and forward without the keyboard (ADR 0034): a two-finger
//! swipe on the trackpad, and a mouse's back and forward buttons.
//!
//! **The swipe** (macOS). Two fingers moving sideways on the trackpad go
//! back (to the right) or forward (to the left), as in a web browser. While
//! the fingers move, a round arrow slides in from the page's edge, fast at
//! first, then slower and slower, as if pulled against a spring
//! ([`arrow_pull`]). Past [`COMMIT_DISTANCE`] it turns blue ("armed") and
//! the trackpad plays a small "click" (see `crate::haptics`), felt because
//! the fingers are still on it: lifting them now goes back or forward.
//! Moving back under the distance before lifting cancels, and the arrow
//! turns grey again. Once the fingers leave, the arrow slides back out
//! ([`ARROW_EXIT`]).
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
//! The sidebar and the top bar's breadcrumb never swipe at all
//! ([`Editor::keep_gesture_from_the_swipe`]): the fingers there scroll
//! them, or do nothing.
//! Once a gesture is a swipe, it keeps the scroll events until fingers
//! touch the trackpad again ([`SwipeTracker::holds_gesture`]): the end of
//! the fingers' move and the momentum never scroll the document it opened
//! (a wide table would otherwise slide on by itself).
//!
//! Linux reports no touch phases yet (Wayland's "fingers left" event isn't
//! passed on by GPUI), so the swipe is macOS only for now.
//!
//! **The mouse buttons** (macOS and Linux). A mouse's back and forward side
//! buttons go back and forward. On macOS, so does the three-finger swipe of
//! the trackpad (when "Swipe between pages" is set to three fingers) and
//! the swipe on a Magic Mouse: the system reports them as these buttons.

use std::time::{Duration, Instant};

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
const DIRECTION_DECISION_DISTANCE: f32 = 16.;

/// How much more sideways than up or down the fingers must move for a
/// swipe: a diagonal scroll in a long page stays a scroll.
const SIDEWAYS_DOMINANCE: f32 = 2.;

/// How far, in pixels, the fingers travel sideways before the arrow starts
/// to show: a small sideways nudge shows nothing.
const ARROW_DEAD_ZONE: f32 = 24.;

/// How far, in pixels, the fingers travel sideways for the swipe to be
/// armed: lifting them past it goes back or forward.
pub(super) const COMMIT_DISTANCE: f32 = 180.;

/// How hard the arrow resists the fingers, in pixels: the smaller, the
/// sooner it slows down. Past the dead zone, the arrow moves by
/// `PULL_RESISTANCE × (1 − e^(−travel / PULL_RESISTANCE))`.
const PULL_RESISTANCE: f32 = 200.;

/// How long the arrow takes to slide back out once the fingers leave.
pub(super) const ARROW_EXIT: Duration = Duration::from_millis(180);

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
    /// A swipe whose fingers left: the momentum that follows belongs to it
    /// too, until fingers touch the trackpad again, so it never scrolls the
    /// document the swipe opened.
    Coasting,
    /// Not a swipe (a scroll, or content took it): nothing more until the
    /// fingers leave.
    Finished,
}

/// The swipe's arrow, as it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SwipeArrow {
    /// Where it points.
    pub(super) direction: SwipeDirection,
    /// How far it is pulled in: 0 hidden, 1 at the armed point, a little
    /// more (up to about 1.85) when the fingers go further.
    pub(super) pull: f32,
    /// Whether lifting the fingers now goes there.
    pub(super) armed: bool,
}

/// What a scroll event did to the swipe, for the window to act on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SwipeStep {
    /// Nothing to do but maybe draw the arrow again.
    Nothing,
    /// The fingers just went past the armed point, toward this
    /// direction: time for the click.
    Armed(SwipeDirection),
    /// The fingers left during a swipe, with its arrow as it was: go there
    /// when it was armed, and slide the arrow out.
    Released(SwipeArrow),
}

/// Recognises the two-finger swipe in the trackpad's scroll events. Knows
/// nothing of the window: [`Self::follow`] says what happened,
/// [`Self::arrow`] what to draw.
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
    /// whether some content scrolled sideways with it.
    pub(super) fn follow(
        &mut self,
        phase: TouchPhase,
        delta: Point<f32>,
        moved_content_sideways: bool,
    ) -> SwipeStep {
        let (next_state, step) = match (phase, self.state) {
            (TouchPhase::Ended | TouchPhase::Cancelled, SwipeState::Swiping { travel_x }) => {
                let arrow = arrow_at(travel_x);
                // A cancelled touch never goes anywhere.
                let arrow = SwipeArrow {
                    armed: arrow.armed && phase == TouchPhase::Ended,
                    ..arrow
                };
                (SwipeState::Coasting, SwipeStep::Released(arrow))
            }
            (TouchPhase::Ended | TouchPhase::Cancelled, SwipeState::Coasting) => {
                (SwipeState::Coasting, SwipeStep::Nothing)
            }
            (TouchPhase::Ended | TouchPhase::Cancelled, _) => {
                (SwipeState::Idle, SwipeStep::Nothing)
            }
            (TouchPhase::Started, _) => {
                if (self.system_allows_swipes)() && !moved_content_sideways {
                    (SwipeState::Deciding { travel: delta }, SwipeStep::Nothing)
                } else {
                    (SwipeState::Finished, SwipeStep::Nothing)
                }
            }
            (TouchPhase::Moved, SwipeState::Idle | SwipeState::Finished | SwipeState::Coasting) => {
                (self.state, SwipeStep::Nothing)
            }
            (TouchPhase::Moved, SwipeState::Deciding { .. }) if moved_content_sideways => {
                (SwipeState::Finished, SwipeStep::Nothing)
            }
            (TouchPhase::Moved, SwipeState::Deciding { travel }) => {
                (Self::decide(travel + delta), SwipeStep::Nothing)
            }
            (TouchPhase::Moved, SwipeState::Swiping { travel_x }) => {
                let was_armed = travel_x.abs() >= COMMIT_DISTANCE;
                let travel_x = travel_x + delta.x;
                let is_armed = travel_x.abs() >= COMMIT_DISTANCE;
                let step = if is_armed && !was_armed {
                    SwipeStep::Armed(direction_of(travel_x))
                } else {
                    SwipeStep::Nothing
                };
                (SwipeState::Swiping { travel_x }, step)
            }
        };
        self.state = next_state;
        step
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

    /// Whether the scroll events belong to a swipe now: while swiping, and
    /// during the momentum after the fingers leave. Content that scrolls
    /// sideways leaves them alone then, so a database just opened by a
    /// swipe doesn't scroll with the end of it.
    pub(super) fn holds_gesture(&self) -> bool {
        matches!(
            self.state,
            SwipeState::Swiping { .. } | SwipeState::Coasting
        )
    }

    /// The arrow to draw while swiping, once past the dead zone.
    pub(super) fn arrow(&self) -> Option<SwipeArrow> {
        match self.state {
            SwipeState::Swiping { travel_x } => {
                Some(arrow_at(travel_x)).filter(|arrow| arrow.pull > 0.)
            }
            _ => None,
        }
    }
}

/// The arrow for fingers that travelled `travel_x` sideways.
fn arrow_at(travel_x: f32) -> SwipeArrow {
    SwipeArrow {
        direction: direction_of(travel_x),
        pull: arrow_pull(travel_x.abs()),
        armed: travel_x.abs() >= COMMIT_DISTANCE,
    }
}

/// How far the arrow is pulled in for fingers that travelled `travel`
/// pixels sideways: 0 within the dead zone, 1 at [`COMMIT_DISTANCE`], and
/// slower and slower in between and beyond (it never goes past about 1.85).
pub(super) fn arrow_pull(travel: f32) -> f32 {
    let resisted =
        |distance: f32| PULL_RESISTANCE * (1. - (-distance.max(0.) / PULL_RESISTANCE).exp());
    resisted(travel - ARROW_DEAD_ZONE) / resisted(COMMIT_DISTANCE - ARROW_DEAD_ZONE)
}

/// How much of the arrow is still in, `elapsed` after the fingers left:
/// from 1 down to 0, quickly at first (ease-out). `None` once it is out.
pub(super) fn arrow_exit_share(elapsed: Duration) -> Option<f32> {
    let time_share = elapsed.as_secs_f32() / ARROW_EXIT.as_secs_f32();
    (time_share < 1.).then(|| (1. - time_share).powi(3))
}

/// The arrow sliding back out after a swipe.
pub(super) struct SwipeArrowExit {
    /// The arrow as it was when the fingers left.
    arrow: SwipeArrow,
    /// When they left.
    released_at: Instant,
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
        match self.swipe.follow(event.touch_phase, delta, taken) {
            SwipeStep::Nothing => {}
            SwipeStep::Armed(direction) => {
                if self.can_navigate(direction) {
                    haptics::perform(HapticFeedback::Navigation, cx);
                }
            }
            SwipeStep::Released(arrow) => {
                if arrow.pull > 0. && self.can_navigate(arrow.direction) {
                    self.swipe_arrow_exit = Some(SwipeArrowExit {
                        arrow,
                        released_at: Instant::now(),
                    });
                }
                if arrow.armed {
                    self.navigate(arrow.direction, window, cx);
                }
                cx.notify();
            }
        }
        if self.swipe.arrow() != arrow_before {
            cx.notify();
        }
    }

    /// Marks the scroll event being handled as not a swipe, whatever it
    /// does: for the parts of the window where the fingers never go back
    /// or forward (the sidebar, the breadcrumb).
    pub(super) fn keep_gesture_from_the_swipe(&mut self) {
        self.scroll_moved_content_sideways = true;
    }

    /// Whether content that scrolls sideways (a table, a board, the
    /// whiteboard) should leave `event` to the swipe (see
    /// [`SwipeTracker::holds_gesture`]). A mouse wheel's events never
    /// belong to it.
    pub(super) fn swipe_holds(&self, event: &ScrollEvent) -> bool {
        matches!(event.delta, ScrollDelta::Pixels(_)) && self.swipe.holds_gesture()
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
    /// has somewhere to go that way, then while it slides back out.
    pub(super) fn render_swipe_arrow(&self, window: &mut Window) -> Option<AnyElement> {
        let (arrow, shown_share) = match (self.swipe.arrow(), &self.swipe_arrow_exit) {
            (Some(arrow), _) => {
                if !self.can_navigate(arrow.direction) {
                    return None;
                }
                (arrow, 1.)
            }
            (None, Some(exit)) => {
                let shown_share = arrow_exit_share(exit.released_at.elapsed())?;
                window.request_animation_frame();
                (exit.arrow, shown_share)
            }
            (None, None) => return None,
        };
        let pull = arrow.pull * shown_share;
        let size = if arrow.armed {
            theme::SWIPE_ARROW_ARMED_SIZE
        } else {
            theme::SWIPE_ARROW_SIZE
        };
        // Hidden just past the edge at first, it slides in up to the armed
        // point, then only creeps a little further.
        let slide = pull.min(1.) * (size + theme::SWIPE_ARROW_INSET)
            + (pull - 1.).max(0.) * theme::SWIPE_ARROW_OVERSHOOT;
        let offset = px(-size + slide);
        let (selector, icon) = direction_parts(arrow.direction);
        let (background, icon_colour) = if arrow.armed {
            (
                theme::swipe_arrow_armed_background(),
                theme::swipe_arrow_armed_icon(),
            )
        } else {
            (theme::background(), theme::swipe_arrow_icon())
        };
        let page_left = self.sidebar_motion.layout().page_left;
        let arrow_element = div()
            .debug_selector(move || selector.to_string())
            .absolute()
            .top_1_2()
            .mt(px(-size / 2.))
            .size(px(size))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(background)
            .when(!arrow.armed, |circle| {
                circle.border_1().border_color(theme::border())
            })
            .shadow(vec![gpui::BoxShadow {
                color: theme::menu_shadow(),
                offset: point(px(0.), px(2.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .opacity(pull.min(1.))
            .child(sidebar_icon(
                icon,
                theme::SWIPE_ARROW_ICON_SIZE,
                icon_colour,
            ));
        let arrow_element = match arrow.direction {
            SwipeDirection::Back => arrow_element.left(px(page_left) + offset),
            SwipeDirection::Forward => arrow_element.right(px(theme::PAGE_INSET) + offset),
        };
        Some(arrow_element.into_any_element())
    }
}

/// The arrow's test selector and icon for `direction`.
fn direction_parts(direction: SwipeDirection) -> (&'static str, &'static str) {
    match direction {
        SwipeDirection::Back => ("swipe-arrow-back", "icons/chevron-left.svg"),
        SwipeDirection::Forward => ("swipe-arrow-forward", "icons/chevron-right.svg"),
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

    /// Fingers down, then sideways moves of `steps` pixels each, then the
    /// fingers leave. Returns every step that wasn't `Nothing`.
    fn swipe(tracker: &mut SwipeTracker, steps: &[f32]) -> Vec<SwipeStep> {
        let mut seen = vec![tracker.follow(TouchPhase::Started, sideways(0.), false)];
        for &step in steps {
            seen.push(tracker.follow(TouchPhase::Moved, sideways(step), false));
        }
        seen.push(tracker.follow(TouchPhase::Ended, sideways(0.), false));
        seen.retain(|step| *step != SwipeStep::Nothing);
        seen
    }

    /// The release step at the end of `steps`, if any.
    fn released(steps: &[SwipeStep]) -> Option<SwipeArrow> {
        steps.iter().find_map(|step| match step {
            SwipeStep::Released(arrow) => Some(*arrow),
            _ => None,
        })
    }

    #[test]
    fn fingers_moving_right_past_the_armed_point_go_back_when_they_leave() {
        let mut tracker = tracker();
        let steps = swipe(&mut tracker, &[40.; 6]);
        assert_eq!(
            steps[0],
            SwipeStep::Armed(SwipeDirection::Back),
            "one click"
        );
        let arrow = released(&steps).unwrap();
        assert_eq!((arrow.direction, arrow.armed), (SwipeDirection::Back, true));
        assert_eq!(steps.len(), 2);
    }

    #[test]
    fn fingers_moving_left_go_forward() {
        let mut tracker = tracker();
        let arrow = released(&swipe(&mut tracker, &[-50.; 4])).unwrap();
        assert_eq!(
            (arrow.direction, arrow.armed),
            (SwipeDirection::Forward, true)
        );
    }

    #[test]
    fn nothing_happens_while_the_fingers_are_down() {
        let mut tracker = tracker();
        tracker.follow(TouchPhase::Started, sideways(0.), false);
        for _ in 0..8 {
            let step = tracker.follow(TouchPhase::Moved, sideways(50.), false);
            assert!(!matches!(step, SwipeStep::Released(_)));
        }
        assert!(
            tracker.arrow().unwrap().armed,
            "armed, waiting for the release"
        );
    }

    #[test]
    fn a_short_swipe_is_released_unarmed() {
        let mut tracker = tracker();
        let steps = swipe(&mut tracker, &[50., 50.]);
        let arrow = released(&steps).unwrap();
        assert!(!arrow.armed);
        assert!(!steps.iter().any(|step| matches!(step, SwipeStep::Armed(_))));
    }

    #[test]
    fn coming_back_under_the_armed_point_cancels_and_arming_again_clicks_again() {
        let mut tracker = tracker();
        tracker.follow(TouchPhase::Started, sideways(0.), false);
        let mut armed = 0;
        for step in [100., 100., -60., 60.] {
            if let SwipeStep::Armed(_) = tracker.follow(TouchPhase::Moved, sideways(step), false) {
                armed += 1;
            }
            if step < 0. {
                assert!(!tracker.arrow().unwrap().armed, "back under: not armed");
            }
        }
        assert_eq!(armed, 2);
    }

    #[test]
    fn the_arrow_slows_down_as_the_fingers_go_further() {
        assert_eq!(
            arrow_pull(ARROW_DEAD_ZONE),
            0.,
            "nothing within the dead zone"
        );
        assert!((arrow_pull(COMMIT_DISTANCE) - 1.).abs() < 1e-5);
        let first_step = arrow_pull(80.) - arrow_pull(40.);
        let later_step = arrow_pull(160.) - arrow_pull(120.);
        assert!(later_step < first_step, "{later_step} < {first_step}");
        assert!(arrow_pull(10_000.) < 1.9, "it never goes far past");
    }

    #[test]
    fn the_arrow_slides_out_quickly_then_slowly() {
        assert_eq!(arrow_exit_share(Duration::ZERO), Some(1.));
        let halfway = arrow_exit_share(ARROW_EXIT / 2).unwrap();
        assert!(halfway < 0.5, "mostly out halfway: {halfway}");
        assert_eq!(arrow_exit_share(ARROW_EXIT), None);
    }

    #[test]
    fn the_momentum_after_the_fingers_leave_never_swipes() {
        let mut tracker = tracker();
        swipe(&mut tracker, &[30.]);
        for _ in 0..10 {
            let step = tracker.follow(TouchPhase::Moved, sideways(40.), false);
            assert_eq!(step, SwipeStep::Nothing);
        }
        assert_eq!(tracker.arrow(), None);
        assert!(tracker.holds_gesture(), "the momentum belongs to the swipe");
    }

    #[test]
    fn a_scroll_up_or_down_is_not_a_swipe() {
        let mut tracker = tracker();
        tracker.follow(TouchPhase::Started, point(0., 0.), false);
        tracker.follow(TouchPhase::Moved, point(12., 20.), false);
        for _ in 0..10 {
            tracker.follow(TouchPhase::Moved, sideways(40.), false);
        }
        assert_eq!(tracker.arrow(), None);
        assert!(!tracker.holds_gesture());
    }

    #[test]
    fn a_diagonal_scroll_is_not_a_swipe() {
        let mut tracker = tracker();
        tracker.follow(TouchPhase::Started, point(0., 0.), false);
        tracker.follow(TouchPhase::Moved, point(15., 10.), false);
        assert_eq!(tracker.arrow(), None);
        assert!(!tracker.holds_gesture());
    }

    #[test]
    fn content_that_scrolled_sideways_keeps_the_gesture() {
        let mut tracker = tracker();
        tracker.follow(TouchPhase::Started, sideways(0.), false);
        tracker.follow(TouchPhase::Moved, sideways(20.), true);
        for _ in 0..6 {
            tracker.follow(TouchPhase::Moved, sideways(60.), false);
        }
        assert_eq!(tracker.arrow(), None);
    }

    #[test]
    fn no_swipe_when_the_system_setting_is_off() {
        let mut tracker = SwipeTracker::new(|| false);
        assert_eq!(swipe(&mut tracker, &[60.; 4]), []);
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
        trackpad_scroll_at(point(px(800.), px(400.)), phase, travel_x, cx);
    }

    /// A trackpad scroll event with the pointer at `position`.
    fn trackpad_scroll_at(
        position: gpui::Point<gpui::Pixels>,
        phase: TouchPhase,
        travel_x: f32,
        cx: &mut VisualTestContext,
    ) {
        cx.simulate_event(ScrollEvent {
            position,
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
    fn a_two_finger_swipe_to_the_right_goes_back_when_the_fingers_leave(cx: &mut TestAppContext) {
        let haptics = HapticRecorder::install(cx);
        let (editor, cx, [first, second]) = window_after_two_pages(cx);
        trackpad_scroll(TouchPhase::Started, 0., cx);
        trackpad_scroll(TouchPhase::Moved, 50., cx);
        assert!(is_drawn("swipe-arrow-back", cx), "the arrow shows the way");
        for _ in 0..3 {
            trackpad_scroll(TouchPhase::Moved, 50., cx);
        }
        assert_eq!(haptics.played(), [HapticFeedback::Navigation], "armed");
        assert_eq!(current(&editor, cx), second, "not before the fingers leave");
        trackpad_scroll(TouchPhase::Ended, 0., cx);
        assert_eq!(current(&editor, cx), first);
        assert_eq!(haptics.played().len(), 1, "no second click");

        trackpad_scroll(TouchPhase::Started, 0., cx);
        for _ in 0..4 {
            trackpad_scroll(TouchPhase::Moved, -50., cx);
        }
        trackpad_scroll(TouchPhase::Ended, 0., cx);
        assert_eq!(current(&editor, cx), second, "to the left: forward");
    }

    /// A full swipe to the right (back) with the pointer over `selector`.
    fn swipe_back_over(selector: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let position = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        trackpad_scroll_at(position, TouchPhase::Started, 0., cx);
        for _ in 0..4 {
            trackpad_scroll_at(position, TouchPhase::Moved, 50., cx);
        }
        trackpad_scroll_at(position, TouchPhase::Ended, 0., cx);
    }

    #[gpui::test]
    fn a_swipe_over_the_breadcrumb_never_goes_back(cx: &mut TestAppContext) {
        let (editor, cx, [_, second]) = window_after_two_pages(cx);
        swipe_back_over("breadcrumb", cx);
        assert_eq!(
            current(&editor, cx),
            second,
            "the breadcrumb scrolls instead"
        );
    }

    #[gpui::test]
    fn a_swipe_over_the_sidebar_never_goes_back(cx: &mut TestAppContext) {
        let (editor, cx, [_, second]) = window_after_two_pages(cx);
        swipe_back_over("sidebar-search", cx);
        assert_eq!(current(&editor, cx), second);
    }

    #[gpui::test]
    fn coming_back_before_lifting_the_fingers_stays_on_the_page(cx: &mut TestAppContext) {
        let (editor, cx, [_, second]) = window_after_two_pages(cx);
        trackpad_scroll(TouchPhase::Started, 0., cx);
        for step in [100., 100., -100.] {
            trackpad_scroll(TouchPhase::Moved, step, cx);
        }
        trackpad_scroll(TouchPhase::Ended, 0., cx);
        assert_eq!(current(&editor, cx), second);
    }

    #[gpui::test]
    fn no_arrow_and_no_click_with_nowhere_to_go(cx: &mut TestAppContext) {
        let haptics = HapticRecorder::install(cx);
        let (editor, cx, [_, second]) = window_after_two_pages(cx);
        trackpad_scroll(TouchPhase::Started, 0., cx);
        trackpad_scroll(TouchPhase::Moved, -50., cx);
        assert!(!is_drawn("swipe-arrow-forward", cx));
        trackpad_scroll(TouchPhase::Moved, -200., cx);
        trackpad_scroll(TouchPhase::Ended, 0., cx);
        assert_eq!(current(&editor, cx), second);
        assert_eq!(haptics.played(), []);
        assert!(
            !is_drawn("swipe-arrow-forward", cx),
            "nothing slides out either"
        );
    }

    /// A database "Books" with one row and twelve columns: wider than the
    /// window, so its table scrolls sideways.
    fn wide_database(workspace: &mut Workspace) -> atelier_core::DocumentId {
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
        books
    }

    fn table_scroll_x(
        editor: &gpui::Entity<Editor>,
        database: atelier_core::DocumentId,
        cx: &mut VisualTestContext,
    ) -> gpui::Pixels {
        editor.read_with(cx, |editor, _| {
            editor.table_scroll_x(atelier_core::ViewsOwner::Database(database))
        })
    }

    #[gpui::test]
    fn a_wide_table_keeps_its_sideways_scroll_until_its_edge(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let first = workspace.create_page("First");
        let books = wide_database(&mut workspace);
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        editor.update(cx, |editor, cx| {
            editor.swipe = SwipeTracker::new(|| true);
            editor.open_document(books, cx);
        });
        cx.run_until_parked();
        let scroll_x = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            table_scroll_x(editor, books, cx)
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
    fn arriving_on_a_database_by_a_swipe_leaves_its_table_still(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let first = workspace.create_page("First");
        let books = wide_database(&mut workspace);
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(800.)));
        editor.update(cx, |editor, cx| {
            editor.swipe = SwipeTracker::new(|| true);
            editor.open_document(books, cx);
        });
        cx.run_until_parked();
        editor.update_in(cx, |editor, window, cx| editor.go_back(&GoBack, window, cx));
        assert_eq!(current(&editor, cx), first);

        // Fingers to the left: forward, to the database once they leave,
        // with some momentum after.
        trackpad_scroll(TouchPhase::Started, 0., cx);
        for _ in 0..6 {
            trackpad_scroll(TouchPhase::Moved, -50., cx);
        }
        trackpad_scroll(TouchPhase::Ended, 0., cx);
        assert_eq!(current(&editor, cx), books);
        for _ in 0..8 {
            trackpad_scroll(TouchPhase::Moved, -40., cx);
        }
        assert_eq!(
            table_scroll_x(&editor, books, cx),
            px(0.),
            "the table didn't move"
        );

        // The next gesture scrolls the table as usual.
        trackpad_scroll(TouchPhase::Started, 0., cx);
        trackpad_scroll(TouchPhase::Moved, -50., cx);
        assert_eq!(table_scroll_x(&editor, books, cx), px(50.));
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
