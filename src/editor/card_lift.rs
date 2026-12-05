//! Cards that lift: a gallery's or a board's card rests flat on the page,
//! in the menus' neutral colour with the Paper's grain; under the pointer
//! it lifts like a sheet picked up. It rises a few pixels, a small shadow
//! appears under it, and it takes a hint of the Paper's tint. When the
//! pointer leaves, it settles back. A card being dragged stays lifted.
//!
//! Each card remembers how far it is lifted (0 resting, 1 lifted) and moves
//! toward its target over [`theme::CARD_LIFT_MS`]; the editor asks for
//! frames only while a card moves. The timing is a plain function of time
//! ([`lift_step`]), tested on its own.

use std::time::{Duration, Instant};

use atelier_core::{DocumentId, ViewsOwner};
use gpui::{Context, Window};

use super::Editor;
use crate::theme;

/// Which card: the table (database or view block) showing it, and its row.
pub(super) type CardKey = (ViewsOwner, DocumentId);

/// How far a card is lifted, and where it is going.
#[derive(Clone, Copy, Debug)]
pub(super) struct CardLift {
    /// Whether the pointer is on it: it rises toward 1, otherwise settles
    /// toward 0.
    lifted: bool,
    /// How far it is lifted, from 0 (resting) to 1 (lifted).
    progress: f32,
    /// When `progress` was last moved: the next frame moves it by the time
    /// since. `None` until the first frame after a change.
    stepped_at: Option<Instant>,
}

/// Where a lift at `progress` is `elapsed` later, going up when `lifted`,
/// down otherwise: a full move takes [`theme::CARD_LIFT_MS`]. Always
/// between 0 and 1.
pub(super) fn lift_step(progress: f32, lifted: bool, elapsed: Duration) -> f32 {
    let moved = elapsed.as_secs_f32() * 1000. / theme::CARD_LIFT_MS as f32;
    let next = if lifted {
        progress + moved
    } else {
        progress - moved
    };
    next.clamp(0., 1.)
}

/// The lift as drawn: it starts fast and slows down as it arrives, both
/// ways, as a light sheet would (a smooth curve over the linear progress).
pub(super) fn eased_lift(progress: f32) -> f32 {
    let progress = progress.clamp(0., 1.);
    1. - (1. - progress).powi(3)
}

impl Editor {
    /// The pointer came on a card, or left it.
    pub(super) fn hover_card(&mut self, key: CardKey, hovered: bool, cx: &mut Context<Self>) {
        let lift = self.pane.card_lifts.entry(key).or_insert(CardLift {
            lifted: false,
            progress: 0.,
            stepped_at: None,
        });
        if lift.lifted != hovered {
            lift.lifted = hovered;
            lift.stepped_at = None;
            cx.notify();
        }
    }

    /// Called once per frame: moves every lifting or settling card, forgets
    /// those that came to rest, and asks for the next frame while one moves.
    pub(super) fn advance_card_lifts(&mut self, window: &mut Window) {
        if self.pane.card_lifts.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut moving = false;
        for lift in self.pane.card_lifts.values_mut() {
            let elapsed = lift
                .stepped_at
                .map_or(Duration::ZERO, |stepped_at| now - stepped_at);
            lift.progress = lift_step(lift.progress, lift.lifted, elapsed);
            lift.stepped_at = Some(now);
            let target = if lift.lifted { 1. } else { 0. };
            moving |= lift.progress != target;
        }
        self.pane
            .card_lifts
            .retain(|_, lift| lift.lifted || lift.progress > 0.);
        if moving {
            window.request_animation_frame();
        }
    }

    /// How far a card is lifted in this frame, eased, from 0 to 1. A card
    /// being dragged stays lifted.
    pub(super) fn card_lift(&self, key: CardKey) -> f32 {
        if self.is_card_dragged(key.1) {
            return 1.;
        }
        self.pane
            .card_lifts
            .get(&key)
            .map_or(0., |lift| eased_lift(lift.progress))
    }

    /// Whether the pointer is on a card (for the tests).
    #[cfg(test)]
    pub(super) fn is_card_lifted(&self, key: CardKey) -> bool {
        self.pane
            .card_lifts
            .get(&key)
            .is_some_and(|lift| lift.lifted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_MOVE: Duration = Duration::from_millis(theme::CARD_LIFT_MS);

    #[test]
    fn a_card_rises_in_one_full_move_and_settles_back_as_fast() {
        assert_eq!(lift_step(0., true, FULL_MOVE), 1.);
        assert_eq!(lift_step(1., false, FULL_MOVE), 0.);
        let halfway = lift_step(0., true, FULL_MOVE / 2);
        assert!((halfway - 0.5).abs() < 0.01, "{halfway}");
    }

    #[test]
    fn a_card_leaving_halfway_settles_from_where_it_is() {
        let halfway = lift_step(0., true, FULL_MOVE / 2);
        let back = lift_step(halfway, false, FULL_MOVE / 4);
        assert!((back - 0.25).abs() < 0.01, "{back}");
    }

    #[test]
    fn the_eased_lift_starts_fast_and_arrives_exactly() {
        assert_eq!(eased_lift(0.), 0.);
        assert_eq!(eased_lift(1.), 1.);
        assert!(eased_lift(0.5) > 0.5, "ahead of the linear progress");
    }

    /// However long and from wherever, a lift stays between resting and
    /// lifted, and moves toward its target (a sweep over a grid of starts
    /// and times).
    #[test]
    fn a_lift_stays_between_resting_and_lifted() {
        for start_step in 0..=20 {
            let progress = start_step as f32 / 20.;
            for elapsed_ms in (0..=1000).step_by(25) {
                for lifted in [false, true] {
                    let next = lift_step(progress, lifted, Duration::from_millis(elapsed_ms));
                    assert!(
                        (0. ..=1.).contains(&next),
                        "{progress} {elapsed_ms} {lifted}"
                    );
                    if lifted {
                        assert!(next >= progress);
                    } else {
                        assert!(next <= progress);
                    }
                    assert!((0. ..=1.).contains(&eased_lift(next)));
                }
            }
        }
    }
}
