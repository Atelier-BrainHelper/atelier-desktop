//! How a page unfolds in the sidebar's tree (ADR 0015), in two beats: the
//! rows below are pushed down first, then the sub-pages fade into the room
//! that opened. Folding plays the same path backward. The "Documents" section
//! opens and closes its pages the same way.
//!
//! One progress value per moving page carries both beats, so a click in the
//! middle of a transition simply reverses it from where it is.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use atelier_core::DocumentId;

const OPEN_DURATION: Duration = Duration::from_millis(300);
const CLOSE_DURATION: Duration = Duration::from_millis(200);
/// The part of the transition spent pushing the rows below.
const PUSH_SHARE: f32 = 0.55;
/// The longest step of the animation, after a frame that came late.
const LONGEST_STEP_SECONDS: f32 = 0.05;

/// How far a page's sub-pages are shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FoldAmount {
    /// The share of their height that has opened, from 0 to 1.
    pub(super) push: f32,
    /// How visible they are, from 0 to 1.
    pub(super) reveal: f32,
}

impl FoldAmount {
    /// Fully shown: a page that isn't moving.
    pub(super) const OPEN: Self = Self {
        push: 1.,
        reveal: 1.,
    };

    fn at(progress: f32) -> Self {
        Self {
            push: ease_out(progress / PUSH_SHARE),
            reveal: ease_out((progress - PUSH_SHARE) / (1. - PUSH_SHARE)),
        }
    }
}

/// Starts fast and settles gently.
fn ease_out(amount: f32) -> f32 {
    1. - (1. - amount.clamp(0., 1.)).powi(3)
}

/// What folds or unfolds: the pages under one page, or a whole section
/// ("Documents" or "Favourites").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum FoldTarget {
    /// The "Documents" section's pages, under its heading.
    DocumentsSection,
    /// The "Favourites" section's favourites, under its heading.
    FavouritesSection,
    /// The sub-pages (and view blocks) under this page.
    Page(DocumentId),
}

#[derive(Clone, Copy, Debug)]
struct FoldMotion {
    /// 0 folded, 1 unfolded.
    progress: f32,
    is_opening: bool,
}

/// The pages and sections folding or unfolding right now.
#[derive(Debug, Default)]
pub(super) struct SidebarFolds {
    moving: HashMap<FoldTarget, FoldMotion>,
    last_step: Option<Instant>,
}

impl SidebarFolds {
    /// Starts unfolding or folding `target`, from where it is if it was
    /// already moving.
    pub(super) fn start(&mut self, target: FoldTarget, is_opening: bool) {
        let motion = self.moving.entry(target).or_insert(FoldMotion {
            progress: if is_opening { 0. } else { 1. },
            is_opening,
        });
        motion.is_opening = is_opening;
    }

    /// Moves every transition to `now`.
    pub(super) fn advance(&mut self, now: Instant) {
        if self.moving.is_empty() {
            self.last_step = None;
            return;
        }
        let elapsed = self.last_step.map_or(0., |last_step| {
            now.saturating_duration_since(last_step)
                .as_secs_f32()
                .min(LONGEST_STEP_SECONDS)
        });
        self.last_step = Some(now);
        self.moving.retain(|_, motion| {
            if motion.is_opening {
                motion.progress += elapsed / OPEN_DURATION.as_secs_f32();
                motion.progress < 1.
            } else {
                motion.progress -= elapsed / CLOSE_DURATION.as_secs_f32();
                motion.progress > 0.
            }
        });
        if self.moving.is_empty() {
            self.last_step = None;
        }
    }

    /// Whether another frame is needed.
    pub(super) fn is_animating(&self) -> bool {
        !self.moving.is_empty()
    }

    /// Whether `target` is folding or unfolding: its pages are drawn even
    /// while it is on its way to folded.
    pub(super) fn is_moving(&self, target: FoldTarget) -> bool {
        self.moving.contains_key(&target)
    }

    /// How far the pages under `target` are shown.
    pub(super) fn amount(&self, target: FoldTarget) -> FoldAmount {
        self.moving
            .get(&target)
            .map_or(FoldAmount::OPEN, |motion| FoldAmount::at(motion.progress))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::Workspace;

    const FRAME: Duration = Duration::from_millis(16);

    fn a_page() -> FoldTarget {
        FoldTarget::Page(Workspace::new().create_page("Page"))
    }

    /// Plays frames for `duration`, and returns the time reached.
    fn play(folds: &mut SidebarFolds, mut now: Instant, duration: Duration) -> Instant {
        let end = now + duration;
        folds.advance(now);
        while now < end {
            now += FRAME;
            folds.advance(now);
        }
        now
    }

    #[test]
    fn unfolding_pushes_the_rows_before_showing_the_sub_pages() {
        let page = a_page();
        let mut folds = SidebarFolds::default();
        folds.start(page, true);
        assert_eq!(
            folds.amount(page),
            FoldAmount {
                push: 0.,
                reveal: 0.
            }
        );
        let now = play(&mut folds, Instant::now(), Duration::from_millis(96));
        let pushing = folds.amount(page);
        assert!(pushing.push > 0.5, "the room is opening: {pushing:?}");
        assert_eq!(pushing.reveal, 0., "the sub-pages are still hidden");
        play(&mut folds, now, Duration::from_millis(112));
        let revealing = folds.amount(page);
        assert_eq!(revealing.push, 1., "the room is open");
        assert!(revealing.reveal > 0., "the sub-pages appear");
    }

    #[test]
    fn a_finished_transition_leaves_the_page_at_rest() {
        let page = a_page();
        let mut folds = SidebarFolds::default();
        folds.start(page, true);
        play(&mut folds, Instant::now(), OPEN_DURATION + FRAME);
        assert!(!folds.is_moving(page));
        assert!(!folds.is_animating());
        assert_eq!(folds.amount(page), FoldAmount::OPEN);
    }

    #[test]
    fn folding_hides_the_sub_pages_before_closing_the_room() {
        let page = a_page();
        let mut folds = SidebarFolds::default();
        folds.start(page, false);
        play(&mut folds, Instant::now(), Duration::from_millis(64));
        let hiding = folds.amount(page);
        assert!(hiding.reveal < 1.);
        assert!(hiding.push > 0.99, "the room is still open: {hiding:?}");
        assert!(folds.is_moving(page), "the sub-pages are still drawn");
    }

    #[test]
    fn a_click_midway_reverses_from_where_it_is() {
        let page = a_page();
        let mut folds = SidebarFolds::default();
        folds.start(page, true);
        let now = play(&mut folds, Instant::now(), Duration::from_millis(96));
        let before = folds.amount(page).push;
        folds.start(page, false);
        assert_eq!(folds.amount(page).push, before, "no jump");
        play(&mut folds, now, CLOSE_DURATION);
        assert!(!folds.is_moving(page));
    }
}
