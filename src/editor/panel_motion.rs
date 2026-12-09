//! How the side panel moves (ADR 0048): it slides in from the right edge
//! of the page and out again, and on ⌘O it grows over the page it covers
//! until it becomes the page.
//!
//! A centred panel (ADR 0051) goes to full page in three steps: its
//! content fades out (the panel itself stays), then it grows into the
//! page's shape, then the page's content fades in.
//!
//! This module holds no drawing: it keeps the timing, and
//! says where things are at each frame, so the motion can be tested
//! without a window. The panel's state changes at once (open, closed, in
//! full page); only its drawing follows.

use std::time::{Duration, Instant};

use super::motion::{ease_in, ease_in_out, ease_out};

/// How long the panel takes to slide in: quick, slowing into place.
const OPEN_DURATION: Duration = Duration::from_millis(260);
/// How long it takes to slide out: quicker, speeding away.
const CLOSE_DURATION: Duration = Duration::from_millis(210);
/// How long the panel takes to grow into the page on ⌘O.
const GROWTH_DURATION: Duration = Duration::from_millis(330);
/// Into the growth, when the page's content starts to appear: the panel's
/// content is laid out again for the full width, out of sight.
const CONTENT_FADE_START: f32 = 0.35;

/// A centred panel's ⌘O, step 1: how long its content takes to fade out.
pub(super) const CENTRED_FADE_OUT_DURATION: Duration = Duration::from_millis(120);
/// Step 2: how long the empty panel takes to grow into the page.
pub(super) const CENTRED_GROWTH_DURATION: Duration = Duration::from_millis(330);
/// Step 3: how long the page's content takes to fade in.
pub(super) const CENTRED_FADE_IN_DURATION: Duration = Duration::from_millis(200);

/// How a panel grows into the page on ⌘O.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GrowthKind {
    /// From the right edge, the page's content fading in on the way.
    FromTheSide,
    /// From the centre, the page's content fading in once grown.
    FromTheCentre,
}

/// A slide on its way: from where it started to where it goes.
#[derive(Clone, Copy, Debug)]
struct Slide {
    from: f32,
    to: f32,
    start: Instant,
}

/// The motion of the side panel.
#[derive(Debug)]
pub(super) struct PanelMotion {
    /// 0 out of the page, past its right edge; 1 in place.
    slid_in: f32,
    /// Where the panel is going, while it moves. A new slide starts from
    /// where the panel is, so a slide can turn back midway.
    slide: Option<Slide>,
    /// Where the next slide goes, until a frame starts it.
    slide_target: f32,
    /// ⌘O: when the panel started growing into the page.
    growth_start: Option<Instant>,
    /// How far the growth has gone, eased, at the last frame.
    growth: f32,
    /// How the panel grows.
    growth_kind: GrowthKind,
    /// How far into the page's content fading in, after a centred growth
    /// (0 to 1).
    content_fade_in: f32,
    /// A centred panel's ⌘O: when its content started fading out.
    fade_out_start: Option<Instant>,
    /// The opacity of the panel's content, at the last frame.
    panel_content_opacity: f32,
    /// The fade out ended: the editor can open the page in full page.
    fade_out_finished: bool,
}

impl PanelMotion {
    /// No panel, nothing moving.
    pub(super) fn new() -> Self {
        Self {
            slid_in: 0.,
            slide: None,
            slide_target: 0.,
            growth_start: None,
            growth: 0.,
            growth_kind: GrowthKind::FromTheSide,
            content_fade_in: 0.,
            fade_out_start: None,
            panel_content_opacity: 1.,
            fade_out_finished: false,
        }
    }

    /// The panel opens: it slides in from where it is (out of the page,
    /// or on its way out).
    pub(super) fn slide_in(&mut self) {
        self.growth_start = None;
        self.aim_slide(1.);
    }

    /// The panel closes: it slides out of the page.
    pub(super) fn slide_out(&mut self) {
        self.aim_slide(0.);
    }

    /// Sends the panel toward `target`; the next frame starts the slide.
    fn aim_slide(&mut self, target: f32) {
        self.slide = None;
        self.slide_target = target;
    }

    /// ⌘O: the panel grows over the page, from `now`.
    pub(super) fn start_growth(&mut self, now: Instant) {
        self.growth_start = Some(now);
        self.growth = 0.;
        self.growth_kind = GrowthKind::FromTheSide;
        self.slide = None;
        self.slid_in = self.slide_target;
    }

    /// ⌘O on a centred panel, step 1: its content fades out from `now`.
    pub(super) fn start_content_fade_out(&mut self, now: Instant) {
        self.fade_out_start = Some(now);
        self.fade_out_finished = false;
    }

    /// Whether the panel's content is fading out (step 1).
    pub(super) fn is_fading_out(&self) -> bool {
        self.fade_out_start.is_some()
    }

    /// Stops a fade out: the panel closed meanwhile. Its content shows
    /// again.
    pub(super) fn cancel_fade_out(&mut self) {
        self.fade_out_start = None;
        self.fade_out_finished = false;
        self.panel_content_opacity = 1.;
    }

    /// Whether the fade out just ended, once: the editor then opens the
    /// page in full page, and the panel grows (steps 2 and 3).
    pub(super) fn take_finished_fade_out(&mut self) -> bool {
        std::mem::take(&mut self.fade_out_finished)
    }

    /// Steps 2 and 3, from `now`: the emptied centred panel grows into the
    /// page, then the page's content fades in.
    pub(super) fn start_centred_growth(&mut self, now: Instant) {
        self.start_growth(now);
        self.growth_kind = GrowthKind::FromTheCentre;
        self.content_fade_in = 0.;
    }

    /// Ends every motion at once (reduced motion, or the tests).
    pub(super) fn finish(&mut self) {
        self.slide = None;
        self.slid_in = self.slide_target;
        self.growth_start = None;
        self.growth = 0.;
        self.fade_out_start = None;
        self.panel_content_opacity = 1.;
    }

    /// Moves the motion to `now`.
    pub(super) fn advance(&mut self, now: Instant) {
        if let Some(fade_out_start) = self.fade_out_start {
            let progress = progress_since(fade_out_start, now, CENTRED_FADE_OUT_DURATION);
            if progress >= 1. {
                self.fade_out_start = None;
                self.panel_content_opacity = 0.;
                self.fade_out_finished = true;
            } else {
                self.panel_content_opacity = 1. - ease_in(progress);
            }
        }
        if let Some(growth_start) = self.growth_start {
            match self.growth_kind {
                GrowthKind::FromTheSide => {
                    let progress = progress_since(growth_start, now, GROWTH_DURATION);
                    if progress >= 1. {
                        self.growth_start = None;
                        self.growth = 0.;
                    } else {
                        self.growth = ease_in_out(progress);
                    }
                }
                GrowthKind::FromTheCentre => {
                    let growth_progress =
                        progress_since(growth_start, now, CENTRED_GROWTH_DURATION);
                    let fade_in_progress = progress_since(
                        growth_start + CENTRED_GROWTH_DURATION,
                        now,
                        CENTRED_FADE_IN_DURATION,
                    );
                    if fade_in_progress >= 1. {
                        self.growth_start = None;
                        self.growth = 0.;
                        self.content_fade_in = 0.;
                    } else {
                        self.growth = ease_in_out(growth_progress.min(1.));
                        self.content_fade_in = ease_out(fade_in_progress.max(0.));
                    }
                }
            }
        }
        if self.slid_in == self.slide_target {
            self.slide = None;
            return;
        }
        let slide = *self.slide.get_or_insert(Slide {
            from: self.slid_in,
            to: self.slide_target,
            start: now,
        });
        let (duration, easing): (Duration, fn(f32) -> f32) = if slide.to > slide.from {
            (OPEN_DURATION, ease_out)
        } else {
            (CLOSE_DURATION, ease_in)
        };
        // A slide from midway takes its share of the whole time.
        let distance = (slide.to - slide.from).abs();
        let progress = progress_since(slide.start, now, duration.mul_f32(distance));
        if progress >= 1. {
            self.slid_in = slide.to;
            self.slide = None;
        } else {
            self.slid_in = slide.from + (slide.to - slide.from) * easing(progress);
        }
    }

    /// Whether a frame must follow.
    pub(super) fn is_animating(&self) -> bool {
        self.slid_in != self.slide_target
            || self.growth_start.is_some()
            || self.fade_out_start.is_some()
            || self.fade_out_finished
    }

    /// The opacity of the panel's own content: fading out before a
    /// centred panel grows (step 1), 1 otherwise.
    pub(super) fn panel_content_opacity(&self) -> f32 {
        if self.fade_out_start.is_some() || self.fade_out_finished {
            self.panel_content_opacity
        } else {
            1.
        }
    }

    /// How far the panel has slid into the page: 0 out, 1 in place.
    pub(super) fn slide_amount(&self) -> f32 {
        self.slid_in
    }

    /// Whether the closing panel has left the page.
    pub(super) fn has_slid_out(&self) -> bool {
        self.slide_target == 0. && self.slid_in == 0.
    }

    /// How far the panel has grown over the page, eased: 0 at its place,
    /// 1 over the whole page. `None` when it isn't growing.
    pub(super) fn growth(&self) -> Option<f32> {
        self.growth_start.map(|_| self.growth)
    }

    /// The opacity of the page's content while the panel grows into it:
    /// hidden at first, then fading in. 1 when it isn't growing.
    pub(super) fn page_content_opacity(&self) -> f32 {
        let Some(growth) = self.growth() else {
            return 1.;
        };
        match self.growth_kind {
            GrowthKind::FromTheSide => {
                ((growth - CONTENT_FADE_START) / (1. - CONTENT_FADE_START)).clamp(0., 1.)
            }
            GrowthKind::FromTheCentre => self.content_fade_in,
        }
    }
}

/// How far a motion of `duration` started at `start` has gone at `now`,
/// from 0 to 1 (and past 1 once over).
fn progress_since(start: Instant, now: Instant, duration: Duration) -> f32 {
    if duration.is_zero() {
        return 1.;
    }
    now.saturating_duration_since(start).as_secs_f32() / duration.as_secs_f32()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Advances `motion` frame by frame (60 a second) until it rests, and
    /// returns how long it took.
    fn run_until_at_rest(motion: &mut PanelMotion, start: Instant) -> Duration {
        let frame = Duration::from_secs_f32(1. / 60.);
        let mut now = start;
        while motion.is_animating() {
            now += frame;
            motion.advance(now);
            assert!(now - start < Duration::from_secs(3), "it stops");
        }
        now - start
    }

    #[test]
    fn the_panel_slides_in_without_passing_its_place() {
        let start = Instant::now();
        let mut motion = PanelMotion::new();
        motion.slide_in();
        let frame = Duration::from_secs_f32(1. / 60.);
        let mut now = start;
        while motion.is_animating() {
            now += frame;
            motion.advance(now);
            assert!(motion.slide_amount() <= 1., "no gap at the page's edge");
        }
        assert_eq!(motion.slide_amount(), 1.);
        let duration = now - start;
        assert!(
            duration >= Duration::from_millis(240) && duration <= Duration::from_millis(300),
            "seen, but quick: {duration:?}"
        );
    }

    #[test]
    fn a_closing_panel_slides_out_and_can_come_back() {
        let start = Instant::now();
        let mut motion = PanelMotion::new();
        motion.slide_in();
        let now = start + run_until_at_rest(&mut motion, start);
        motion.slide_out();
        motion.advance(now + Duration::from_millis(16));
        motion.advance(now + Duration::from_millis(80));
        let midway = motion.slide_amount();
        assert!(midway > 0. && midway < 1.);
        assert!(!motion.has_slid_out());
        // Opened again on its way out: it turns back.
        motion.slide_in();
        run_until_at_rest(&mut motion, now + Duration::from_millis(80));
        assert_eq!(motion.slide_amount(), 1.);
    }

    #[test]
    fn growing_into_the_page_fades_the_content_in_then_ends() {
        let start = Instant::now();
        let mut motion = PanelMotion::new();
        motion.start_growth(start);
        motion.advance(start + Duration::from_millis(30));
        assert_eq!(motion.page_content_opacity(), 0., "hidden at first");
        let growth = motion.growth().unwrap();
        assert!(growth > 0. && growth < 0.1, "{growth}");
        motion.advance(start + Duration::from_millis(300));
        assert!(motion.page_content_opacity() > 0.5);
        motion.advance(start + GROWTH_DURATION);
        assert_eq!(motion.growth(), None);
        assert_eq!(motion.page_content_opacity(), 1.);
        assert!(!motion.is_animating());
    }

    #[test]
    fn a_centred_panel_empties_grows_then_shows_the_page() {
        let start = Instant::now();
        let mut motion = PanelMotion::new();
        // 1. Its content fades out, the panel staying where it is.
        motion.start_content_fade_out(start);
        motion.advance(start + Duration::from_millis(60));
        let fading = motion.panel_content_opacity();
        assert!(fading > 0. && fading < 1., "{fading}");
        assert!(!motion.take_finished_fade_out());
        motion.advance(start + CENTRED_FADE_OUT_DURATION);
        assert_eq!(motion.panel_content_opacity(), 0.);
        assert!(motion.take_finished_fade_out(), "time to switch");
        assert!(!motion.take_finished_fade_out(), "said once");
        // 2. It grows into the page, its content still hidden.
        let switch = start + CENTRED_FADE_OUT_DURATION;
        motion.start_centred_growth(switch);
        motion.advance(switch + CENTRED_GROWTH_DURATION / 2);
        let growth = motion.growth().unwrap();
        assert!(growth > 0. && growth < 1., "{growth}");
        assert_eq!(motion.page_content_opacity(), 0.);
        // 3. Grown: the page's content fades in.
        motion.advance(switch + CENTRED_GROWTH_DURATION + CENTRED_FADE_IN_DURATION / 2);
        assert_eq!(motion.growth(), Some(1.));
        let appearing = motion.page_content_opacity();
        assert!(appearing > 0. && appearing < 1., "{appearing}");
        motion.advance(switch + CENTRED_GROWTH_DURATION + CENTRED_FADE_IN_DURATION);
        assert_eq!(motion.growth(), None);
        assert_eq!(motion.page_content_opacity(), 1.);
        assert!(!motion.is_animating());
    }
}
