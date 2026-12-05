//! How the panels of the window move: the spring of the sidebar (see
//! `sidebar_motion`), which keeps its velocity when its target changes,
//! and the easing curves of the side panel's timed motions (see
//! `panel_motion`).

/// A value moving toward its target.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spring {
    pub(super) value: f32,
    pub(super) velocity: f32,
    pub(super) target: f32,
}

impl Spring {
    /// A spring at rest at `value`.
    pub(super) fn at(value: f32) -> Self {
        Self {
            value,
            velocity: 0.,
            target: value,
        }
    }

    /// One step of `seconds`, pulled by `stiffness` and slowed by
    /// `damping`.
    pub(super) fn step(&mut self, seconds: f32, stiffness: f32, damping: f32) {
        let acceleration = -stiffness * (self.value - self.target) - damping * self.velocity;
        self.velocity += acceleration * seconds;
        self.value += self.velocity * seconds;
    }

    /// Close enough to its target, slowly enough, to stop.
    pub(super) fn is_at_rest(&self) -> bool {
        (self.value - self.target).abs() < 0.0005 && self.velocity.abs() < 0.005
    }

    /// Jumps to the target.
    pub(super) fn settle(&mut self) {
        self.value = self.target;
        self.velocity = 0.;
    }
}

/// Eases a progress from 0 to 1: fast at first, slowing to a stop (for
/// what arrives).
pub(super) fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress.clamp(0., 1.)).powi(3)
}

/// Eases a progress from 0 to 1: slow at first, speeding up (for what
/// leaves).
pub(super) fn ease_in(progress: f32) -> f32 {
    progress.clamp(0., 1.).powi(3)
}

/// Eases a progress from 0 to 1: slow at both ends, fast in the middle.
pub(super) fn ease_in_out(progress: f32) -> f32 {
    let progress = progress.clamp(0., 1.);
    if progress < 0.5 {
        4. * progress * progress * progress
    } else {
        1. - (-2. * progress + 2.).powi(3) / 2.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_reaches_its_target_and_stops() {
        let mut spring = Spring::at(0.);
        spring.target = 1.;
        for _ in 0..480 {
            spring.step(1. / 240., 350., 30.);
        }
        assert!(spring.is_at_rest());
        spring.settle();
        assert_eq!(spring.value, 1.);
    }

    #[test]
    fn arriving_slows_down_and_leaving_speeds_up() {
        assert!(ease_out(0.1) > 0.1);
        assert!(ease_in(0.1) < 0.1);
        assert_eq!((ease_out(1.), ease_in(1.)), (1., 1.));
    }

    #[test]
    fn easing_starts_and_ends_slowly() {
        assert_eq!(ease_in_out(0.), 0.);
        assert_eq!(ease_in_out(0.5), 0.5);
        assert_eq!(ease_in_out(1.), 1.);
        assert!(ease_in_out(0.1) < 0.1);
        assert!(ease_in_out(0.9) > 0.9);
    }
}
